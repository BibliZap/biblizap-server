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
mod tests {
    use std::collections::BTreeMap;

    use super::{UsageByDay, db_get_daily_usage};
    use crate::geoip::CountryCode;

    #[test]
    fn postcard_roundtrip_preserves_country_and_none_keys() {
        let fr = CountryCode::parse("FR").unwrap();
        let us = CountryCode::parse("US").unwrap();
        let original: UsageByDay = BTreeMap::from([
            (2461007, BTreeMap::from([(None, 5), (Some(fr), 12)])),
            (2461008, BTreeMap::from([(Some(us), 3)])),
        ]);

        let bytes = postcard::to_stdvec(&original).unwrap();
        let decoded: UsageByDay = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, original);
    }

    #[sqlx::test]
    async fn db_get_daily_usage_groups_by_day_and_country(
        pool: sqlx::PgPool,
    ) -> Result<(), sqlx::Error> {
        let fr = CountryCode::parse("FR").unwrap();
        let us = CountryCode::parse("US").unwrap();

        let day1 = time::Date::from_calendar_date(2026, time::Month::November, 28).unwrap();
        let day2 = time::Date::from_calendar_date(2026, time::Month::November, 29).unwrap();
        let ts_day1_ms = day1
            .with_hms(12, 0, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
            * 1000;
        let ts_day2_ms = day2
            .with_hms(12, 0, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
            * 1000;

        sqlx::query(
            r#"
            INSERT INTO bbz_events (
                event_type,
                endpoint,
                request_started_ms,
                request_completed_ms,
                country_code
            )
            VALUES
                ('search_success', '/api', $1, $1 + 100, $2),
                ('search_success', '/api', $1 + 500, $1 + 600, $2),
                ('search_success', '/api', $1 + 1000, $1 + 1100, NULL),
                ('search_success', '/api', $3, $3 + 100, $4),
                ('search_error', '/api', $1 + 2000, $1 + 2100, $4)
            "#,
        )
        .bind(ts_day1_ms)
        .bind(Some(fr))
        .bind(ts_day2_ms)
        .bind(Some(us))
        .execute(&pool)
        .await?;

        let usage = db_get_daily_usage(&pool).await?;
        assert_eq!(usage.len(), 2);
        assert_eq!(
            usage.get(&day1.to_julian_day()),
            Some(&BTreeMap::from([(None, 1), (Some(fr), 2)]))
        );
        assert_eq!(
            usage.get(&day2.to_julian_day()),
            Some(&BTreeMap::from([(Some(us), 1)]))
        );

        Ok(())
    }

    #[actix_web::test]
    async fn usage_error_sanitizes_internal_details() {
        use actix_web::{ResponseError, body::to_bytes, http::StatusCode};

        use super::{UsageApiError, UsageError};
        use crate::error::SerializationError;

        let db_err = UsageError::from(sqlx::Error::RowNotFound);
        assert_eq!(UsageApiError::from(&db_err), UsageApiError::InternalError);
        assert_eq!(db_err.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            to_bytes(db_err.error_response().into_body()).await.unwrap(),
            "Internal server error"
        );

        let ser_err = UsageError::from(SerializationError("secret".to_string()));
        assert_eq!(UsageApiError::from(&ser_err), UsageApiError::InternalError);
        assert_eq!(ser_err.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            to_bytes(ser_err.error_response().into_body())
                .await
                .unwrap(),
            "Internal server error"
        );
    }
}
