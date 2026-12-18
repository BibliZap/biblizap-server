use super::*;

#[sqlx::test]
async fn unified_postgres_database_provisions_cache_tables_and_supports_cache(
    pool: sqlx::PgPool,
) -> Result<(), sqlx::Error> {
    use biblizap_rs::lens::lensid::LensId;

    let db = Database::Postgres(pool.clone());
    let cache = db.init_cache().await.unwrap();

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename FROM pg_tables WHERE schemaname = 'public' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await?;
    for expected in [
        "_sqlx_migrations",
        "article_citations",
        "article_data",
        "article_references",
        "bbz_corpora",
        "bbz_events",
        "id_mappings",
        "pending_fetches",
    ] {
        assert!(tables.contains(&expected.to_string()), "missing {expected}");
    }

    let lens_id = LensId::try_from("000-000-000-000-010").unwrap();
    cache
        .store_id_mapping(&[("10.1000/test".to_string(), lens_id.clone())])
        .await
        .unwrap();
    let mappings = cache
        .get_id_mapping(&["10.1000/test".to_string()])
        .await
        .unwrap();
    assert_eq!(mappings.get("10.1000/test"), Some(&lens_id));
    assert!(cache.mark_as_fetching(&lens_id).await.unwrap());
    cache.clear().await.unwrap();

    Ok(())
}
