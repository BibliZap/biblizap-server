use actix_web::{
    HttpMessage as _,
    body::MessageBody,
    dev::{ServiceRequest, ServiceResponse},
    http::{Method, StatusCode},
    middleware::Next,
    web,
};
use serde_json::Value;

use crate::{AppConfig, common::epoch_ms, db::Database, geoip::CountryCode};

/// Request inputs stashed on [`actix_web::HttpRequest::extensions`] by handlers so
/// boundary error tracking can attach them to `bbz_events` on failure.
pub struct RequestInputs(pub Value);

async fn pg_insert_search_success(
    pool: &sqlx::PgPool,
    request_started_ms: i64,
    request_completed_ms: i64,
    metadata: Value,
    country_code: Option<CountryCode>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
            INSERT INTO bbz_events (
                event_type,
                endpoint,
                request_started_ms,
                request_completed_ms,
                metadata,
                country_code
            )
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        "search_success",
        "/api",
        request_started_ms,
        request_completed_ms,
        metadata,
        country_code as _
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn sqlite_insert_event(
    pool: &sqlx::SqlitePool,
    event_type: &str,
    endpoint: &str,
    request_started_ms: i64,
    request_completed_ms: i64,
    metadata: Value,
    country_code: Option<CountryCode>,
) -> Result<(), sqlx::Error> {
    let metadata_json = metadata.to_string();
    sqlx::query(
        r#"
        INSERT INTO bbz_events (
            event_type,
            endpoint,
            request_started_ms,
            request_completed_ms,
            metadata,
            country_code
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        "#,
    )
    .bind(event_type)
    .bind(endpoint)
    .bind(request_started_ms)
    .bind(request_completed_ms)
    .bind(metadata_json)
    .bind(country_code)
    .execute(pool)
    .await?;
    Ok(())
}

async fn insert_search_success(
    article_count: usize,
    request_started_ms: i64,
    request_completed_ms: i64,
    request_inputs: Option<Value>,
    country_code: Option<CountryCode>,
    db: &Database,
) {
    let metadata = serde_json::json!({
        "request": request_inputs,
        "result_count": article_count,
    });

    let result = match db {
        Database::Postgres(pool) => {
            pg_insert_search_success(
                pool,
                request_started_ms,
                request_completed_ms,
                metadata,
                country_code,
            )
            .await
        }
        Database::Sqlite(pool) => {
            sqlite_insert_event(
                pool,
                "search_success",
                "/api",
                request_started_ms,
                request_completed_ms,
                metadata,
                country_code,
            )
            .await
        }
    };

    if let Err(e) = result {
        tracing::warn!("Failed to log event: {e}");
    }
}

/// Logs a successful search event asynchronously.
pub fn log_search_success(
    article_count: usize,
    request_started_ms: i64,
    request_completed_ms: i64,
    request_inputs: Option<Value>,
    country_code: Option<CountryCode>,
    db: Database,
) {
    tokio::spawn(async move {
        insert_search_success(
            article_count,
            request_started_ms,
            request_completed_ms,
            request_inputs,
            country_code,
            &db,
        )
        .await;
    });
}

#[derive(Clone, Copy)]
struct RequestTiming {
    started_ms: i64,
    completed_ms: i64,
}

impl RequestTiming {
    fn start() -> Self {
        let now = epoch_ms();
        Self {
            started_ms: now,
            completed_ms: now,
        }
    }

    fn finish(mut self) -> Self {
        self.completed_ms = epoch_ms();
        self
    }

    fn duration_ms(self) -> i64 {
        self.completed_ms.saturating_sub(self.started_ms)
    }
}

async fn pg_insert_api_error(
    endpoint: &str,
    timing: RequestTiming,
    metadata: Value,
    pool: &sqlx::PgPool,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
            INSERT INTO bbz_events (
                event_type,
                endpoint,
                request_started_ms,
                request_completed_ms,
                metadata
            )
            VALUES ($1, $2, $3, $4, $5)
            "#,
        "api_error",
        endpoint,
        timing.started_ms,
        timing.completed_ms,
        metadata
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn insert_api_error(
    endpoint: &str,
    status_code: u16,
    error_msg: &str,
    timing: RequestTiming,
    request_inputs: Option<Value>,
    db: &Database,
) {
    let metadata = serde_json::json!({
        "status": status_code,
        "request": request_inputs,
        "error": error_msg,
    });

    let result = match db {
        Database::Postgres(pool) => pg_insert_api_error(endpoint, timing, metadata, pool).await,
        Database::Sqlite(pool) => {
            sqlite_insert_event(
                pool,
                "api_error",
                endpoint,
                timing.started_ms,
                timing.completed_ms,
                metadata,
                None,
            )
            .await
        }
    };

    if let Err(e) = result {
        tracing::warn!("Failed to log error event: {e}");
    }
}

fn record_api_error(
    method: &Method,
    endpoint: &str,
    status: StatusCode,
    error: &actix_web::Error,
    timing: RequestTiming,
    request_inputs: Option<Value>,
    db: Option<Database>,
) {
    let duration_ms = timing.duration_ms();
    let status_code = status.as_u16();
    if status.is_server_error() {
        tracing::error!(
            method = %method,
            endpoint,
            status = status_code,
            duration_ms,
            error = ?error,
            "API request failed with server error"
        );
    } else {
        tracing::warn!(
            method = %method,
            endpoint,
            status = status_code,
            duration_ms,
            error = %error,
            "API request failed with client error"
        );
    }

    if let Some(db) = db {
        let endpoint = endpoint.to_owned();
        let error_msg = error.to_string();
        tokio::spawn(async move {
            insert_api_error(
                &endpoint,
                status_code,
                &error_msg,
                timing,
                request_inputs,
                &db,
            )
            .await;
        });
    }
}

/// Extracts `(status, error, request_inputs)` from an Actix service result.
///
/// Handlers and extractors attach errors via `HttpResponse::from_error`, arriving as `Ok(res)`
/// with `res.response().error()` set; inner middlewares can also return `Err(err)` directly.
fn extract_error_info<B>(
    result: &Result<ServiceResponse<B>, actix_web::Error>,
) -> Option<(StatusCode, &actix_web::Error, Option<Value>)> {
    match result {
        Ok(res) => res.response().error().map(|error| {
            let request_inputs = res
                .request()
                .extensions_mut()
                .remove::<RequestInputs>()
                .map(|inputs| inputs.0);
            (res.status(), error, request_inputs)
        }),
        Err(err) => Some((err.as_response_error().status_code(), err, None)),
    }
}

/// Actix-web boundary middleware for `/api*` routes.
///
/// Measures request duration, emits structured `tracing` events (`warn` on `4xx`, `error` on
/// `5xx`) using the rich internal error attached by Actix, and records API failures in
/// `bbz_events` without logging client IP addresses or leaking internal details to clients.
pub async fn api_boundary(
    req: ServiceRequest,
    next: Next<impl MessageBody>,
) -> Result<ServiceResponse<impl MessageBody>, actix_web::Error> {
    let Some(endpoint) = req.match_pattern() else {
        return next.call(req).await;
    };

    let timing = RequestTiming::start();
    let method = req.method().clone();
    let db = req
        .app_data::<web::Data<AppConfig>>()
        .map(|cfg| cfg.database.clone());

    let result = next.call(req).await;

    if let Some((status, error, request_inputs)) = extract_error_info(&result) {
        record_api_error(
            &method,
            &endpoint,
            status,
            error,
            timing.finish(),
            request_inputs,
            db,
        );
    }

    result
}

#[cfg(test)]
mod test;
