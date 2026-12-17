use super::*;

/// Tests the `probable_output_size` function.
#[test]
fn probable_output_size_test() {
    assert_eq!(probable_output_size(1), 100);
    assert_eq!(probable_output_size(2), 12800);
    assert_eq!(probable_output_size(3), 1638400);
}

/// Tests the `snowball` function with invalid IDs to ensure proper error handling.
#[tokio::test]
async fn snowball_fail_invalid_ids() {
    let id_list = ["I AM AN INVALID ID", "I AM AN INVALID ID TOO"];
    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");
    let client = reqwest::Client::new();
    let error = snowball(&id_list, 2, &SearchFor::Both, &api_key, Some(&client), None)
        .await
        .unwrap_err();

    match error {
        LensError::NoValidIdsInInputList => (),
        _ => panic!("Expected NoValidIdsInInputList error"),
    }
}

/// Tests the `snowball` function with invalid IDs to ensure proper error handling.
#[tokio::test]
async fn snowball_fail_valid_but_nonexistent() {
    let id_list = ["10.9999/invalid.doi"];
    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");
    let client = reqwest::Client::new();
    let error = snowball(&id_list, 2, &SearchFor::Both, &api_key, Some(&client), None)
        .await
        .unwrap_err();

    match error {
        LensError::NoArticlesFound => (),
        _ => panic!("Expected NoArticlesFound error"),
    }
}

/// Tests the `snowball` function by expanding a network from seed IDs.
#[tokio::test]
async fn snowball_test() {
    let id_list = [
        "020-200-401-307-33X",
        "050-708-976-791-252",
        "30507730",
        "10.1016/j.nephro.2007.05.005",
    ];
    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");
    let client = reqwest::Client::new();
    let new_id = snowball(&id_list, 2, &SearchFor::Both, &api_key, Some(&client), None)
        .await
        .unwrap();

    println!("Articles found : {}", new_id.len());
    // Assertions based on expected results from the API for these specific IDs and depth
    assert!(new_id.len() >= 14080);

    let score_hashmap = new_id.into_inner();

    let max_score_lens_id = score_hashmap.iter().max_by_key(|entry| entry.1).unwrap();
    println!(
        "Best article found {} with score {}",
        max_score_lens_id.0.as_ref(),
        *max_score_lens_id.1
    );
    assert_eq!(max_score_lens_id.0.as_ref(), "020-200-401-307-33X");
    assert!(*max_score_lens_id.1 >= 61usize);

    // Take a subset of unique IDs for further testing (e.g., completing articles)
    let new_id_dedup = score_hashmap
        .into_iter()
        .enumerate()
        .filter(|&(index, _)| index < 500) // Limit to 500 for the next step
        .map(|x| x.1.0)
        .collect::<Vec<_>>();

    let articles = completion::complete_articles(&new_id_dedup, &api_key, Some(&client), None)
        .await
        .unwrap();
    assert_eq!(articles.len(), 500);
}

#[tokio::test]
async fn depth1_snowball() {
    let id_list = ["10.1111/j.1468-0262.2006.00668.x"];

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");
    let client = reqwest::Client::new();
    let direct_citations = snowball(
        &id_list,
        1,
        &SearchFor::Citations,
        &api_key,
        Some(&client),
        None,
    )
    .await
    .unwrap();

    assert!(direct_citations.len() == citations::MAX_RELATIONSHIPS_PER_ARTICLE);

    let direct_references = snowball(
        &id_list,
        1,
        &SearchFor::References,
        &api_key,
        Some(&client),
        None,
    )
    .await
    .unwrap();

    println!("Direct references : {}", direct_references.len());

    assert!(direct_references.len() >= 74);
}

/// Tests snowball with Postgres cache integration.
///
/// This test validates:
/// 1. First call populates cache (cache miss)
/// 2. Second call uses cache (cache hit)
/// 3. Results are identical with and without cache
#[tokio::test]
#[cfg(feature = "cache-postgres")]
async fn snowball_with_postgres() {
    use crate::lens::cache::postgres::PostgresBackend;
    use std::time::Instant;

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");
    let client = reqwest::Client::new();
    let id_list = ["020-200-401-307-33X", "050-708-976-791-252"];

    // Create test backend with unique schema
    let db_url = std::env::var("TEST_POSTGRES_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres@localhost/lens_test".to_string());

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros();
    let random = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    let schema_name = format!("test_snowball_{timestamp}_{random}");

    // Create schema and backend
    let pool = sqlx::PgPool::connect(&db_url).await.unwrap();
    let query = format!("CREATE SCHEMA {schema_name}");
    sqlx::raw_sql(sqlx::AssertSqlSafe(query))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let url_with_schema = format!("{db_url}?options=-c%20search_path%3D{schema_name}");
    let cache = PostgresBackend::from_url(&url_with_schema)
        .await
        .expect("Failed to create cache backend");

    // First call - should hit API and populate cache
    println!("First snowball call (populating cache)...");
    let start = Instant::now();
    let result1 = snowball(
        &id_list,
        2,
        &SearchFor::Both,
        &api_key,
        Some(&client),
        Some(&cache),
    )
    .await
    .unwrap();
    let first_duration = start.elapsed();
    println!("  Took: {:?}, Found {} IDs", first_duration, result1.len());

    // Second call - should use cache (much faster)
    println!("Second snowball call (using cache)...");
    let start = Instant::now();
    let result2 = snowball(
        &id_list,
        2,
        &SearchFor::Both,
        &api_key,
        Some(&client),
        Some(&cache),
    )
    .await
    .unwrap();
    let cached_duration = start.elapsed();
    println!("  Took: {:?}, Found {} IDs", cached_duration, result2.len());

    // Results should have same number of IDs
    assert_eq!(
        result1.len(),
        result2.len(),
        "Cached and uncached results should have same number of IDs"
    );

    // Cached call should be significantly faster
    println!(
        "✓ Cache speedup: {:.2}x faster",
        first_duration.as_secs_f64() / cached_duration.as_secs_f64()
    );
    assert!(
        cached_duration < first_duration,
        "Cached call should be faster than first call"
    );

    // Call without cache for comparison
    println!("Third call (no cache, for validation)...");
    let result_no_cache = snowball(&id_list, 2, &SearchFor::Both, &api_key, Some(&client), None)
        .await
        .unwrap();

    assert_eq!(result1, result2, "Cached results should match first call");
    assert_eq!(
        result1, result_no_cache,
        "Cached results should match no-cache call"
    );

    // Cleanup: drop schema
    let pool = sqlx::PgPool::connect(&db_url).await.unwrap();
    let query = format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE");
    sqlx::raw_sql(sqlx::AssertSqlSafe(query))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    println!("✓ snowball with Postgres cache works correctly!");
}

/// Test that requests citations and references for a PMID twice with cache.
/// This should expose a bug where PMIDs are not properly converted to LensIds
/// before cache lookup, causing the second request to fail or return incorrect results.
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn test_pmid_twice_with_cache() {
    use crate::lens::cache::sqlite::SqliteBackend;

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");
    let client = reqwest::Client::new();

    // Use PMID as input (not a LensId)
    let pmid = "30507730";
    let id_list = [pmid];

    // Create in-memory SQLite cache
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create cache backend");

    // First call - should hit API and populate cache
    println!("First snowball call with PMID (populating cache)...");
    let result1 = snowball(
        &id_list,
        1,
        &SearchFor::Both,
        &api_key,
        Some(&client),
        Some(&cache),
    )
    .await
    .expect("First snowball call failed");

    println!("  Found {} IDs", result1.len());
    assert!(
        !result1.is_empty(),
        "Should find some results on first call"
    );

    // Second call - should use cache
    println!("Second snowball call with PMID (using cache)...");
    let result2 = snowball(
        &id_list,
        1,
        &SearchFor::Both,
        &api_key,
        Some(&client),
        Some(&cache),
    )
    .await
    .expect("Second snowball call failed");

    println!("  Found {} IDs", result2.len());

    // Results should be identical
    assert_eq!(
        result1.len(),
        result2.len(),
        "Cached and uncached results should have same number of IDs"
    );
    assert_eq!(result1, result2, "Cached results should match first call");

    println!("✓ PMID can be requested twice with cache!");
}

/// Test that ID mappings are populated when fetching references/citations with non-LensId inputs
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn test_id_mapping_population_for_non_lens_id() {
    use crate::lens::cache::sqlite::SqliteBackend;

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");

    // Create an in-memory cache
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create cache backend");

    // Use a PMID (non-LensId input)
    let pmid = "11748933"; // This is a real PMID
    let ids = vec![pmid];

    // First call - should fetch from API and populate both references/citations AND id_mappings
    let result1 = request_references_and_citations_with_parents(
        &ids,
        &SearchFor::References,
        &api_key,
        None,
        Some(&cache),
    )
    .await
    .expect("First request should succeed");

    assert!(!result1.is_empty(), "Should have fetched references");

    // Check that the ID mapping was stored
    let mappings = cache
        .get_id_mapping(&[pmid.to_string()])
        .await
        .expect("Failed to retrieve mappings");

    assert_eq!(
        mappings.len(),
        1,
        "Should have stored a mapping for the PMID"
    );

    let lens_id = mappings.get(pmid).expect("Mapping should exist for PMID");
    assert_eq!(
        lens_id, &result1[0].parent_id,
        "Mapping should point to the correct LensId"
    );

    println!("✓ ID mapping was created: {} -> {}", pmid, lens_id.as_ref());
}

/// Test that ID mappings are NOT populated when fetching with LensId inputs
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn test_no_id_mapping_for_lens_id() {
    use crate::lens::cache::sqlite::SqliteBackend;

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");

    // Create an in-memory cache
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create cache backend");

    // Use a LensId directly
    let lens_id_str = "005-371-014-653-198"; // Valid LensId
    let ids = vec![lens_id_str];

    // Fetch references using LensId
    let result = request_references_and_citations_with_parents(
        &ids,
        &SearchFor::References,
        &api_key,
        None,
        Some(&cache),
    )
    .await
    .expect("Request should succeed");

    assert!(!result.is_empty(), "Should have fetched references");

    // Check that NO ID mapping was stored for the LensId
    let mappings = cache
        .get_id_mapping(&[lens_id_str.to_string()])
        .await
        .expect("Failed to retrieve mappings");

    assert_eq!(
        mappings.len(),
        0,
        "Should NOT have stored a mapping for LensId requests"
    );

    println!("✓ No ID mapping was created for LensId request (as expected)");
}

/// Test that snowball works completely offline when cache is populated
/// This validates that cached data eliminates the need for network access
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn test_snowball_offline_with_cache() {
    use crate::lens::cache::sqlite::SqliteBackend;
    use std::time::Duration;

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");

    // Create an in-memory cache
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create cache backend");

    // Use a known PMID
    let pmid = "11748933";
    let ids = vec![pmid];

    // Step 1: Populate cache with normal client (online)
    println!("Step 1: Populating cache with normal client (online)...");
    let normal_client = reqwest::Client::new();
    let result1 = request_references_and_citations_with_parents(
        &ids,
        &SearchFor::References,
        &api_key,
        Some(&normal_client),
        Some(&cache),
    )
    .await
    .expect("First request with normal client should succeed");

    assert!(!result1.is_empty(), "Should have fetched references");
    println!("  ✓ Cached {} articles", result1.len());

    // Step 2: Create a broken client that cannot make network requests
    println!("Step 2: Creating broken client (simulating offline)...");
    let broken_client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://0.0.0.0:1").expect("Failed to create invalid proxy"))
        .timeout(Duration::from_secs(1)) // Fast timeout for quick failure
        .build()
        .expect("Failed to build broken client");

    println!("  ✓ Client configured to fail all network requests");

    // Step 2.5: Verify the broken client actually fails without cache
    println!("Step 2.5: Verifying broken client fails without cache...");
    let verification_result = request_references_and_citations_with_parents(
        &[pmid],
        &SearchFor::References,
        &api_key,
        Some(&broken_client),
        None,
    )
    .await;

    assert!(
        verification_result.is_err(),
        "Broken client should fail when data is not in cache"
    );
    println!("  ✓ Confirmed: broken client cannot make network requests");

    // Step 3: Try the same query with broken client - should succeed from cache!
    println!("Step 3: Attempting same query with broken client (should work from cache)...");
    let result2 = request_references_and_citations_with_parents(
        &ids,
        &SearchFor::References,
        &api_key,
        Some(&broken_client),
        Some(&cache),
    )
    .await
    .expect("Second request should succeed from cache despite broken client");

    assert_eq!(
        result1.len(),
        result2.len(),
        "Both requests should return the same number of results"
    );
    assert_eq!(
        result1[0].parent_id, result2[0].parent_id,
        "Results should be identical"
    );

    println!("  ✓ Query succeeded using only cache (no network access)");
    println!("\n✓ OFFLINE TEST PASSED: System works without network when cache is populated!");
}
