use super::*;

#[test]
fn database_url_and_use_cache_deserialize_from_toml() {
    let config: FileConfig = conf::Config::builder()
        .add_source(conf::File::from_str(
            r#"
database_url = "postgres://localhost/biblizap"
use_cache = false
"#,
            conf::FileFormat::Toml,
        ))
        .build()
        .unwrap()
        .try_deserialize()
        .unwrap();

    assert_eq!(
        config.database_url.as_deref(),
        Some("postgres://localhost/biblizap")
    );
    assert_eq!(config.use_cache, Some(false));
}

#[sqlx::test(migrations = false)]
async fn embedded_migrations_apply_cleanly_and_are_idempotent(
    pool: sqlx::PgPool,
) -> Result<(), sqlx::Error> {
    run_database_migrations(&pool).await.unwrap();
    // Re-running on an already-migrated database must be a no-op.
    run_database_migrations(&pool).await.unwrap();

    let applied_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = true")
            .fetch_one(&pool)
            .await?;
    assert_eq!(applied_count, DATABASE_MIGRATOR.iter().count() as i64);

    Ok(())
}

#[sqlx::test]
async fn unified_database_provisions_cache_tables_and_supports_cache(
    pool: sqlx::PgPool,
) -> Result<(), sqlx::Error> {
    use biblizap_rs::lens::{cache::CacheBackend, lensid::LensId};

    let cache = PostgresBackend::from_migrated_pool(pool.clone())
        .await
        .unwrap();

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
