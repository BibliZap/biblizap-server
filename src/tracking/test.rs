use std::io;
use std::sync::{Arc, Mutex};

use actix_web::{
    App, HttpMessage as _, HttpRequest, HttpResponse, body::to_bytes, http::StatusCode, middleware,
    test, web,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row as _;
use tracing_subscriber::fmt::MakeWriter;

use super::{RequestInputs, RequestTiming, api_boundary, insert_api_error, insert_search_success};
use crate::common::FormatQuery;
use crate::corpus::CorpusError;
use crate::geoip::CountryCode;
use crate::snowball::SnowballError;
use crate::usage::UsageError;

#[derive(Clone, Default)]
struct SharedLogBuffer(Arc<Mutex<Vec<u8>>>);

struct BufferWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedLogBuffer {
    type Writer = BufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        BufferWriter(Arc::clone(&self.0))
    }
}

impl SharedLogBuffer {
    fn contents(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

#[sqlx::test]
async fn insert_api_error_records_endpoint_status_and_metadata(
    pool: sqlx::PgPool,
) -> Result<(), sqlx::Error> {
    let db = crate::db::Database::Postgres(pool.clone());

    insert_api_error(
        "/api",
        400,
        "Invalid request: missing field `depth`",
        RequestTiming {
            started_ms: 1_000,
            completed_ms: 1_050,
        },
        Some(json!({"input_id_list": ["10.1234/abc"]})),
        &db,
    )
    .await;

    insert_api_error(
        "/api/corpus/download/{hash_hex}",
        500,
        "Database error: connection closed",
        RequestTiming {
            started_ms: 2_000,
            completed_ms: 2_075,
        },
        None,
        &db,
    )
    .await;

    let rows = sqlx::query(
        r#"
        SELECT event_type, endpoint, request_started_ms, request_completed_ms, metadata, country_code
        FROM bbz_events
        ORDER BY request_started_ms ASC
        "#,
    )
    .fetch_all(&pool)
    .await?;

    assert_eq!(rows.len(), 2);

    assert_eq!(rows[0].get::<String, _>("event_type"), "api_error");
    assert_eq!(rows[0].get::<String, _>("endpoint"), "/api");
    assert_eq!(rows[0].get::<i64, _>("request_started_ms"), 1_000);
    assert_eq!(rows[0].get::<i64, _>("request_completed_ms"), 1_050);
    assert_eq!(rows[0].get::<Option<String>, _>("country_code"), None);
    let meta0: Value = rows[0].get("metadata");
    assert_eq!(meta0["status"], 400);
    assert_eq!(meta0["error"], "Invalid request: missing field `depth`");
    assert_eq!(meta0["request"]["input_id_list"][0], "10.1234/abc");

    assert_eq!(rows[1].get::<String, _>("event_type"), "api_error");
    assert_eq!(
        rows[1].get::<String, _>("endpoint"),
        "/api/corpus/download/{hash_hex}"
    );
    assert_eq!(rows[1].get::<i64, _>("request_started_ms"), 2_000);
    assert_eq!(rows[1].get::<i64, _>("request_completed_ms"), 2_075);
    assert_eq!(rows[1].get::<Option<String>, _>("country_code"), None);
    let meta1: Value = rows[1].get("metadata");
    assert_eq!(meta1["status"], 500);
    assert_eq!(meta1["error"], "Database error: connection closed");
    assert!(meta1["request"].is_null());

    Ok(())
}

#[tokio::test]
async fn sqlite_insert_api_error_records_endpoint_status_and_metadata() {
    let db = crate::db::Database::connect("sqlite::memory:", None)
        .await
        .unwrap();
    db.run_migrations().await.unwrap();

    insert_api_error(
        "/api",
        400,
        "Invalid request: missing field `depth`",
        RequestTiming {
            started_ms: 1_000,
            completed_ms: 1_050,
        },
        Some(json!({"input_id_list": ["10.1234/abc"]})),
        &db,
    )
    .await;

    let crate::db::Database::Sqlite(pool) = &db else {
        panic!("expected SQLite database");
    };
    let row = sqlx::query(
        "SELECT event_type, endpoint, request_started_ms, request_completed_ms, metadata FROM bbz_events",
    )
    .fetch_one(pool)
    .await
    .unwrap();

    assert_eq!(row.get::<String, _>("event_type"), "api_error");
    assert_eq!(row.get::<String, _>("endpoint"), "/api");
    assert_eq!(row.get::<i64, _>("request_started_ms"), 1_000);
    assert_eq!(row.get::<i64, _>("request_completed_ms"), 1_050);
    let meta: Value = serde_json::from_str(&row.get::<String, _>("metadata")).unwrap();
    assert_eq!(meta["status"], 400);
    assert_eq!(meta["error"], "Invalid request: missing field `depth`");
    assert_eq!(meta["request"]["input_id_list"][0], "10.1234/abc");
}

#[tokio::test]
async fn sqlite_insert_search_success_records_metadata_and_country() {
    let db = crate::db::Database::connect("sqlite::memory:", None)
        .await
        .unwrap();
    db.run_migrations().await.unwrap();

    insert_search_success(
        12,
        RequestTiming {
            started_ms: 1_000,
            completed_ms: 1_250,
        },
        Some(json!({"depth": 1})),
        Some(CountryCode::parse("FR").unwrap()),
        &db,
    )
    .await;

    insert_search_success(
        3,
        RequestTiming {
            started_ms: 2_000,
            completed_ms: 2_100,
        },
        None,
        None,
        &db,
    )
    .await;

    let crate::db::Database::Sqlite(pool) = &db else {
        panic!("expected SQLite database");
    };
    let rows = sqlx::query(
        r#"
        SELECT event_type, endpoint, request_started_ms, request_completed_ms, metadata, country_code
        FROM bbz_events
        ORDER BY request_started_ms ASC
        "#,
    )
    .fetch_all(pool)
    .await
    .unwrap();

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get::<String, _>("event_type"), "search_success");
    assert_eq!(rows[0].get::<String, _>("endpoint"), "/api");
    assert_eq!(
        rows[0].get::<Option<String>, _>("country_code").as_deref(),
        Some("FR")
    );
    let meta0: Value = serde_json::from_str(&rows[0].get::<String, _>("metadata")).unwrap();
    assert_eq!(meta0["result_count"], 12);
    assert_eq!(meta0["request"]["depth"], 1);

    assert_eq!(rows[1].get::<Option<String>, _>("country_code"), None);
    let meta1: Value = serde_json::from_str(&rows[1].get::<String, _>("metadata")).unwrap();
    assert_eq!(meta1["result_count"], 3);
    assert!(meta1["request"].is_null());
}

#[actix_web::test]
async fn api_boundary_logs_rich_errors_without_client_leak_or_ip_addresses() {
    let log_buffer = SharedLogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log_buffer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    #[derive(Deserialize)]
    struct RequiredDepth {
        #[allow(dead_code)]
        depth: u8,
    }

    async fn bad_snowball(
        req: HttpRequest,
        _query: web::Query<FormatQuery>,
        body: String,
    ) -> Result<HttpResponse, SnowballError> {
        if let Ok(val) = serde_json::from_str::<Value>(&body) {
            req.extensions_mut().insert(RequestInputs(val));
        }
        let _parsed: RequiredDepth = serde_json::from_str(&body)?;
        Ok(HttpResponse::Ok().finish())
    }

    async fn failing_corpus(_path: web::Path<String>) -> Result<HttpResponse, CorpusError> {
        Err(CorpusError::CompressionError(io::Error::other(
            "internal zlib failure",
        )))
    }

    async fn failing_usage() -> Result<HttpResponse, UsageError> {
        Err(UsageError::Database(sqlx::Error::RowNotFound))
    }

    let app = test::init_service(
        App::new()
            .service(
                web::scope("/api")
                    .wrap(middleware::from_fn(api_boundary))
                    .service(web::resource("").route(web::post().to(bad_snowball)))
                    .service(
                        web::resource("/corpus/download/{hash_hex}")
                            .route(web::get().to(failing_corpus)),
                    )
                    .service(web::resource("/usage_info/").route(web::post().to(failing_usage))),
            )
            .default_service(web::to(|| async { HttpResponse::NotFound().finish() })),
    )
    .await;

    // 1. Snowball handler validation error (400 WARN)
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api")
            .peer_addr("198.51.100.42:54321".parse().unwrap())
            .insert_header(("X-Real-IP", "203.0.113.99"))
            .set_payload("{}")
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        to_bytes(resp.into_body()).await.unwrap(),
        "Invalid search parameters"
    );

    // 2. Actix query extractor error (400 WARN)
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api?format=xml")
            .set_payload("{}")
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 3. Corpus 500 error (500 ERROR, sanitized body, pattern endpoint)
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/corpus/download/deadbeef")
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        to_bytes(resp.into_body()).await.unwrap(),
        "Internal server error"
    );

    // 4. Usage 500 error (500 ERROR, sanitized body)
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/usage_info/")
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        to_bytes(resp.into_body()).await.unwrap(),
        "Internal server error"
    );

    // 5. Wrong method (405) & unrouted path (404) should not trigger API error logs
    let before_unmatched = log_buffer.contents();
    let method_not_allowed =
        test::call_service(&app, test::TestRequest::get().uri("/api").to_request()).await;
    assert_eq!(method_not_allowed.status(), StatusCode::METHOD_NOT_ALLOWED);

    let not_found = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/wp-login.php")
            .to_request(),
    )
    .await;
    assert_eq!(not_found.status(), StatusCode::NOT_FOUND);
    assert_eq!(log_buffer.contents(), before_unmatched);

    let logs = log_buffer.contents();
    assert!(logs.contains("WARN"));
    assert!(logs.contains("ERROR"));
    assert!(logs.contains("endpoint=\"/api\""));
    assert!(logs.contains("missing field `depth`"));
    assert!(logs.contains("unknown variant `xml`"));
    assert!(logs.contains("endpoint=\"/api/corpus/download/{hash_hex}\""));
    assert!(logs.contains("internal zlib failure"));
    assert!(logs.contains("endpoint=\"/api/usage_info/\""));
    assert!(!logs.contains("198.51.100.42"));
    assert!(!logs.contains("203.0.113.99"));
}
