use super::CountryCode;

#[sqlx::test]
async fn postgres_encode_decode_roundtrip(pool: sqlx::PgPool) -> Result<(), sqlx::Error> {
    let fr = CountryCode::parse("fr").unwrap();
    let none_code: Option<CountryCode> = None;

    sqlx::query(
        r#"
        INSERT INTO bbz_events (
            event_type,
            endpoint,
            request_started_ms,
            request_completed_ms,
            country_code
        )
        VALUES ('search_success', '/api', 1000, 1100, $1),
               ('search_success', '/api', 2000, 2100, $2)
        "#,
    )
    .bind(Some(fr))
    .bind(none_code)
    .execute(&pool)
    .await?;

    let rows: Vec<Option<CountryCode>> = sqlx::query_scalar(
        r#"
        SELECT country_code
        FROM bbz_events
        ORDER BY request_started_ms ASC
        "#,
    )
    .fetch_all(&pool)
    .await?;

    assert_eq!(rows, vec![Some(fr), None]);

    Ok(())
}
