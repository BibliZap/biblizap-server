use std::time::Duration;

use actix_web::{HttpResponse, Responder, web};
use serde::Serialize;

use crate::AppConfig;

const HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

/// Report whether the application and its database are available.
pub async fn health(config: web::Data<AppConfig>) -> impl Responder {
    match tokio::time::timeout(HEALTH_CHECK_TIMEOUT, config.database.ping()).await {
        Ok(Ok(())) => HttpResponse::Ok()
            .insert_header(("Cache-Control", "no-store"))
            .json(HealthResponse { status: "ok" }),
        Ok(Err(error)) => {
            tracing::warn!("Health check failed for database: {error}");
            HttpResponse::ServiceUnavailable()
                .insert_header(("Cache-Control", "no-store"))
                .json(HealthResponse {
                    status: "unavailable",
                })
        }
        Err(_) => {
            tracing::warn!(
                "Health check timed out after {} seconds",
                HEALTH_CHECK_TIMEOUT.as_secs()
            );
            HttpResponse::ServiceUnavailable()
                .insert_header(("Cache-Control", "no-store"))
                .json(HealthResponse {
                    status: "unavailable",
                })
        }
    }
}
