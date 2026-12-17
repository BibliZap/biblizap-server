//! BibliZap is a library for building citation networks starting from seed articles.
//!
//! It interacts with APIs like Lens.org and PubMed to retrieve article data
//! and expand the network by finding references and citations.
use lens::lensid;
use std::collections::HashSet;

pub mod common;
pub mod lens;
pub mod pubmed;

pub use common::SearchFor;
use thiserror::Error;

use crate::lens::{cache::CacheBackend, lensid::LensId};

#[path = "../../shared/article.rs"]
mod shared_article;

pub use shared_article::Article;

#[derive(Error, Debug)]
pub enum Error {
    #[error(transparent)]
    LensError(#[from] lens::error::LensError),
}

fn compare_ranked_articles(
    (id_a, article_a): &(LensId, Article),
    (id_b, article_b): &(LensId, Article),
) -> std::cmp::Ordering {
    article_b
        .score
        .cmp(&article_a.score)
        .then_with(|| id_a.cmp(id_b))
}

fn is_excluded_by_doi(
    article: &lens::article::ArticleWithData,
    excluded_dois: &HashSet<String>,
) -> bool {
    article
        .article_data
        .external_ids
        .as_ref()
        .is_some_and(|ids| {
            ids.doi
                .iter()
                .any(|doi| excluded_dois.contains(&doi.trim().to_lowercase()))
        })
}

impl From<lens::article::Article> for Article {
    fn from(article: lens::article::Article) -> Self {
        Article {
            first_author: article.first_author_name(),
            year_published: article.year_published,
            journal: article.journal(),
            title: article.title.to_owned(),
            summary: article.summary.to_owned(),
            doi: article.doi(),
            pmid: article.pmid(),
            citations: article.scholarly_citations_count,
            score: None,
        }
    }
}

impl From<lens::article::ArticleWithData> for Article {
    fn from(article_with_data: lens::article::ArticleWithData) -> Self {
        let article_data = article_with_data.article_data;
        let external_ids = article_data.external_ids;

        let doi = external_ids
            .as_ref()
            .and_then(|ids| ids.doi.first().cloned());

        let pmid = external_ids
            .as_ref()
            .and_then(|ids| ids.pmid.first().cloned());

        let first_author = article_data
            .authors
            .as_ref()
            .and_then(|authors| authors.first())
            .map(|author| {
                format!(
                    "{} {}",
                    author.first_name.clone().unwrap_or_default(),
                    author.last_name.clone().unwrap_or_default()
                )
            });

        let journal = article_data
            .source
            .as_ref()
            .and_then(|source| source.title.clone());

        Article {
            first_author,
            year_published: article_data.year_published,
            journal,
            title: article_data.title,
            summary: article_data.summary,
            doi,
            pmid,
            citations: article_data.scholarly_citations_count,
            score: None,
        }
    }
}

/// Expands a citation network starting from a set of seed articles.
///
/// This function performs a "snowballing" process, iteratively finding
/// references and/or citations for the current set of articles and adding
/// new articles to the network until the desired depth is reached or
/// no new articles are found.
///
/// # Arguments
///
/// * `id_list`: A slice of article identifiers (LensIds, PMIDs, DOIs, etc.).
/// * `max_depth`: The maximum depth of the snowballing process. A depth of 0 means only
///   the seed articles are returned. A depth of 1 means seed articles and their
///   direct references/citations are included, and so on.
/// * `output_max_size`: Maximum number of articles to return (top N by score).
/// * `search_for`: Specifies whether to search for references, citations, or both.
/// * `api_key`: The API key for Lens.org. Required for using the Lens.org API.
/// * `client`: Optional `reqwest::Client` for making HTTP requests. If `None`, a new client is created.
///   Pass a custom client to configure proxies, timeouts, headers, etc.
/// * `cache`: Optional cache backend for storing and retrieving data.
///
/// # Returns
///
/// A `Result` containing up to `output_max_size` `Article` structs sorted by
/// descending score, then ascending Lens ID. The same ordering determines
/// which articles are retained at the size cutoff.
/// Returns an `Error` if the operation fails.
pub async fn snowball<S>(
    id_list: &[S],
    max_depth: u8,
    output_max_size: usize,
    search_for: &SearchFor,
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn CacheBackend>,
) -> Result<Vec<Article>, Error>
where
    S: AsRef<str>,
{
    snowball_with_exclusions(
        id_list,
        max_depth,
        output_max_size,
        search_for,
        api_key,
        client,
        cache,
        &HashSet::new(),
    )
    .await
}

/// Runs the same citation search, but applies DOI exclusions before the output
/// limit. Exclusions do not affect citation traversal or scores.
// Keep explicit parameters to avoid breaking the public library signature.
#[allow(clippy::too_many_arguments)]
pub async fn snowball_with_exclusions<S>(
    id_list: &[S],
    max_depth: u8,
    output_max_size: usize,
    search_for: &SearchFor,
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn CacheBackend>,
    excluded_dois: &HashSet<String>,
) -> Result<Vec<Article>, Error>
where
    S: AsRef<str>,
{
    // Create a client if none provided
    let client_ref = match client {
        Some(c) => c,
        None => &reqwest::Client::new(),
    };

    let snowball_id = lens::snowball(
        id_list,
        max_depth,
        search_for,
        api_key,
        Some(client_ref),
        cache,
    )
    .await?;

    let score_hashmap = snowball_id.into_inner();
    let mut ranked_ids = score_hashmap.iter().collect::<Vec<_>>();
    ranked_ids.sort_by(|(id_a, score_a), (id_b, score_b)| {
        score_b.cmp(score_a).then_with(|| id_a.cmp(id_b))
    });
    let mut articles_kv = Vec::<(lensid::LensId, Article)>::new();
    if excluded_dois.is_empty() || output_max_size >= ranked_ids.len() {
        // Keep a single completion call without exclusions, or when the limit
        // covers the whole graph. complete_articles chunks requests itself.
        let selected_id: Vec<LensId> = ranked_ids
            .iter()
            .take(output_max_size)
            .map(|(id, _)| (*id).clone())
            .collect();
        let completed =
            lens::complete_articles(&selected_id, api_key, Some(client_ref), cache).await?;
        for lens_article in completed {
            if is_excluded_by_doi(&lens_article, excluded_dois) {
                continue;
            }
            let id = lens_article.lens_id.clone();
            let mut article = Article::from(lens_article);
            article.score = score_hashmap.get(&id).map(|score| *score as i32);
            articles_kv.push((id, article));
        }
    } else {
        // DOI metadata is not available in the citation graph. Complete ranked
        // candidates in batches until N non-excluded articles have been found.
        let mut next = 0;
        let mut refill_batch_size = output_max_size.clamp(1, 1000);
        while next < ranked_ids.len() && articles_kv.len() < output_max_size {
            let needed = output_max_size - articles_kv.len();
            let count = needed.max(refill_batch_size).min(1000);
            let end = next.saturating_add(count).min(ranked_ids.len());
            let ids: Vec<LensId> = ranked_ids[next..end]
                .iter()
                .map(|(id, _)| (*id).clone())
                .collect();
            next = end;
            let completed = lens::complete_articles(&ids, api_key, Some(client_ref), cache).await?;
            let before = articles_kv.len();
            for lens_article in completed {
                if is_excluded_by_doi(&lens_article, excluded_dois) {
                    continue;
                }
                let id = lens_article.lens_id.clone();
                let mut article = Article::from(lens_article);
                article.score = score_hashmap.get(&id).map(|score| *score as i32);
                articles_kv.push((id, article));
            }
            refill_batch_size = if articles_kv.len() == before {
                refill_batch_size.saturating_mul(2).min(1000)
            } else {
                output_max_size
                    .saturating_sub(articles_kv.len())
                    .clamp(1, 1000)
            };
        }
    }

    articles_kv.retain(|(_, article)| article.score.is_some());
    articles_kv.sort_by(compare_ranked_articles);
    articles_kv.truncate(output_max_size);

    Ok(articles_kv
        .into_iter()
        .map(|(_, article)| article)
        .collect())
}

/// Fetches full article metadata for a mixed list of raw identifiers.
///
/// Accepts DOIs, PMIDs, and Lens IDs in any combination. Resolution from
/// DOI/PMID to internal `LensId` is handled automatically, using the id-mapping
/// and article-data caches as both a read and write layer.
///
/// # Arguments
///
/// * `raw_ids` – Slice of identifiers in any supported format.
/// * `api_key` – Lens.org API key.
/// * `client` – Optional `reqwest::Client`; a new one is created if `None`.
/// * `cache` – Optional cache backend; results are stored when provided.
///
/// # Returns
///
/// A `Vec<Article>` with one entry per identifier successfully resolved.
pub async fn enrich_by_raw_ids(
    raw_ids: &[&str],
    api_key: &str,
    client: Option<&reqwest::Client>,
    cache: Option<&dyn lens::cache::CacheBackend>,
) -> Result<Vec<Article>, Error> {
    let articles = lens::complete_articles_by_raw_ids(raw_ids, api_key, client, cache).await?;
    Ok(articles.into_iter().map(Article::from).collect())
}

#[cfg(test)]
mod test;
