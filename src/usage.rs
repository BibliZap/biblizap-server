use std::collections::BTreeMap;

use crate::AppConfig;
use crate::common::{ResponseFormat, serialized_response};
use crate::error::{SerializationError, text_error_response};
use crate::geoip::CountryCode;
use actix_web::{HttpResponse, ResponseError, http::StatusCode, web};

/// Rich internal error type for `POST /api/usage_info/`.
#[derive(Debug, thiserror::Error)]
pub enum UsageError {
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Serialization(#[from] SerializationError),
}

/// Client-safe projection of [`UsageError`] returned over HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UsageApiError {
    #[error("Internal server error")]
    InternalError,
}

impl From<&UsageError> for UsageApiError {
    fn from(_: &UsageError) -> Self {
        Self::InternalError
    }
}

impl ResponseError for UsageApiError {
    fn status_code(&self) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
    }

    fn error_response(&self) -> HttpResponse {
        text_error_response(self.status_code(), self.to_string())
    }
}

impl ResponseError for UsageError {
    fn status_code(&self) -> StatusCode {
        UsageApiError::from(self).status_code()
    }

    fn error_response(&self) -> HttpResponse {
        UsageApiError::from(self).error_response()
    }
}

pub type DailyCountryCounts = BTreeMap<Option<CountryCode>, i64>;
pub type UsageByDay = BTreeMap<i32, DailyCountryCounts>;

/// Queries successful searches grouped by UTC Julian day and country provenance (`None` for unknown).
pub async fn db_get_daily_usage(pool: &sqlx::PgPool) -> Result<UsageByDay, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            to_timestamp(request_started_ms / 1000)::date AS "date_bucket!",
            country_code AS "country_code: CountryCode",
            COUNT(*) AS "total_requests!"
        FROM bbz_events
        WHERE event_type = 'search_success'
        GROUP BY 1, 2
        ORDER BY 1 DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut usage_map: UsageByDay = BTreeMap::new();
    for row in rows {
        *usage_map
            .entry(row.date_bucket.to_julian_day())
            .or_default()
            .entry(row.country_code)
            .or_insert(0) += row.total_requests;
    }

    Ok(usage_map)
}

pub async fn usage_info_request(config: web::Data<AppConfig>) -> Result<HttpResponse, UsageError> {
    let usage_info = db_get_daily_usage(&config.database_pool).await?;
    let response = serialized_response(&usage_info, ResponseFormat::Postcard)?;
    tracing::info!("Usage info request completed successfully");
    Ok(response)
}

#[cfg(test)]
mod test;
