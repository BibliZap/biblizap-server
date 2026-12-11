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
        text_error_response(self.status_code(), "Internal server error")
    }
}

/// Builds a `text/plain; charset=utf-8` error response with the given status and body.
pub fn text_error_response(status: StatusCode, message: impl Into<String>) -> HttpResponse {
    HttpResponse::build(status)
        .content_type("text/plain; charset=utf-8")
        .body(message.into())
}

/// Client-safe projection of [`biblizap_rs::Error`] stripping internal upstream/SQL details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BiblizapApiError {
    #[error("All provided IDs are invalid")]
    NoValidIds,
    #[error("Invalid identifier")]
    InvalidIdentifier,
    #[error("No articles found for the given query, please check if your input IDs exist")]
    NoArticlesFound,
    #[error("Upstream service unavailable")]
    UpstreamUnavailable,
    #[error("Internal server error")]
    InternalError,
}

impl From<&biblizap_rs::Error> for BiblizapApiError {
    fn from(error: &biblizap_rs::Error) -> Self {
        match error {
            biblizap_rs::Error::LensError(lens_err) => match lens_err {
                LensError::NoValidIdsInInputList => Self::NoValidIds,
                LensError::LensIDError(_) => Self::InvalidIdentifier,
                LensError::NoArticlesFound => Self::NoArticlesFound,
                LensError::Request(_)
                | LensError::LensApi(_)
                | LensError::SerdeJson(_)
                | LensError::RateLimitExtraction(_) => Self::UpstreamUnavailable,
                LensError::SqlxError(_) | LensError::SystemTimeError(_) => Self::InternalError,
            },
        }
    }
}

impl ResponseError for BiblizapApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::NoValidIds | Self::InvalidIdentifier => StatusCode::BAD_REQUEST,
            Self::NoArticlesFound => StatusCode::NOT_FOUND,
            Self::UpstreamUnavailable => StatusCode::BAD_GATEWAY,
            Self::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        text_error_response(self.status_code(), self.to_string())
    }
}

#[cfg(test)]
mod tests {
    use actix_web::{ResponseError, body::to_bytes, http::StatusCode};
    use biblizap_rs::lens::{
        error::{LensApiErrorInfo, LensError},
        lensid::LensIdError,
    };

    use super::{BiblizapApiError, SerializationError};

    #[actix_web::test]
    async fn serialization_error_hides_internal_details() {
        let ser_err = SerializationError("secret buffer detail".to_string());
        assert_eq!(ser_err.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            to_bytes(ser_err.error_response().into_body())
                .await
                .unwrap(),
            "Internal server error"
        );
        assert!(ser_err.to_string().contains("secret buffer detail"));
    }

    #[actix_web::test]
    async fn biblizap_api_error_strips_internal_details() {
        let missing = biblizap_rs::Error::from(LensError::NoArticlesFound);
        let missing_api = BiblizapApiError::from(&missing);
        assert_eq!(missing_api, BiblizapApiError::NoArticlesFound);
        assert_eq!(missing_api.status_code(), StatusCode::NOT_FOUND);
        assert_eq!(
            to_bytes(missing_api.error_response().into_body())
                .await
                .unwrap(),
            missing.to_string()
        );

        let lens_api = biblizap_rs::Error::from(LensError::LensApi(LensApiErrorInfo {
            status_code: 401,
            message: "secret key mismatch".to_string(),
        }));
        let projected = BiblizapApiError::from(&lens_api);
        assert_eq!(projected, BiblizapApiError::UpstreamUnavailable);
        assert_eq!(projected.status_code(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            to_bytes(projected.error_response().into_body())
                .await
                .unwrap(),
            "Upstream service unavailable"
        );
        assert!(lens_api.to_string().contains("401"));

        let lens_id =
            biblizap_rs::Error::from(LensError::LensIDError(LensIdError::Not19Characters));
        let projected_id = BiblizapApiError::from(&lens_id);
        assert_eq!(projected_id, BiblizapApiError::InvalidIdentifier);
        assert_eq!(projected_id.status_code(), StatusCode::BAD_REQUEST);
        assert_eq!(
            to_bytes(projected_id.error_response().into_body())
                .await
                .unwrap(),
            "Invalid identifier"
        );

        let sql_err = biblizap_rs::Error::from(LensError::SqlxError(sqlx::Error::RowNotFound));
        let projected_sql = BiblizapApiError::from(&sql_err);
        assert_eq!(projected_sql, BiblizapApiError::InternalError);
        assert_eq!(
            projected_sql.status_code(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            to_bytes(projected_sql.error_response().into_body())
                .await
                .unwrap(),
            "Internal server error"
        );
    }
}
