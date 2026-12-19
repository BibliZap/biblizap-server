use std::sync::Arc;

#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use actix_web::{App, HttpServer, web};
use actix_web_static_files::ResourceFiles;
use biblizap_rs::lens::cache::CacheBackend;
use clap::Parser;

mod common;
mod config;
mod corpus;
mod db;
mod error;
mod geoip;
mod health;
mod snowball;
mod tracking;
#[path = "../shared/upload_limit.rs"]
mod upload_limit;
mod usage;

use db::Database;
use snowball::snowball_request;

// Includes the generated code for static files (frontend build).
include!(concat!(env!("OUT_DIR"), "/generated.rs"));

/// Application configuration holding necessary secrets/settings.
struct AppConfig {
    lens_api_key: String,
    cache_backend: Option<Arc<dyn CacheBackend>>,
    database: Database,
}

impl AppConfig {
    pub(crate) fn cache(&self) -> Option<&dyn CacheBackend> {
        self.cache_backend.as_deref()
    }
}

/// Main function to start the Actix-web server.
/// Parses command-line arguments for the API key and port,
/// loads the frontend static files, and serves the application.
#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let args = config::Args::parse();

    // Initialize logging: prefer RUST_LOG if set, otherwise fall back to the CLI log level.
    // `tracing-subscriber` bridges `log` records from dependencies via `tracing-log`.
    let env_filter = tracing_subscriber::EnvFilter::builder()
        .with_default_directive(args.log_level.into())
        .from_env_lossy();
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    let cfg = config::load(&args).unwrap_or_else(|e| {
        tracing::error!("{e}");
        std::process::exit(1);
    });
    cfg.log_startup_summary();

    // Single database shared between tracking/corpora and optional Lens cache.
    let database = Database::connect(&cfg.database_url)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("Unable to connect to database: {e}");
            std::process::exit(1);
        });

    tracing::info!(
        "Connected to {} database ({})",
        database.backend_name(),
        database.target_summary()
    );

    database.run_migrations().await.unwrap_or_else(|e| {
        tracing::error!("Unable to apply database migrations: {e}");
        std::process::exit(1);
    });
    tracing::info!("Applied {} database migrations", database.backend_name());

    let cache_backend = if cfg.use_cache {
        let backend = database.init_cache().await.unwrap_or_else(|e| {
            tracing::error!("Unable to initialize Lens cache backend: {e}");
            std::process::exit(1);
        });
        tracing::info!("Initialized {} Lens cache backend", database.backend_name());
        Some(backend)
    } else {
        tracing::info!("Lens cache disabled (--no-cache or use_cache = false)");
        None
    };

    geoip::init();
    tracing::info!("Initialized embedded GeoIP database");

    let app_config = web::Data::new(AppConfig {
        lens_api_key: cfg.lens_api_key,
        cache_backend,
        database,
    });

    // For heavy IO workload with 4 workers per CPU
    let worker_count = num_cpus::get() * 4 * 2;

    tracing::info!("Listening on http://{}:{}", cfg.bind_address, cfg.port);
    tracing::info!(
        "Running with {} workers (4x {} CPUs) for heavy IO workload",
        worker_count,
        num_cpus::get()
    );

    HttpServer::new(move || {
        let generated = generate();

        App::new()
            .app_data(app_config.clone())
            .service(web::resource("/health").route(web::get().to(health::health)))
            .service(
                web::scope("/api")
                    .wrap(actix_web::middleware::from_fn(tracking::api_boundary))
                    .service(web::resource("").route(web::post().to(snowball_request)))
                    .service(
                        web::resource("/corpus/download/{hash_hex}")
                            .route(web::get().to(corpus::download_corpus)),
                    )
                    .service(
                        web::resource("/corpus/upload")
                            // The client uploads extracted identifiers, not the original RIS/NBIB file.
                            .app_data(web::PayloadConfig::new(
                                upload_limit::CORPUS_UPLOAD_LIMIT_MIB * 1024 * 1024,
                            ))
                            .route(web::post().to(corpus::upload_corpus)),
                    )
                    .service(
                        web::resource("/corpus/enrich/{hash_hex}")
                            .route(web::get().to(corpus::enrich_corpus)),
                    )
                    .service(
                        web::resource("/usage_info/")
                            .route(web::post().to(usage::usage_info_request)),
                    ),
            )
            // Catch all route to serve frontend static files, with fallback to index.html for SPA routing
            .default_service(ResourceFiles::new("/", generated).resolve_not_found_to_root())
            .wrap(actix_web::middleware::Compress::default())
    })
    .workers(worker_count)
    .bind((cfg.bind_address, cfg.port))?
    .run()
    .await
}

#[cfg(test)]
mod test;
