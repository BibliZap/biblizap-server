use std::collections::BTreeMap;

use crate::AppConfig;
use crate::common::{ResponseFormat, serialized_response};
use crate::db::Database;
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

fn aggregate_daily_usage(
    rows: impl IntoIterator<Item = (i32, Option<CountryCode>, i64)>,
) -> UsageByDay {
    let mut usage_map: UsageByDay = BTreeMap::new();
    for (julian_day, country_code, total_requests) in rows {
        *usage_map
            .entry(julian_day)
            .or_default()
            .entry(country_code)
            .or_insert(0) += total_requests;
    }
    usage_map
}

fn parse_sqlite_utc_date(date_str: &str) -> Result<time::Date, sqlx::Error> {
    let mut parts = date_str.split('-');
    let parsed = (|| -> Option<time::Date> {
        let year: i32 = parts.next()?.parse().ok()?;
        let month_num: u8 = parts.next()?.parse().ok()?;
        let day: u8 = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let month = time::Month::try_from(month_num).ok()?;
        time::Date::from_calendar_date(year, month, day).ok()
    })();

    parsed.ok_or_else(|| {
        sqlx::Error::Decode(format!("invalid SQLite UTC date bucket: '{date_str}'").into())
    })
}

async fn pg_daily_usage_buckets(
    pool: &sqlx::PgPool,
) -> Result<Vec<(i32, Option<CountryCode>, i64)>, sqlx::Error> {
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

    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.date_bucket.to_julian_day(),
                row.country_code,
                row.total_requests,
            )
        })
        .collect())
}

async fn sqlite_daily_usage_buckets(
    pool: &sqlx::SqlitePool,
) -> Result<Vec<(i32, Option<CountryCode>, i64)>, sqlx::Error> {
    let rows: Vec<(String, Option<CountryCode>, i64)> = sqlx::query_as(
        r#"
        SELECT
            date(request_started_ms / 1000, 'unixepoch') AS date_bucket,
            country_code,
            COUNT(*) AS total_requests
        FROM bbz_events
        WHERE event_type = 'search_success'
        GROUP BY 1, 2
        ORDER BY 1 DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(date_str, country_code, total_requests)| {
            let date = parse_sqlite_utc_date(&date_str)?;
            Ok((date.to_julian_day(), country_code, total_requests))
        })
        .collect()
}

/// Queries successful searches grouped by UTC Julian day and country provenance (`None` for unknown).
pub async fn db_get_daily_usage(db: &Database) -> Result<UsageByDay, sqlx::Error> {
    let buckets = match db {
        Database::Postgres(pool) => pg_daily_usage_buckets(pool).await?,
        Database::Sqlite(pool) => sqlite_daily_usage_buckets(pool).await?,
    };

    Ok(aggregate_daily_usage(buckets))
}

pub async fn usage_info_request(config: web::Data<AppConfig>) -> Result<HttpResponse, UsageError> {
    let usage_info = db_get_daily_usage(&config.database).await?;
    let response = serialized_response(&usage_info, ResponseFormat::Postcard)?;
    tracing::info!("Usage info request completed successfully");
    Ok(response)
}

#[cfg(test)]
mod test;
