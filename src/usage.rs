use std::collections::BTreeMap;

use crate::AppConfig;
use crate::geoip::CountryCode;
use actix_web::{HttpResponse, Responder, web};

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

pub async fn usage_info_request(config: web::Data<AppConfig>) -> impl Responder {
    let usage_info = match db_get_daily_usage(&config.database_pool).await {
        Ok(usage_info) => usage_info,
        Err(error) => {
            log::error!("Usage info request failed: {error:?}");
            return HttpResponse::InternalServerError().body(format!("Error: {error}"));
        }
    };

    match postcard::to_stdvec(&usage_info) {
        Ok(payload) => {
            log::info!("Usage info request completed successfully");
            HttpResponse::Ok()
                .content_type("application/octet-stream")
                .body(payload)
        }
        Err(error) => {
            log::error!("Usage info serialization failed: {error:?}");
            HttpResponse::InternalServerError().body(format!("Error: {error}"))
        }
    }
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
}
