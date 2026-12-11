use std::fmt;

use actix_web::{HttpResponse, ResponseError, http::StatusCode};
use biblizap_rs::lens::error::LensError;
use thiserror::Error;

/// Error returned when encoding an API response body (`postcard` or JSON) fails.
#[derive(Debug, Error)]
#[error("Response serialization failed: {0}")]
pub struct SerializationError(pub String);

impl From<postcard::Error> for SerializationError {
    fn from(error: postcard::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<serde_json::Error> for SerializationError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

impl ResponseError for SerializationError {
    fn status_code(&self) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
    }

    fn error_response(&self) -> HttpResponse {
        sanitized_error_response(self.status_code(), self)
    }
}

/// Builds a `text/plain; charset=utf-8` error response with the given status and body.
pub fn text_error_response(status: StatusCode, message: impl Into<String>) -> HttpResponse {
    HttpResponse::build(status)
        .content_type("text/plain; charset=utf-8")
        .body(message.into())
}

/// Builds a client-safe plain-text HTTP error response from a full internal `Display` error.
pub fn sanitized_error_response(status: StatusCode, display: &dyn fmt::Display) -> HttpResponse {
    let message = match status {
        s if s.is_client_error() => display.to_string(),
        StatusCode::BAD_GATEWAY => "Upstream service unavailable".to_string(),
        _ => "Internal server error".to_string(),
    };
    text_error_response(status, message)
}

pub fn biblizap_status(error: &biblizap_rs::Error) -> StatusCode {
    match error {
        biblizap_rs::Error::LensError(lens_err) => match lens_err {
            LensError::NoValidIdsInInputList | LensError::LensIDError(_) => StatusCode::BAD_REQUEST,
            LensError::NoArticlesFound => StatusCode::NOT_FOUND,
            LensError::Request(_)
            | LensError::LensApi(_)
            | LensError::SerdeJson(_)
            | LensError::RateLimitExtraction(_) => StatusCode::BAD_GATEWAY,
            LensError::SqlxError(_) | LensError::SystemTimeError(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        },
    }
}

pub fn biblizap_error_response(error: &biblizap_rs::Error) -> HttpResponse {
    let status = biblizap_status(error);
    match error {
        biblizap_rs::Error::LensError(
            LensError::NoValidIdsInInputList | LensError::NoArticlesFound,
        ) => text_error_response(status, error.to_string()),
        biblizap_rs::Error::LensError(LensError::LensIDError(_)) => {
            text_error_response(status, "Invalid identifier")
        }
        _ => sanitized_error_response(status, error),
    }
}

#[cfg(test)]
mod tests {
    use actix_web::{ResponseError, body::to_bytes, http::StatusCode};
    use biblizap_rs::lens::error::{LensApiErrorInfo, LensError};

    use super::{
        SerializationError, biblizap_error_response, biblizap_status, sanitized_error_response,
    };

    #[actix_web::test]
    async fn serialization_and_sanitized_responses_hide_5xx_details() {
        let ser_err = SerializationError("secret buffer detail".to_string());
        assert_eq!(ser_err.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            to_bytes(ser_err.error_response().into_body())
                .await
                .unwrap(),
            "Internal server error"
        );
        assert!(ser_err.to_string().contains("secret buffer detail"));

        let bad_req = sanitized_error_response(StatusCode::BAD_REQUEST, &"Invalid hash format");
        assert_eq!(bad_req.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            to_bytes(bad_req.into_body()).await.unwrap(),
            "Invalid hash format"
        );

        let gateway =
            sanitized_error_response(StatusCode::BAD_GATEWAY, &"api_key=secret timed out");
        assert_eq!(gateway.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            to_bytes(gateway.into_body()).await.unwrap(),
            "Upstream service unavailable"
        );
    }

    #[actix_web::test]
    async fn biblizap_mapping_sanitizes_internal_errors_and_preserves_user_messages() {
        let missing = biblizap_rs::Error::from(LensError::NoArticlesFound);
        assert_eq!(biblizap_status(&missing), StatusCode::NOT_FOUND);
        assert_eq!(
            to_bytes(biblizap_error_response(&missing).into_body())
                .await
                .unwrap(),
            missing.to_string()
        );

        let lens_api = biblizap_rs::Error::from(LensError::LensApi(LensApiErrorInfo {
            status_code: 401,
            message: "secret key mismatch".to_string(),
        }));
        assert_eq!(biblizap_status(&lens_api), StatusCode::BAD_GATEWAY);
        assert_eq!(
            to_bytes(biblizap_error_response(&lens_api).into_body())
                .await
                .unwrap(),
            "Upstream service unavailable"
        );
        assert!(lens_api.to_string().contains("401"));

        let lens_id = biblizap_rs::Error::from(LensError::LensIDError(
            biblizap_rs::lens::lensid::LensIdError::Not19Characters,
        ));
        assert_eq!(biblizap_status(&lens_id), StatusCode::BAD_REQUEST);
        assert_eq!(
            to_bytes(biblizap_error_response(&lens_id).into_body())
                .await
                .unwrap(),
            "Invalid identifier"
        );

        let sql_err = biblizap_rs::Error::from(LensError::SqlxError(sqlx::Error::RowNotFound));
        assert_eq!(biblizap_status(&sql_err), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            to_bytes(biblizap_error_response(&sql_err).into_body())
                .await
                .unwrap(),
            "Internal server error"
        );
    }
}
