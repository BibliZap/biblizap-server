use super::*;

#[test]
fn ranking_uses_score_then_lens_id_regardless_of_citations() {
    let article = |score, citations| Article {
        first_author: None,
        year_published: None,
        journal: None,
        title: None,
        summary: None,
        doi: None,
        pmid: None,
        citations,
        score: Some(score),
    };
    let mut ranked = vec![
        (LensId::from(4), article(5, Some(500))),
        (LensId::from(3), article(5, Some(100))),
        (LensId::from(2), article(6, None)),
        (LensId::from(1), article(5, None)),
    ];

    ranked.sort_by(compare_ranked_articles);

    assert_eq!(
        ranked.into_iter().map(|(id, _)| id).collect::<Vec<_>>(),
        vec![
            LensId::from(2),
            LensId::from(1),
            LensId::from(3),
            LensId::from(4)
        ]
    );
}

#[test]
fn doi_exclusions_match_any_identifier_case_insensitively() {
    let article = lens::article::ArticleWithData {
        lens_id: LensId::from(1),
        article_data: lens::article::ArticleData {
            title: None,
            summary: None,
            scholarly_citations_count: None,
            external_ids: Some(lens::article::ExternalIds {
                doi: vec!["10.1234/other".into(), " 10.1234/EXCLUDED ".into()],
                pmid: vec!["12345".into()],
            }),
            authors: None,
            source: None,
            year_published: None,
        },
    };
    assert!(is_excluded_by_doi(
        &article,
        &HashSet::from(["10.1234/excluded".into()])
    ));
    assert!(!is_excluded_by_doi(
        &article,
        &HashSet::from(["10.1234/unrelated".into()])
    ));
}

/// Helper function to get API key from environment
#[cfg(feature = "cache-sqlite")]
fn get_api_key() -> String {
    dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file")
}

/// Test that the full snowball API (including article completion) works completely offline when cache is populated.
///
/// This validates that:
/// 1. Cached citation/reference data eliminates the need for network access during snowballing
/// 2. Cached article data eliminates the need for network access during article completion
/// 3. The entire public API workflow can operate offline from cache
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn test_snowball_offline_with_cache() {
    use crate::lens::cache::sqlite::SqliteBackend;

    let api_key = get_api_key();

    // Create an in-memory cache
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create cache backend");

    // Use a known PMID
    let pmid = "11748933";
    let ids = vec![pmid];

    // Step 1: Populate cache with normal client (online)
    println!("Step 1: Populating cache with snowball() using normal client (online)...");
    let result1 = snowball(
        &ids,
        1,  // depth 1
        20, // get 20 articles
        &SearchFor::References,
        &api_key,
        None, // Use default client
        Some(&cache),
    )
    .await
    .expect("First snowball call with normal client should succeed");

    assert!(
        !result1.is_empty(),
        "Should have fetched and completed articles"
    );
    println!("  ✓ Cached and completed {} articles", result1.len());

    // Verify articles have full data populated
    assert!(
        result1.iter().any(|a| a.title.is_some()),
        "Articles should have titles"
    );
    assert!(
        result1.iter().all(|a| a.score.is_some()),
        "All articles should have scores"
    );

    // Step 2: Create a broken client that cannot make network requests
    println!("Step 2: Creating broken client (simulating offline)...");
    let broken_client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://0.0.0.0:1").expect("Failed to create invalid proxy"))
        .timeout(std::time::Duration::from_secs(1)) // Fast timeout for quick failure
        .build()
        .expect("Failed to build broken client");

    println!("  ✓ Client configured to fail all network requests");

    // Step 2.5: Verify the broken client actually fails without cache
    println!("Step 2.5: Verifying broken client fails without cache...");
    let verification_result = snowball(
        &[pmid],
        1,
        20,
        &SearchFor::References,
        &api_key,
        Some(&broken_client),
        None, // No cache
    )
    .await;

    assert!(
        verification_result.is_err(),
        "Broken client should fail when data is not in cache"
    );
    println!("  ✓ Confirmed: broken client cannot make network requests");

    // Step 3: Try the same query with broken client + cache - should succeed completely offline!
    println!(
        "Step 3: Attempting same snowball() with broken client + cache (should work offline)..."
    );
    let result2 = snowball(
        &ids,
        1,
        20,
        &SearchFor::References,
        &api_key,
        Some(&broken_client),
        Some(&cache),
    )
    .await
    .expect("Second snowball call should succeed from cache despite broken client");

    assert_eq!(
        result1.len(),
        result2.len(),
        "Both snowball calls should return the same number of articles"
    );

    // Verify the articles have the same scores (proving they came from cache)
    let scores1: Vec<i32> = result1.iter().filter_map(|a| a.score).collect();
    let scores2: Vec<i32> = result2.iter().filter_map(|a| a.score).collect();
    assert_eq!(scores1, scores2, "Scores should be identical from cache");

    // Verify full article data is present (not just IDs)
    assert!(
        result2.iter().any(|a| a.title.is_some()),
        "Cached articles should have complete data including titles"
    );
    assert!(
        result2.iter().any(|a| a.first_author.is_some()),
        "Cached articles should have author information"
    );

    println!("  ✓ Snowball query succeeded using broken client + cache (no network access)");
    println!("  ✓ Article completion worked from cache with broken client");
    println!(
        "\n✓ OFFLINE TEST PASSED: Full public API works offline with broken client when cache is populated!"
    );
}

/// Test Article conversion from lens::article::Article
#[test]
fn test_article_from_lens_article_conversion() {
    use crate::lens::article::Article as LensArticle;
    use crate::lens::lensid::LensId;

    let lens_article = LensArticle {
        lens_id: LensId::from(12345678901234),
        title: Some("Test Article".to_string()),
        summary: Some("Test summary".to_string()),
        year_published: Some(2020),
        scholarly_citations_count: Some(42),
        external_ids: None,
        authors: None,
        source: None,
    };

    let article: Article = lens_article.into();

    assert_eq!(article.title, Some("Test Article".to_string()));
    assert_eq!(article.summary, Some("Test summary".to_string()));
    assert_eq!(article.year_published, Some(2020));
    assert_eq!(article.citations, Some(42));
    assert_eq!(article.score, None); // Score is not set during conversion
}

/// Test that `enrich_by_raw_ids` resolves DOIs to full article metadata and that a
/// second call with a broken network client succeeds entirely from cache.
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn test_enrich_by_raw_ids_cache() {
    use crate::lens::cache::sqlite::SqliteBackend;

    let api_key = get_api_key();
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create in-memory cache");

    const DOIS: &[&str] = &["10.2196/64348", "10.1093/ckj/sfaf308"];
    const EXPECTED_TITLES: &[&str] = &[
        "Token Probabilities to Mitigate Large Language Models Overconfidence in Answering Medical Questions: Quantitative Study",
        "ECOSBot: a multicenter validation pilot study of a generative AI tool for OSCE-based nephrology training",
    ];

    // --- First call: real network, populates cache ---
    println!("Pass 1: fetching via Lens API and populating cache...");
    let result1 = enrich_by_raw_ids(DOIS, &api_key, None, Some(&cache))
        .await
        .expect("First enrich_by_raw_ids call should succeed");

    assert_eq!(result1.len(), 2, "Should return one article per DOI");

    for expected in EXPECTED_TITLES {
        assert!(
            result1
                .iter()
                .any(|a| a.title.as_deref().is_some_and(|t| t.contains(expected))),
            "Expected title fragment not found: {expected}"
        );
    }
    println!("  ✓ Both articles resolved with correct titles");

    // --- Second call: broken client, must hit cache ---
    println!("Pass 2: re-querying with broken client (offline cache hit)...");
    let broken_client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://0.0.0.0:1").expect("invalid proxy"))
        .timeout(std::time::Duration::from_secs(1))
        .build()
        .expect("Failed to build broken client");

    let result2 = enrich_by_raw_ids(DOIS, &api_key, Some(&broken_client), Some(&cache))
        .await
        .expect("Second enrich_by_raw_ids call should succeed from cache");

    assert_eq!(result1.len(), result2.len(), "Cache hit count must match");

    let titles1: Vec<Option<&str>> = result1.iter().map(|a| a.title.as_deref()).collect();
    let titles2: Vec<Option<&str>> = result2.iter().map(|a| a.title.as_deref()).collect();
    assert_eq!(titles1, titles2, "Titles must be identical on cache hit");

    println!("  ✓ Cache hit confirmed — identical results without network access");
}
