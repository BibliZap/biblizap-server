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
mod tests {
    use actix_web::{App, body::to_bytes, http::StatusCode, test, web};
    use biblizap_rs::Article;

    use super::{FormatQuery, ResponseFormat, serialized_response};

    fn sample_articles() -> Vec<Article> {
        vec![Article {
            first_author: Some("Ada Lovelace".to_string()),
            year_published: Some(1843),
            journal: Some("Scientific Memoirs".to_string()),
            title: Some("Notes on the Analytical Engine".to_string()),
            summary: None,
            doi: Some("10.1234/notes".to_string()),
            pmid: None,
            citations: Some(42),
            score: Some(99),
        }]
    }

    #[actix_web::test]
    async fn format_query_defaults_to_postcard_and_accepts_json_override() {
        async fn echo_format(
            query: web::Query<FormatQuery>,
        ) -> Result<actix_web::HttpResponse, crate::error::SerializationError> {
            serialized_response(&sample_articles(), query.format)
        }

        let app = test::init_service(App::new().route("/api", web::get().to(echo_format))).await;

        let default_resp =
            test::call_service(&app, test::TestRequest::get().uri("/api").to_request()).await;
        assert_eq!(default_resp.status(), StatusCode::OK);
        assert_eq!(
            default_resp.headers().get("content-type").unwrap(),
            "application/octet-stream"
        );
        let bytes = to_bytes(default_resp.into_body()).await.unwrap();
        let decoded: Vec<Article> = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, sample_articles());

        let json_resp = test::call_service(
            &app,
            test::TestRequest::get()
                .uri("/api?format=json")
                .to_request(),
        )
        .await;
        assert_eq!(json_resp.status(), StatusCode::OK);
        assert_eq!(
            json_resp.headers().get("content-type").unwrap(),
            "application/json"
        );
        let json_bytes = to_bytes(json_resp.into_body()).await.unwrap();
        let json_decoded: Vec<Article> = serde_json::from_slice(&json_bytes).unwrap();
        assert_eq!(json_decoded, sample_articles());

        let postcard_resp = test::call_service(
            &app,
            test::TestRequest::get()
                .uri("/api?format=postcard")
                .to_request(),
        )
        .await;
        assert_eq!(postcard_resp.status(), StatusCode::OK);
        assert_eq!(
            postcard_resp.headers().get("content-type").unwrap(),
            "application/octet-stream"
        );

        let invalid_resp = test::call_service(
            &app,
            test::TestRequest::get().uri("/api?format=xml").to_request(),
        )
        .await;
        assert_eq!(invalid_resp.status(), StatusCode::BAD_REQUEST);
        assert_eq!(ResponseFormat::default(), ResponseFormat::Postcard);
    }
}
