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
            ('api_error', '/api', $1 + 2000, $1 + 2100, $4)
        "#,
    )
    .bind(ts_day1_ms)
    .bind(Some(fr))
    .bind(ts_day2_ms)
    .bind(Some(us))
    .execute(&pool)
    .await?;

    let db = crate::db::Database::Postgres(pool.clone());
    let usage = db_get_daily_usage(&db).await?;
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

#[tokio::test]
async fn sqlite_db_get_daily_usage_groups_by_day_and_country() {
    let db = crate::db::Database::connect("sqlite::memory:", None)
        .await
        .unwrap();
    db.run_migrations().await.unwrap();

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

    let crate::db::Database::Sqlite(pool) = &db else {
        panic!("expected SQLite database");
    };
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
            ('search_success', '/api', ?1, ?1 + 100, ?2),
            ('search_success', '/api', ?1 + 500, ?1 + 600, ?2),
            ('search_success', '/api', ?1 + 1000, ?1 + 1100, NULL),
            ('search_success', '/api', ?3, ?3 + 100, ?4),
            ('api_error', '/api', ?1 + 2000, ?1 + 2100, ?4)
        "#,
    )
    .bind(ts_day1_ms)
    .bind(Some(fr))
    .bind(ts_day2_ms)
    .bind(Some(us))
    .execute(pool)
    .await
    .unwrap();

    let usage = db_get_daily_usage(&db).await.unwrap();
    assert_eq!(usage.len(), 2);
    assert_eq!(
        usage.get(&day1.to_julian_day()),
        Some(&BTreeMap::from([(None, 1), (Some(fr), 2)]))
    );
    assert_eq!(
        usage.get(&day2.to_julian_day()),
        Some(&BTreeMap::from([(Some(us), 1)]))
    );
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
