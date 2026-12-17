use super::*;

fn make(dois: &[&str]) -> Corpus {
    Corpus::from(dois.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn order_independence() {
    let a = make(&[
        "10.1016/j.cell.2020",
        "10.1038/s41586-021",
        "10.1093/nar/gkaa",
    ]);
    let b = make(&[
        "10.1093/nar/gkaa",
        "10.1016/j.cell.2020",
        "10.1038/s41586-021",
    ]);
    assert_eq!(a.sha256(), b.sha256());
}

#[test]
fn different_content_different_hash() {
    let a = make(&["10.1016/j.cell.2020"]);
    let b = make(&["10.1038/s41586-021"]);
    assert_ne!(a.sha256(), b.sha256());
}

#[test]
fn deduplication() {
    let with_dups = make(&["10.1234/abc", "10.1234/abc", "10.5678/xyz"]);
    let without_dups = make(&["10.1234/abc", "10.5678/xyz"]);
    assert_eq!(with_dups.sha256(), without_dups.sha256());
}

#[test]
fn normalization_casing() {
    let lower = make(&["10.1234/abc"]);
    let upper = make(&["10.1234/ABC"]);
    assert_eq!(lower.sha256(), upper.sha256());
}

#[test]
fn normalization_whitespace() {
    let clean = make(&["10.1234/abc"]);
    let padded = make(&["  10.1234/abc  "]);
    assert_eq!(clean.sha256(), padded.sha256());
}

#[test]
fn invalid_ids_dropped() {
    let with_invalid = make(&["10.1234/abc", "not-a-doi", "https://doi.org/10.1234/abc"]);
    let clean = make(&["10.1234/abc"]);
    assert_eq!(with_invalid.sha256(), clean.sha256());
}

#[test]
fn pmids_accepted() {
    let with_pmid = make(&["10.1234/abc", "29406940"]);
    let doi_only = make(&["10.1234/abc"]);
    assert_ne!(with_pmid.sha256(), doi_only.sha256());
    // PMID alone is also valid
    let pmid_only = make(&["29406940"]);
    assert_ne!(pmid_only.sha256(), doi_only.sha256());
}

#[test]
fn serialize_deserialize_roundtrip() {
    let original = make(&["10.1016/j.cell.2020", "10.1038/s41586-021"]);
    let roundtripped = Corpus::from_flat_string(&original.to_flat_string());
    assert_eq!(original.sha256(), roundtripped.sha256());
}

#[sqlx::test]
fn database_roundtrip(pool: sqlx::PgPool) -> Result<(), CorpusError> {
    let db = crate::db::Database::Postgres(pool);
    let original = make(&["10.1016/j.cell.2020", "10.1038/s41586-021"]);
    let hash = original.save_to_database(&db).await?;
    let loaded = Corpus::load_from_database(&db, &hash).await?;
    assert_eq!(original.sha256(), loaded.sha256());
    Ok(())
}

#[tokio::test]
async fn sqlite_database_roundtrip() -> Result<(), CorpusError> {
    let db = crate::db::Database::connect("sqlite::memory:", None)
        .await
        .unwrap();
    db.run_migrations().await.unwrap();

    let original = make(&["10.1016/j.cell.2020", "10.1038/s41586-021"]);
    let hash = original.save_to_database(&db).await?;
    // Duplicate save must be idempotent (`ON CONFLICT DO NOTHING`).
    assert_eq!(original.save_to_database(&db).await?, hash);

    let loaded = Corpus::load_from_database(&db, &hash).await?;
    assert_eq!(original.sha256(), loaded.sha256());

    let missing_hash = [0u8; 32];
    assert!(matches!(
        Corpus::load_from_database(&db, &missing_hash).await,
        Err(CorpusError::DatabaseError(sqlx::Error::RowNotFound))
    ));
    Ok(())
}

#[actix_web::test]
async fn corpus_error_status_codes_and_sanitization() {
    use actix_web::{ResponseError, body::to_bytes, http::StatusCode};

    use super::CorpusApiError;

    assert_eq!(
        CorpusApiError::from(&CorpusError::InvalidHash),
        CorpusApiError::InvalidHash
    );
    assert_eq!(
        CorpusError::InvalidHash.status_code(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(CorpusError::NotFound.status_code(), StatusCode::NOT_FOUND);
    assert_eq!(
        CorpusError::InvalidExclusionHash.status_code(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        CorpusError::ExclusionCorpusNotFound.status_code(),
        StatusCode::BAD_REQUEST
    );

    let internal = CorpusError::CompressionError(std::io::Error::other("zlib secret"));
    assert_eq!(
        CorpusApiError::from(&internal),
        CorpusApiError::InternalError
    );
    assert_eq!(internal.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        to_bytes(internal.error_response().into_body())
            .await
            .unwrap(),
        "Internal server error"
    );
    assert!(internal.to_string().contains("zlib secret"));
}
