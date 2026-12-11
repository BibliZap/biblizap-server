use crate::common::{FormatQuery, epoch_ms, is_valid_id, serialized_response};
use crate::corpus;
use crate::error::{BiblizapApiError, SerializationError, text_error_response};
use crate::geoip;
use crate::tracking;

use super::AppConfig;
use actix_web::{HttpRequest, HttpResponse, ResponseError, http::StatusCode, web};
use biblizap_rs::{SearchFor, lens::cache::postgres::PostgresBackend};
use serde::Deserialize;

pub const MAX_IDS: usize = 100;

/// Rich internal error type for `POST /api` (logged on the server, projected to [`SnowballApiError`] for clients).
#[derive(Debug, thiserror::Error)]
pub enum SnowballError {
    #[error("Invalid request: {0}")]
    InvalidRequest(#[from] serde_json::Error),
    #[error(transparent)]
    Biblizap(#[from] biblizap_rs::Error),
    #[error(transparent)]
    Corpus(#[from] corpus::CorpusError),
    #[error(transparent)]
    Serialization(#[from] SerializationError),
    #[error("Invalid identifier format: '{0}' is neither a valid DOI nor PMID")]
    InvalidIdFormat(String),
    #[error("Too many identifiers: maximum {MAX_IDS} allowed, got {0}")]
    TooManyIds(usize),
    #[error("No valid identifiers provided")]
    NoValidIds,
}

/// Client-safe projection of [`SnowballError`] returned over HTTP.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SnowballApiError {
    #[error("Invalid search parameters")]
    InvalidParameters,
    #[error("Invalid identifier format: '{0}' is neither a valid DOI nor PMID")]
    InvalidIdFormat(String),
    #[error("Too many identifiers: maximum {MAX_IDS} allowed, got {0}")]
    TooManyIds(usize),
    #[error("No valid identifiers provided")]
    NoValidIds,
    #[error(transparent)]
    Corpus(#[from] corpus::CorpusApiError),
    #[error(transparent)]
    ResearchApi(#[from] BiblizapApiError),
    #[error("Internal server error")]
    InternalError,
}

impl From<&SnowballError> for SnowballApiError {
    fn from(error: &SnowballError) -> Self {
        match error {
            SnowballError::InvalidRequest(_) => Self::InvalidParameters,
            SnowballError::InvalidIdFormat(id) => Self::InvalidIdFormat(id.clone()),
            SnowballError::TooManyIds(count) => Self::TooManyIds(*count),
            SnowballError::NoValidIds => Self::NoValidIds,
            SnowballError::Corpus(err) => Self::Corpus(corpus::CorpusApiError::from(err)),
            SnowballError::Biblizap(err) => Self::ResearchApi(BiblizapApiError::from(err)),
            SnowballError::Serialization(_) => Self::InternalError,
        }
    }
}

impl ResponseError for SnowballApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::InvalidParameters
            | Self::InvalidIdFormat(_)
            | Self::TooManyIds(_)
            | Self::NoValidIds => StatusCode::BAD_REQUEST,
            Self::Corpus(err) => err.status_code(),
            Self::ResearchApi(err) => err.status_code(),
            Self::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        text_error_response(self.status_code(), self.to_string())
    }
}

impl ResponseError for SnowballError {
    fn status_code(&self) -> StatusCode {
        SnowballApiError::from(self).status_code()
    }

    fn error_response(&self) -> HttpResponse {
        SnowballApiError::from(self).error_response()
    }
}

/// Parameters received from the frontend for the snowball search.
#[derive(Debug, Deserialize)]
struct SnowballParameters {
    output_max_size: String,
    depth: u8,
    input_id_list: Vec<String>,
    search_for: SearchFor,
    #[serde(default)]
    exclude_corpus_hashes: Vec<String>,
}

/// Handles the core logic of performing the snowball search using biblizap-rs.
/// Takes the request body (JSON string) and the Lens API key.
/// Returns the matching articles or an error.
async fn handle_request(
    req_body: &str,
    lens_api_key: &str,
    cache_backend: &PostgresBackend,
    database_pool: &sqlx::PgPool,
) -> Result<Vec<biblizap_rs::Article>, SnowballError> {
    let parameters = serde_json::from_str::<SnowballParameters>(req_body)?;
    log::info!("Received request: {:?}", parameters);

    // Server-side validation: enforce the seed limit independently of the frontend.
    if parameters.input_id_list.len() > MAX_IDS {
        return Err(SnowballError::TooManyIds(parameters.input_id_list.len()));
    }

    // Server-side validation: ensure at least one ID
    if parameters.input_id_list.is_empty() {
        return Err(SnowballError::NoValidIds);
    }

    // Server-side validation: check each ID is valid DOI or PMID
    for id in &parameters.input_id_list {
        if !is_valid_id(id) {
            return Err(SnowballError::InvalidIdFormat(id.clone()));
        }
    }
    let excluded_dois =
        corpus::load_excluded_dois(database_pool, &parameters.exclude_corpus_hashes).await?;
    let snowball = biblizap_rs::snowball_with_exclusions(
        &parameters.input_id_list,
        parameters.depth.clamp(1, 2),
        parameters
            .output_max_size
            .parse::<usize>()
            .unwrap_or(usize::MAX)
            .clamp(1, usize::MAX),
        &parameters.search_for,
        lens_api_key,
        None,
        Some(cache_backend),
        &excluded_dois,
    )
    .await?;

    Ok(snowball)
}

/// Actix-web handler for the `/api` endpoint.
/// Receives the request body, extracts parameters, performs the snowball search,
/// and returns the results as `postcard` (default) or JSON when `?format=json` is requested.
pub async fn snowball_request(
    req: HttpRequest,
    query: web::Query<FormatQuery>,
    req_body: String,
    config: web::Data<AppConfig>,
) -> Result<HttpResponse, SnowballError> {
    let request_started_ms = epoch_ms();
    let request_inputs = serde_json::from_str::<serde_json::Value>(&req_body).ok();
    let result: Result<(usize, HttpResponse), SnowballError> = async {
        let articles = handle_request(
            &req_body,
            &config.lens_api_key,
            &config.cache_backend,
            &config.database_pool,
        )
        .await?;
        let article_count = articles.len();
        let response = serialized_response(&articles, query.format)?;
        Ok((article_count, response))
    }
    .await;
    let request_completed_ms = epoch_ms();

    let pool = config.database_pool.clone();

    match result {
        Ok((article_count, response)) => {
            let country_code = match geoip::request_country(&req) {
                Ok(code) => code,
                Err(error) => {
                    log::warn!("GeoIP lookup failed: {error}");
                    None
                }
            };
            tracking::log_search_success(
                article_count,
                request_started_ms,
                request_completed_ms,
                request_inputs,
                country_code,
                pool,
            );
            log::info!(
                "Request completed successfully ({article_count} articles, {:?})",
                query.format
            );
            Ok(response)
        }
        Err(error) => {
            log::error!("Request failed: {error:?}");
            tracking::log_search_error(
                error.to_string(),
                request_started_ms,
                request_completed_ms,
                request_inputs,
                pool,
            );
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use actix_web::{ResponseError, body::to_bytes, http::StatusCode};

    use super::{SnowballApiError, SnowballError, SnowballParameters};
    use crate::corpus::CorpusError;

    #[test]
    fn exclusion_hashes_are_optional_in_api_requests() {
        let base = r#"{"output_max_size":"100","depth":2,"input_id_list":["10.1234/example"],"search_for":"Both"}"#;
        let request: SnowballParameters = serde_json::from_str(base).unwrap();
        assert!(request.exclude_corpus_hashes.is_empty());

        let with_hashes = r#"{"output_max_size":"100","depth":2,"input_id_list":["10.1234/example"],"search_for":"Both","exclude_corpus_hashes":["abc","def"]}"#;
        let request: SnowballParameters = serde_json::from_str(with_hashes).unwrap();
        assert_eq!(request.exclude_corpus_hashes, ["abc", "def"]);
    }

    #[actix_web::test]
    async fn snowball_error_maps_validation_and_delegates_domain_errors() {
        let json_err = serde_json::from_str::<SnowballParameters>("{}").unwrap_err();
        let invalid_req = SnowballError::from(json_err);
        assert_eq!(
            SnowballApiError::from(&invalid_req),
            SnowballApiError::InvalidParameters
        );
        assert_eq!(invalid_req.status_code(), StatusCode::BAD_REQUEST);
        assert_eq!(
            to_bytes(invalid_req.error_response().into_body())
                .await
                .unwrap(),
            "Invalid search parameters"
        );
        assert!(invalid_req.to_string().contains("missing field"));

        for err in [
            SnowballError::InvalidIdFormat("oops".to_string()),
            SnowballError::TooManyIds(101),
            SnowballError::NoValidIds,
            SnowballError::from(CorpusError::InvalidExclusionHash),
            SnowballError::from(CorpusError::ExclusionCorpusNotFound),
        ] {
            assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
            assert_eq!(
                to_bytes(err.error_response().into_body()).await.unwrap(),
                err.to_string()
            );
        }
    }
}
