pub mod article;
pub mod cache;
pub mod citations;
mod completion;
pub mod counter;
pub mod error;
mod id_types;
pub mod lensid;
pub mod request;

pub use completion::complete_articles;
pub use completion::complete_articles_by_raw_ids;

use crate::lens::citations::{
    ArticleWithReferencesAndCitations, ArticleWithReferencesAndCitationsMerged,
};

use super::common::SearchFor;

use cache::CacheBackend;
use counter::LensIdCounter;
use error::LensError;
use lensid::LensId;
use request::request_and_parse;
use std::collections::{HashMap, HashSet};

/// Estimates a probable output size for the snowballing process based on depth.
///
/// This is a heuristic function to provide an initial capacity hint for vectors.
///
/// # Arguments
///
/// * `max_depth`: The maximum depth of the snowballing.
///
/// # Returns
///
/// An estimated number of IDs.
fn probable_output_size(max_depth: u8) -> usize {
    let max_depth = max_depth as usize;
    // Simple heuristic: grows exponentially with depth
    100 << (7 * (max_depth - 1)) // around 100^(max_depth-1) but fast
}

/// Requests references and/or citations for a list of article IDs from the Lens.org API.
///
/// This function takes a list of article IDs and fetches the IDs of articles
/// that they reference or that cite them, based on the `search_for` parameter.
/// It handles chunking the requests.
///
/// # Arguments
///
/// * `id_list`: A slice of items that can be referenced as strings (e.g., `&str`, `String`, `LensId`).
/// * `search_for`: Specifies whether to search for references, citations, or both.
/// * `api_key`: The API key for Lens.org.
/// * `client`: An optional `reqwest::Client` to use for requests. If `None`, a new client is created.
///
/// # Returns
///
/// A `Result` containing a vector of `LensId`s of the related articles, or a `LensError`.
async fn request_references_and_citations<T>(
    id_list: &[T],
    search_for: &SearchFor,
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn CacheBackend>,
) -> Result<Vec<LensId>, LensError>
where
    T: AsRef<str>,
{
    // Always use the _with_parents variant (handles both cache and non-cache paths)
    // and flatten the results for depth 1
    let parents_with_children =
        request_references_and_citations_with_parents(id_list, search_for, api_key, client, cache)
            .await?;

    // Flatten to just the children IDs
    let results: Vec<LensId> = parents_with_children
        .into_iter()
        .flat_map(|pwc| pwc.children)
        .collect();

    if results.is_empty() {
        return Err(LensError::NoArticlesFound);
    }

    Ok(results)
}

/// Requests references and/or citations while preserving parent-child relationships.
///
/// Unlike `request_references_and_citations`, this function returns a mapping
/// of each parent ID to its children, which is necessary for proper count multiplication
/// in the optimized snowball algorithm.
///
/// **Important**: This function respects the Lens API limit of 1000 articles per request
/// by chunking the input into batches.
///
/// # Arguments
///
/// * `id_list`: A slice of items that can be referenced as LensIds.
/// * `search_for`: Specifies whether to search for references, citations, or both.
/// * `api_key`: The API key for Lens.org.
/// * `client`: An optional `reqwest::Client` to use for requests.
///
/// # Returns
///
/// A `Result` containing a vector of `ParentWithChildren` structs, or a `LensError`.
async fn request_references_and_citations_with_parents<T>(
    id_list: &[T],
    search_for: &SearchFor,
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn CacheBackend>,
) -> Result<Vec<ArticleWithReferencesAndCitationsMerged>, LensError>
where
    T: AsRef<str>,
{
    // Separate LensIds from non-LensIds (PMID, DOI, etc.)
    let mut lens_ids: Vec<LensId> = Vec::new();
    let mut non_lens_ids: Vec<String> = Vec::new();

    for id in id_list {
        let id_str = id.as_ref();
        if let Ok(lens_id) = LensId::try_from(id_str) {
            lens_ids.push(lens_id);
        } else {
            non_lens_ids.push(id_str.to_string());
        }
    }

    // Validate that at least one ID has a recognized format
    let has_valid_lens_ids = !lens_ids.is_empty();
    let has_valid_pmids = non_lens_ids
        .iter()
        .any(|id| id.chars().all(|c| c.is_ascii_digit()));
    let has_valid_dois = non_lens_ids.iter().any(|id| id.starts_with("10."));

    if !has_valid_lens_ids && !has_valid_pmids && !has_valid_dois {
        return Err(LensError::NoValidIdsInInputList);
    }

    // If no cache, fall back to direct HTTP (categorize and chunk by type)
    let Some(cache_backend) = cache else {
        let mut all_results = Vec::new();

        // Separate by type for no-cache path
        let mut lens_id_strs = Vec::new();
        let mut pmid_strs = Vec::new();
        let mut doi_strs = Vec::new();

        for id in id_list {
            let id_str = id.as_ref();
            if LensId::try_from(id_str).is_ok() {
                lens_id_strs.push(id_str);
            } else if id_str.starts_with("10.") {
                doi_strs.push(id_str);
            } else if id_str.chars().all(|c| c.is_ascii_digit()) {
                pmid_strs.push(id_str);
            }
        }

        // Fetch each type separately
        if !lens_id_strs.is_empty() {
            let results = futures::future::join_all(lens_id_strs.chunks(1000).map(|chunk| {
                request_references_and_citations_with_parents_chunk(
                    chunk, "lens_id", search_for, api_key, client, None,
                )
            }))
            .await
            .into_iter()
            .collect::<Result<Vec<_>, LensError>>()?
            .into_iter()
            .flatten()
            .map(ArticleWithReferencesAndCitationsMerged::from)
            .collect::<Vec<_>>();
            all_results.extend(results);
        }

        if !pmid_strs.is_empty() {
            let results = futures::future::join_all(pmid_strs.chunks(1000).map(|chunk| {
                request_references_and_citations_with_parents_chunk(
                    chunk, "pmid", search_for, api_key, client, None,
                )
            }))
            .await
            .into_iter()
            .collect::<Result<Vec<_>, LensError>>()?
            .into_iter()
            .flatten()
            .map(ArticleWithReferencesAndCitationsMerged::from)
            .collect::<Vec<_>>();
            all_results.extend(results);
        }

        if !doi_strs.is_empty() {
            let results = futures::future::join_all(doi_strs.chunks(1000).map(|chunk| {
                request_references_and_citations_with_parents_chunk(
                    chunk, "doi", search_for, api_key, client, None,
                )
            }))
            .await
            .into_iter()
            .collect::<Result<Vec<_>, LensError>>()?
            .into_iter()
            .flatten()
            .map(ArticleWithReferencesAndCitationsMerged::from)
            .collect::<Vec<_>>();
            all_results.extend(results);
        }

        if all_results.is_empty() {
            return Err(LensError::NoArticlesFound);
        }

        return Ok(all_results);
    };

    // Resolve non-LensIds to LensIds via mappings FIRST
    let non_lens_id_mappings = if !non_lens_ids.is_empty() {
        cache_backend.get_id_mapping(&non_lens_ids).await?
    } else {
        HashMap::new()
    };

    // Combine original LensIds + mapped LensIds for a single cache query
    let all_lens_ids: Vec<LensId> = lens_ids
        .iter()
        .cloned()
        .chain(non_lens_id_mappings.values().cloned())
        .collect();

    // Single cache query for all LensIds (original + mapped)
    let (cached_refs, cached_cites) = if !all_lens_ids.is_empty() {
        match search_for {
            SearchFor::References => {
                let refs = cache_backend.get_references(&all_lens_ids).await?;
                (refs, HashMap::new())
            }
            SearchFor::Citations => {
                let cites = cache_backend.get_citations(&all_lens_ids).await?;
                (HashMap::new(), cites)
            }
            SearchFor::Both => {
                let refs = cache_backend.get_references(&all_lens_ids).await?;
                let cites = cache_backend.get_citations(&all_lens_ids).await?;
                (refs, cites)
            }
        }
    } else {
        (HashMap::new(), HashMap::new())
    };

    // Determine which LensIds have complete cache hits
    let fully_cached_lens_ids: HashSet<LensId> = lens_ids
        .iter()
        .filter(|id| match search_for {
            SearchFor::References => cached_refs.contains_key(id),
            SearchFor::Citations => cached_cites.contains_key(id),
            SearchFor::Both => cached_refs.contains_key(id) && cached_cites.contains_key(id),
        })
        .cloned()
        .collect();

    // Determine which non-LensIds have complete cache hits (mapping exists AND data is cached)
    let fully_cached_non_lens_ids: HashSet<String> = non_lens_ids
        .iter()
        .filter(|id| {
            if let Some(lens_id) = non_lens_id_mappings.get(*id) {
                match search_for {
                    SearchFor::References => cached_refs.contains_key(lens_id),
                    SearchFor::Citations => cached_cites.contains_key(lens_id),
                    SearchFor::Both => {
                        cached_refs.contains_key(lens_id) && cached_cites.contains_key(lens_id)
                    }
                }
            } else {
                false
            }
        })
        .cloned()
        .collect();

    // Build results from cache for LensIds
    let mut results: Vec<ArticleWithReferencesAndCitationsMerged> = fully_cached_lens_ids
        .iter()
        .map(|id| {
            let children: Vec<LensId> = match search_for {
                SearchFor::References => cached_refs.get(id).cloned().unwrap_or_default(),
                SearchFor::Citations => cached_cites.get(id).cloned().unwrap_or_default(),
                SearchFor::Both => {
                    let mut refs = cached_refs.get(id).cloned().unwrap_or_default();
                    let mut cites = cached_cites.get(id).cloned().unwrap_or_default();
                    refs.append(&mut cites);
                    refs
                }
            };
            ArticleWithReferencesAndCitationsMerged {
                parent_id: id.clone(),
                children,
            }
        })
        .collect();

    // Add results from cache for non-LensIds (using their mapped LensIds)
    for id_str in &fully_cached_non_lens_ids {
        if let Some(parent_id) = non_lens_id_mappings.get(id_str) {
            let children = match search_for {
                SearchFor::References => cached_refs.get(parent_id).cloned().unwrap_or_default(),
                SearchFor::Citations => cached_cites.get(parent_id).cloned().unwrap_or_default(),
                SearchFor::Both => {
                    let mut refs = cached_refs.get(parent_id).cloned().unwrap_or_default();
                    let mut cites = cached_cites.get(parent_id).cloned().unwrap_or_default();
                    refs.append(&mut cites);
                    refs
                }
            };

            results.push(ArticleWithReferencesAndCitationsMerged {
                parent_id: parent_id.clone(),
                children,
            });
        }
    }

    // Determine which IDs need to be fetched via HTTP (cache misses)
    let lens_id_misses: Vec<LensId> = lens_ids
        .iter()
        .filter(|id| !fully_cached_lens_ids.contains(id))
        .cloned()
        .collect();

    let non_lens_id_misses: Vec<String> = non_lens_ids
        .iter()
        .filter(|id| !fully_cached_non_lens_ids.contains(id.as_str()))
        .cloned()
        .collect();

    // COORDINATION: Mark cache misses as being fetched (for ALL misses at once)
    let (ids_to_fetch, ids_to_wait) = if !lens_id_misses.is_empty() {
        let mark_results = cache_backend
            .mark_as_fetching_batch(&lens_id_misses)
            .await?;

        let mut to_fetch = Vec::new();
        let mut to_wait = Vec::new();

        for (lens_id, success) in mark_results {
            if success {
                to_fetch.push(lens_id);
            } else {
                to_wait.push(lens_id);
            }
        }

        (to_fetch, to_wait)
    } else {
        (Vec::new(), Vec::new())
    };

    // Wait for pending fetches with timeout
    for lens_id in &ids_to_wait {
        let _ = wait_for_fetch_completion(cache_backend, lens_id, search_for, 10).await;
    }

    // Retry cache for waited IDs
    let mut waited_results = Vec::new();
    let mut still_missing = Vec::new();

    if !ids_to_wait.is_empty() {
        let (cached_refs, cached_cites) = match search_for {
            SearchFor::References => {
                let refs = cache_backend.get_references(&ids_to_wait).await?;
                (refs, HashMap::new())
            }
            SearchFor::Citations => {
                let cites = cache_backend.get_citations(&ids_to_wait).await?;
                (HashMap::new(), cites)
            }
            SearchFor::Both => {
                let refs = cache_backend.get_references(&ids_to_wait).await?;
                let cites = cache_backend.get_citations(&ids_to_wait).await?;
                (refs, cites)
            }
        };

        for lens_id in &ids_to_wait {
            let found = match search_for {
                SearchFor::References => cached_refs.contains_key(lens_id),
                SearchFor::Citations => cached_cites.contains_key(lens_id),
                SearchFor::Both => {
                    cached_refs.contains_key(lens_id) && cached_cites.contains_key(lens_id)
                }
            };

            if found {
                let children = match search_for {
                    SearchFor::References => cached_refs.get(lens_id).cloned().unwrap_or_default(),
                    SearchFor::Citations => cached_cites.get(lens_id).cloned().unwrap_or_default(),
                    SearchFor::Both => {
                        let mut refs = cached_refs.get(lens_id).cloned().unwrap_or_default();
                        let mut cites = cached_cites.get(lens_id).cloned().unwrap_or_default();
                        refs.append(&mut cites);
                        refs
                    }
                };

                waited_results.push(ArticleWithReferencesAndCitationsMerged {
                    parent_id: lens_id.clone(),
                    children,
                });
            } else {
                // Still not in cache after waiting, need to fetch from API
                still_missing.push(lens_id.clone());
            }
        }
    }

    results.extend(waited_results);

    // Separate IDs to fetch by type BEFORE chunking
    // LensIds: ids_to_fetch + still_missing
    let lens_ids_to_fetch: Vec<String> = ids_to_fetch
        .iter()
        .chain(still_missing.iter())
        .map(|id| id.as_ref().to_string())
        .collect();

    // Non-LensIds: separate PMIDs and DOIs from non_lens_id_misses
    let mut pmids_to_fetch = Vec::new();
    let mut dois_to_fetch = Vec::new();

    for id_str in &non_lens_id_misses {
        if id_str.starts_with("10.") {
            dois_to_fetch.push(id_str.clone());
        } else if id_str.chars().all(|c| c.is_ascii_digit()) {
            pmids_to_fetch.push(id_str.clone());
        } else {
            // Unknown format, skip (will be caught by API)
            continue;
        }
    }

    // Fetch from API by type
    let mut fetched_results = Vec::new();

    // Fetch LensIds
    if !lens_ids_to_fetch.is_empty() {
        let lens_id_refs: Vec<&str> = lens_ids_to_fetch.iter().map(|s| s.as_str()).collect();

        // Fetch from API (single call per chunk, even for SearchFor::Both)
        let articles_results = futures::future::join_all(lens_id_refs.chunks(1000).map(|chunk| {
            request_references_and_citations_with_parents_chunk(
                chunk,
                "lens_id",
                search_for,
                api_key,
                client,
                Some(cache_backend),
            )
        }))
        .await
        .into_iter()
        .collect::<Result<Vec<_>, LensError>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<ArticleWithReferencesAndCitations>>();

        // Store in cache (split refs and cites for SearchFor::Both)
        if !articles_results.is_empty() {
            match search_for {
                SearchFor::References => {
                    let refs_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.references.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_references(&refs_batch).await?;
                }
                SearchFor::Citations => {
                    let cites_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.scholarly_citations.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_citations(&cites_batch).await?;
                }
                SearchFor::Both => {
                    // Store refs and cites separately
                    let refs_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.references.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_references(&refs_batch).await?;

                    let cites_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.scholarly_citations.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_citations(&cites_batch).await?;
                }
            }
        }

        // Convert to merged results
        let lens_results: Vec<ArticleWithReferencesAndCitationsMerged> = articles_results
            .into_iter()
            .map(ArticleWithReferencesAndCitationsMerged::from)
            .collect();

        fetched_results.extend(lens_results);
    }

    // Fetch PMIDs
    if !pmids_to_fetch.is_empty() {
        let pmid_refs: Vec<&str> = pmids_to_fetch.iter().map(|s| s.as_str()).collect();

        // Fetch from API (single call per chunk)
        let articles_results = futures::future::join_all(pmid_refs.chunks(1000).map(|chunk| {
            request_references_and_citations_with_parents_chunk(
                chunk,
                "pmid",
                search_for,
                api_key,
                client,
                Some(cache_backend),
            )
        }))
        .await
        .into_iter()
        .collect::<Result<Vec<_>, LensError>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<ArticleWithReferencesAndCitations>>();

        // Store in cache (split refs and cites for SearchFor::Both)
        if !articles_results.is_empty() {
            match search_for {
                SearchFor::References => {
                    let refs_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.references.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_references(&refs_batch).await?;
                }
                SearchFor::Citations => {
                    let cites_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.scholarly_citations.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_citations(&cites_batch).await?;
                }
                SearchFor::Both => {
                    // Store refs and cites separately
                    let refs_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.references.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_references(&refs_batch).await?;

                    let cites_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.scholarly_citations.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_citations(&cites_batch).await?;
                }
            }
        }

        // Convert to merged results
        let pmid_results: Vec<ArticleWithReferencesAndCitationsMerged> = articles_results
            .into_iter()
            .map(ArticleWithReferencesAndCitationsMerged::from)
            .collect();

        fetched_results.extend(pmid_results);
    }

    // Fetch DOIs
    if !dois_to_fetch.is_empty() {
        let doi_refs: Vec<&str> = dois_to_fetch.iter().map(|s| s.as_str()).collect();

        // Fetch from API (single call per chunk)
        let articles_results = futures::future::join_all(doi_refs.chunks(1000).map(|chunk| {
            request_references_and_citations_with_parents_chunk(
                chunk,
                "doi",
                search_for,
                api_key,
                client,
                Some(cache_backend),
            )
        }))
        .await
        .into_iter()
        .collect::<Result<Vec<_>, LensError>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<ArticleWithReferencesAndCitations>>();

        // Store in cache (split refs and cites for SearchFor::Both)
        if !articles_results.is_empty() {
            match search_for {
                SearchFor::References => {
                    let refs_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.references.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_references(&refs_batch).await?;
                }
                SearchFor::Citations => {
                    let cites_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.scholarly_citations.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_citations(&cites_batch).await?;
                }
                SearchFor::Both => {
                    // Store refs and cites separately
                    let refs_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.references.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_references(&refs_batch).await?;

                    let cites_batch: Vec<(LensId, Vec<LensId>)> = articles_results
                        .iter()
                        .map(|article| {
                            (
                                article.lens_id.clone(),
                                article.refs_and_cites.scholarly_citations.0.clone(),
                            )
                        })
                        .collect();
                    cache_backend.store_citations(&cites_batch).await?;
                }
            }
        }

        // Convert to merged results
        let doi_results: Vec<ArticleWithReferencesAndCitationsMerged> = articles_results
            .into_iter()
            .map(ArticleWithReferencesAndCitationsMerged::from)
            .collect();

        fetched_results.extend(doi_results);
    }

    // Unmark fetched IDs (both successful and failed)
    let fetched_lens_ids: Vec<LensId> = ids_to_fetch.into_iter().chain(still_missing).collect();
    if !fetched_lens_ids.is_empty() {
        let _ = cache_backend
            .unmark_as_fetching_batch(&fetched_lens_ids)
            .await;
    }

    results.extend(fetched_results);

    if results.is_empty() {
        return Err(LensError::NoArticlesFound);
    }

    Ok(results)
}

/// Wait for an ID to be fetched by another caller, with timeout.
///
/// Polls the cache every 100ms to check if the data has appeared.
/// Returns true if data was found, false if timeout reached.
async fn wait_for_fetch_completion(
    cache: &dyn CacheBackend,
    lens_id: &LensId,
    search_for: &SearchFor,
    timeout_secs: u64,
) -> Result<bool, LensError> {
    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_secs(timeout_secs);
    let mut backoff_ms = 100u64;

    while start.elapsed() < timeout {
        // Check if data has appeared in cache
        let found = match search_for {
            SearchFor::References => {
                let result = cache.get_references(std::slice::from_ref(lens_id)).await?;
                result.contains_key(lens_id)
            }
            SearchFor::Citations => {
                let result = cache.get_citations(std::slice::from_ref(lens_id)).await?;
                result.contains_key(lens_id)
            }
            SearchFor::Both => {
                let refs = cache.get_references(std::slice::from_ref(lens_id)).await?;
                let cites = cache.get_citations(std::slice::from_ref(lens_id)).await?;
                refs.contains_key(lens_id) && cites.contains_key(lens_id)
            }
        };

        if found {
            return Ok(true);
        }

        // Also check if it's no longer being fetched (might indicate failure)
        if !cache.is_being_fetched(lens_id).await? {
            return Ok(false); // Fetch failed or completed without storing
        }

        // Exponential backoff: 100ms → 200ms → 400ms → 500ms (capped)
        tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
        backoff_ms = (backoff_ms * 2).min(500);
    }

    Ok(false) // Timeout reached
}

/// Helper function that processes a single chunk (≤1000 articles) for the parent-child mapping.
/// Expects homogeneous input - all IDs must be of the specified type.
/// Returns unmerged results so parent can store refs and cites separately in cache.
async fn request_references_and_citations_with_parents_chunk<T>(
    id_list: &[T],
    id_type: &str, // "lens_id", "pmid", or "doi"
    search_for: &SearchFor,
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn CacheBackend>,
) -> Result<Vec<ArticleWithReferencesAndCitations>, LensError>
where
    T: AsRef<str>,
{
    let client = match client {
        Some(t) => t,
        None => &reqwest::Client::new(),
    };

    // Determine which fields to include based on the search direction
    let mut include = match search_for {
        SearchFor::Both => vec!["lens_id", "references", "scholarly_citations"],
        SearchFor::Citations => vec!["lens_id", "scholarly_citations"],
        SearchFor::References => vec!["lens_id", "references"],
    };

    // For non-LensId types (PMID, DOI), include external_ids to populate id_mappings
    if id_type != "lens_id" {
        include.push("external_ids");
    }

    // Convert to &str slice for request_and_parse
    let id_refs: Vec<&str> = id_list.iter().map(|t| t.as_ref()).collect();

    // Make API request with specified ID type
    let articles: Vec<ArticleWithReferencesAndCitations> =
        request_and_parse(client, api_key, &id_refs, id_type, &include).await?;

    // Store any ID mappings (for PMIDs/DOIs)
    ArticleWithReferencesAndCitations::store_any_mappings(&articles, cache).await?;

    // Return unmerged articles so parent can store refs and cites separately
    Ok(articles)
}

/// Optimized snowball function that deduplicates API requests.
///
/// This function performs the same citation expansion as `snowball`, but with
/// an important optimization: each unique article ID is queried only once per depth level.
/// The occurrence counts are tracked and multiplied appropriately to maintain
/// identical scoring behavior.
///
/// # Algorithm
///
/// - **Within iteration**: Multiply child counts by parent count
///   (if parent A appears 5 times and cites child D, then D gets count 5)
/// - **Across iterations**: Add counts together
///   (if D appears in depth 1 and depth 2, sum the counts)
///
/// # Arguments
///
/// * `src_lensid`: A slice of seed article IDs to start the snowball from.
/// * `max_depth`: The maximum depth of the snowballing process.
/// * `search_for`: Specifies whether to search for references, citations, or both.
/// * `api_key`: The API key for Lens.org.
/// * `client`: An optional `reqwest::Client` to use for requests.
///
/// # Returns
///
/// A `Result` containing a `LensIdCounter` with occurrence counts, or a `LensError`.
pub async fn snowball<T>(
    src_lensid: &[T],
    max_depth: u8,
    search_for: &SearchFor,
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn CacheBackend>,
) -> Result<LensIdCounter, LensError>
where
    T: AsRef<str>,
{
    // Counter to accumulate results across all depths (ADDITION across iterations)
    let mut all_counts = LensIdCounter::with_capacity(probable_output_size(max_depth));

    // Start with depth 1: direct references/citations of the source IDs
    let depth1_results =
        request_references_and_citations(src_lensid, search_for, api_key, client, cache).await?;
    let mut current_counts = LensIdCounter::from(depth1_results);

    // Add depth 1 counts to total
    all_counts.add_from(&current_counts);

    // Iterate for the remaining depths
    for _ in 1..max_depth {
        let mut next_counts = LensIdCounter::new();

        // Collect unique IDs from current depth (DEDUPLICATION!)
        let unique_ids: Vec<&LensId> = current_counts.keys().collect();

        if unique_ids.is_empty() {
            break;
        }

        // Query all unique parent IDs in a batch, preserving parent-child relationships
        let parents_with_children = request_references_and_citations_with_parents(
            &unique_ids,
            search_for,
            api_key,
            client,
            cache,
        )
        .await?;

        // MULTIPLICATION: each child inherits the parent's count
        // If parent appears 5 times and cites child D, then D gets +5 to its count
        for parent_with_children in parents_with_children {
            let parent_count = current_counts.get(&parent_with_children.parent_id);

            for child_id in parent_with_children.children {
                next_counts.add_single_with_count(child_id, parent_count);
            }
        }

        // ADDITION: add this depth's counts to the total
        all_counts.add(next_counts.clone());
        current_counts = next_counts;
    }

    Ok(all_counts)
}

#[cfg(test)]
mod test;
