use std::collections::{BTreeSet, HashSet};

use actix_web::{HttpResponse, ResponseError, http::StatusCode, web};

use crate::AppConfig;
use crate::common::{FormatQuery, serialized_response};
use crate::error::{BiblizapApiError, SerializationError, text_error_response};

fn decode_hash_hex(raw: &str) -> Result<[u8; 32], CorpusError> {
    hex::decode(raw)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(CorpusError::InvalidHash)
}

async fn load_corpus_by_hex(pool: &sqlx::PgPool, hash_hex: &str) -> Result<Corpus, CorpusError> {
    let hash_bytes = decode_hash_hex(hash_hex)?;
    Corpus::load_from_database(pool, &hash_bytes)
        .await
        .map_err(|err| match err {
            CorpusError::DatabaseError(sqlx::Error::RowNotFound) => CorpusError::NotFound,
            other => other,
        })
}

pub async fn upload_corpus(
    req_body: String,
    config: web::Data<AppConfig>,
) -> Result<HttpResponse, CorpusError> {
    let corpus = Corpus::from_flat_string(&req_body);
    let hash = corpus.save_to_database(&config.database_pool).await?;
    Ok(HttpResponse::Ok().body(hex::encode(hash)))
}

pub async fn download_corpus(
    path: web::Path<String>,
    config: web::Data<AppConfig>,
) -> Result<HttpResponse, CorpusError> {
    let corpus = load_corpus_by_hex(&config.database_pool, path.as_str()).await?;
    Ok(HttpResponse::Ok().body(corpus.to_flat_string()))
}

pub async fn enrich_corpus(
    path: web::Path<String>,
    query: web::Query<FormatQuery>,
    config: web::Data<AppConfig>,
) -> Result<HttpResponse, CorpusError> {
    let corpus = load_corpus_by_hex(&config.database_pool, path.as_str()).await?;
    let id_strings: Vec<String> = corpus.into();
    let doi_strs: Vec<&str> = id_strings.iter().map(String::as_str).collect();

    let articles = biblizap_rs::enrich_by_raw_ids(
        &doi_strs,
        &config.lens_api_key,
        None,
        Some(&config.cache_backend),
    )
    .await?;

    Ok(serialized_response(&articles, query.format)?)
}

#[derive(Debug, thiserror::Error)]
pub enum CorpusError {
    #[error("Invalid hash format")]
    InvalidHash,
    #[error("Corpus not found")]
    NotFound,
    #[error("Database error: {0}")]
    DatabaseError(#[from] sqlx::Error),
    #[error("Compression error: {0}")]
    CompressionError(#[from] std::io::Error),
    #[error("Invalid exclusion corpus hash")]
    InvalidExclusionHash,
    #[error("Exclusion corpus not found")]
    ExclusionCorpusNotFound,
    #[error(transparent)]
    Biblizap(#[from] biblizap_rs::Error),
    #[error(transparent)]
    Serialization(#[from] SerializationError),
}

/// Client-safe projection of [`CorpusError`] returned over HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CorpusApiError {
    #[error("Invalid hash format")]
    InvalidHash,
    #[error("Corpus not found")]
    NotFound,
    #[error("Invalid exclusion corpus hash")]
    InvalidExclusionHash,
    #[error("Exclusion corpus not found")]
    ExclusionCorpusNotFound,
    #[error(transparent)]
    ResearchApi(#[from] BiblizapApiError),
    #[error("Internal server error")]
    InternalError,
}

impl From<&CorpusError> for CorpusApiError {
    fn from(error: &CorpusError) -> Self {
        match error {
            CorpusError::InvalidHash => Self::InvalidHash,
            CorpusError::NotFound | CorpusError::DatabaseError(sqlx::Error::RowNotFound) => {
                Self::NotFound
            }
            CorpusError::InvalidExclusionHash => Self::InvalidExclusionHash,
            CorpusError::ExclusionCorpusNotFound => Self::ExclusionCorpusNotFound,
            CorpusError::Biblizap(err) => Self::ResearchApi(BiblizapApiError::from(err)),
            CorpusError::DatabaseError(_)
            | CorpusError::CompressionError(_)
            | CorpusError::Serialization(_) => Self::InternalError,
        }
    }
}

impl ResponseError for CorpusApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::InvalidHash | Self::InvalidExclusionHash | Self::ExclusionCorpusNotFound => {
                StatusCode::BAD_REQUEST
            }
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::ResearchApi(err) => err.status_code(),
            Self::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        text_error_response(self.status_code(), self.to_string())
    }
}

impl ResponseError for CorpusError {
    fn status_code(&self) -> StatusCode {
        CorpusApiError::from(self).status_code()
    }

    fn error_response(&self) -> HttpResponse {
        CorpusApiError::from(self).error_response()
    }
}

/// Loads the DOI identifiers stored in exclusion corpora. The search result
/// filter is DOI-based, matching the identifiers extracted from RIS/NBIB files.
pub async fn load_excluded_dois(
    pool: &sqlx::PgPool,
    hashes: &[String],
) -> Result<HashSet<String>, CorpusError> {
    let mut excluded = HashSet::new();
    for hash_hex in hashes {
        let hash = decode_hash_hex(hash_hex).map_err(|_| CorpusError::InvalidExclusionHash)?;
        let corpus = match Corpus::load_from_database(pool, &hash).await {
            Ok(corpus) => corpus,
            Err(CorpusError::DatabaseError(sqlx::Error::RowNotFound)) => {
                return Err(CorpusError::ExclusionCorpusNotFound);
            }
            Err(error) => return Err(error),
        };
        excluded.extend(
            corpus
                .ids
                .into_iter()
                .map(|id| id.0)
                .filter(|id| crate::common::is_valid_doi(id)),
        );
    }
    Ok(excluded)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Identifier(String);

impl Identifier {
    fn new(s: &str) -> Option<Self> {
        let normalized = s.trim().to_lowercase();
        crate::common::is_valid_id(&normalized).then(|| Identifier(normalized))
    }
}

#[derive(Debug, Clone)]
struct Corpus {
    ids: BTreeSet<Identifier>,
}

impl Corpus {
    pub fn to_flat_string(&self) -> String {
        self.ids
            .iter()
            .map(|id| id.0.clone())
            .collect::<Vec<String>>()
            .join("\n")
    }

    pub fn from_flat_string(flat: &str) -> Self {
        let ids = flat
            .lines()
            .filter_map(|line| Identifier::new(line))
            .collect::<BTreeSet<Identifier>>();
        Corpus { ids }
    }

    pub fn sha256(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        for id in &self.ids {
            hasher.update(id.0.as_bytes());
            hasher.update(b"\n");
        }
        hasher.finalize().into()
    }

    pub fn compress(&self) -> Result<Vec<u8>, CorpusError> {
        use zstd::stream::encode_all;
        let flat_string = self.to_flat_string();
        Ok(encode_all(flat_string.as_bytes(), 0)?)
    }
}

impl From<BTreeSet<Identifier>> for Corpus {
    fn from(ids: BTreeSet<Identifier>) -> Self {
        Self { ids }
    }
}

impl From<Corpus> for BTreeSet<Identifier> {
    fn from(corpus: Corpus) -> Self {
        corpus.ids
    }
}

impl From<Vec<String>> for Corpus {
    fn from(id_strings: Vec<String>) -> Self {
        let ids: BTreeSet<Identifier> = id_strings
            .into_iter()
            .filter_map(|s| Identifier::new(&s))
            .collect();
        Self { ids }
    }
}

impl From<Corpus> for Vec<String> {
    fn from(corpus: Corpus) -> Self {
        corpus.ids.into_iter().map(|id| id.0).collect()
    }
}

impl Corpus {
    pub async fn save_to_database(&self, pool: &sqlx::PgPool) -> Result<[u8; 32], CorpusError> {
        let hash = self.sha256();
        let compressed_blob = self.compress()?;
        let _ = sqlx::query!(
            r#"
            INSERT INTO bbz_corpora (hash, data)
            VALUES ($1, $2)
            ON CONFLICT (hash) DO NOTHING
            "#,
            &hash,
            &compressed_blob
        )
        .execute(pool)
        .await?;

        Ok(hash)
    }

    pub async fn load_from_database(
        pool: &sqlx::PgPool,
        hash: &[u8; 32],
    ) -> Result<Self, CorpusError> {
        let record = sqlx::query!(
            r#"
            SELECT data
            FROM bbz_corpora
            WHERE hash = $1
            "#,
            hash
        )
        .fetch_one(pool)
        .await?;

        let compressed_blob = record.data;
        let decompressed_data = zstd::stream::decode_all(&compressed_blob[..])?;
        let flat_string = String::from_utf8(decompressed_data).map_err(|e| {
            CorpusError::CompressionError(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        })?;
        Ok(Corpus::from_flat_string(&flat_string))
    }
}

#[cfg(test)]
mod tests {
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
        let original = make(&["10.1016/j.cell.2020", "10.1038/s41586-021"]);
        let hash = original.save_to_database(&pool).await?;
        let loaded = Corpus::load_from_database(&pool, &hash).await?;
        assert_eq!(original.sha256(), loaded.sha256());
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
}
