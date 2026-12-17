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
mod test;
