use biblizap_rs::lens::lensid::LensId;

use super::{Database, DatabaseBackendKind, POSTGRES_MIGRATOR, SQLITE_MIGRATOR, detect_backend};

#[test]
fn detect_backend_parses_schemes_and_rejects_unknown() {
    assert_eq!(
        detect_backend("postgres://user:pass@localhost/biblizap").unwrap(),
        DatabaseBackendKind::Postgres
    );
    assert_eq!(
        detect_backend("postgresql://localhost/biblizap").unwrap(),
        DatabaseBackendKind::Postgres
    );
    assert_eq!(
        detect_backend("sqlite://biblizap.db").unwrap(),
        DatabaseBackendKind::Sqlite
    );
    assert_eq!(
        detect_backend("sqlite::memory:").unwrap(),
        DatabaseBackendKind::Sqlite
    );
    assert_eq!(
        detect_backend("sqlite:///var/lib/biblizap/biblizap.db").unwrap(),
        DatabaseBackendKind::Sqlite
    );

    let mysql_err = detect_backend("mysql://alice:supersecret@localhost/biblizap").unwrap_err();
    let msg = mysql_err.to_string();
    assert!(msg.contains("mysql://"), "unexpected message: {msg}");
    assert!(!msg.contains("supersecret"), "password leaked: {msg}");
    assert!(!msg.contains("alice"), "username leaked: {msg}");

    let bare_err = detect_backend("alice:supersecret@biblizap.db").unwrap_err();
    assert!(!bare_err.to_string().contains("supersecret"));
    assert!(!bare_err.to_string().contains("alice"));
}

#[tokio::test]
async fn sqlite_migrations_apply_cleanly_and_are_idempotent() {
    let db = Database::connect("sqlite::memory:", None).await.unwrap();
    assert_eq!(db.backend_name(), "SQLite");

    db.run_migrations().await.unwrap();
    db.run_migrations().await.unwrap();
    db.ping().await.unwrap();

    let Database::Sqlite(pool) = &db else {
        panic!("expected SQLite database");
    };

    let applied_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(applied_count, SQLITE_MIGRATOR.iter().count() as i64);

    let tables: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap();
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

    let cache = db.init_cache().await.unwrap();
    let lens_id = LensId::try_from("000-000-000-000-010").unwrap();
    cache
        .store_id_mapping(&[("10.1000/sqlite".to_string(), lens_id.clone())])
        .await
        .unwrap();
    let mappings = cache
        .get_id_mapping(&["10.1000/sqlite".to_string()])
        .await
        .unwrap();
    assert_eq!(mappings.get("10.1000/sqlite"), Some(&lens_id));
    assert!(cache.mark_as_fetching(&lens_id).await.unwrap());
    cache.clear().await.unwrap();
}

#[tokio::test]
async fn sqlite_file_creates_parent_directory_and_enforces_checks() {
    struct TempDirGuard(std::path::PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let dir = TempDirGuard(std::env::temp_dir().join(format!(
        "biblizap-sqlite-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    // Include `:memory:` in the directory name to verify file URLs are not misclassified.
    let db_path = dir.0.join("nested:memory:").join("biblizap.db");
    let url = format!("sqlite://{}", db_path.display());

    let db = Database::connect(&url, None).await.unwrap();
    db.run_migrations().await.unwrap();
    assert!(db_path.exists());

    let Database::Sqlite(pool) = &db else {
        panic!("expected SQLite database");
    };
    assert!(
        sqlx::query(
            "INSERT INTO bbz_events (event_type, endpoint, request_started_ms, request_completed_ms, country_code) VALUES ('search_success', '/api', 1, 2, 'fr')"
        )
        .execute(pool)
        .await
        .is_err(),
        "lowercase country_code must fail CHECK constraint"
    );
}

#[sqlx::test(migrations = false)]
async fn postgres_migrations_apply_cleanly_and_are_idempotent(
    pool: sqlx::PgPool,
) -> Result<(), sqlx::Error> {
    let db = Database::Postgres(pool);
    db.run_migrations().await.unwrap();
    db.run_migrations().await.unwrap();
    db.ping().await?;

    let Database::Postgres(pg_pool) = &db else {
        unreachable!();
    };
    let applied_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = true")
            .fetch_one(pg_pool)
            .await?;
    assert_eq!(applied_count, POSTGRES_MIGRATOR.iter().count() as i64);

    Ok(())
}
