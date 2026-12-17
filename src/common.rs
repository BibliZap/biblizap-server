use std::time::{SystemTime, UNIX_EPOCH};

use actix_web::HttpResponse;
use serde::{Deserialize, Serialize};

use crate::error::SerializationError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResponseFormat {
    #[default]
    Postcard,
    Json,
}

#[derive(Debug, Default, Deserialize)]
pub struct FormatQuery {
    #[serde(default)]
    pub format: ResponseFormat,
}

/// Serializes `value` as `postcard` (default) or JSON into an HTTP 200 response.
pub fn serialized_response<T: Serialize>(
    value: &T,
    format: ResponseFormat,
) -> Result<HttpResponse, SerializationError> {
    match format {
        ResponseFormat::Postcard => {
            let payload = postcard::to_stdvec(value)?;
            Ok(HttpResponse::Ok()
                .content_type("application/octet-stream")
                .body(payload))
        }
        ResponseFormat::Json => {
            let payload = serde_json::to_vec(value)?;
            Ok(HttpResponse::Ok()
                .content_type("application/json")
                .body(payload))
        }
    }
}

/// Validates if a string is a valid DOI.
/// DOIs start with "10." followed by at least 4 digits, a "/", and a suffix.
pub fn is_valid_doi(s: &str) -> bool {
    s.starts_with("10.")
        && s.len() > 7  // Minimum: "10.1234/x"
        && s.contains('/')
        && s.chars().skip(3).take_while(|c| c.is_ascii_digit()).count() >= 4
}

/// Validates if a string is a valid PMID.
/// PMIDs are purely numeric identifiers.
pub fn is_valid_pmid(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// Validates if a string is either a valid DOI or PMID.
pub fn is_valid_id(s: &str) -> bool {
    is_valid_doi(s) || is_valid_pmid(s)
}

pub fn epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod test;
