use super::*;

/// Tests the `complete_articles` function by fetching details for known IDs.
#[tokio::test]
async fn complete_articles_test() {
    let src_id = [LensId::from(2020040130733), LensId::from(5070897679125)];

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");

    let articles = complete_articles(&src_id, &api_key, None, None)
        .await
        .unwrap();

    assert_eq!(articles.len(), src_id.len());

    for article in articles.into_iter() {
        println!("{article:#?}");
    }
}

/// Tests that `complete_articles` correctly uses caching
#[cfg(feature = "cache-sqlite")]
#[tokio::test]
async fn complete_articles_with_cache_test() {
    use crate::lens::cache::SqliteBackend;

    let src_id = [
        LensId::from(2020040130733),
        LensId::from(5070897679125),
        LensId::from(10_000_000_000_001), // Non-existent ID to test partial misses
    ];

    let api_key = dotenvy::var("LENS_API_KEY").expect("LENS_API_KEY must be set in .env file");

    // Create an in-memory cache
    let cache = SqliteBackend::from_url("sqlite::memory:")
        .await
        .expect("Failed to create cache backend");

    // First call - should fetch from API and populate cache
    let articles_first = complete_articles(&src_id[..2], &api_key, None, Some(&cache))
        .await
        .unwrap();

    assert_eq!(articles_first.len(), 2);
    println!("First call fetched {} articles", articles_first.len());

    // Verify the articles were stored in cache
    let cached = cache.get_article_data(&src_id[..2]).await.unwrap();
    assert_eq!(cached.len(), 2, "Cache should contain 2 articles");

    // Second call - should retrieve from cache (no API call needed)
    let articles_second = complete_articles(&src_id[..2], &api_key, None, Some(&cache))
        .await
        .unwrap();

    assert_eq!(articles_second.len(), 2);
    println!(
        "Second call retrieved {} articles from cache",
        articles_second.len()
    );

    // Verify the data is the same
    assert_eq!(articles_first[0].lens_id, articles_second[0].lens_id);
    assert_eq!(
        articles_first[0].article_data.title,
        articles_second[0].article_data.title
    );

    // Test partial cache hit - one cached, one new
    let mixed_ids = [src_id[0].clone(), LensId::from(5070897679125)];
    let articles_mixed = complete_articles(&mixed_ids, &api_key, None, Some(&cache))
        .await
        .unwrap();

    assert_eq!(articles_mixed.len(), 2);
    println!(
        "Mixed call (1 cached + 1 fetched) returned {} articles",
        articles_mixed.len()
    );

    // Verify cache now has all fetched articles
    let final_cached = cache.get_article_data(&mixed_ids).await.unwrap();
    assert_eq!(final_cached.len(), 2, "Cache should contain both articles");

    println!("Cache test completed successfully!");
}
