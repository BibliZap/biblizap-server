use actix_web::{App, HttpServer, web};
use actix_web_static_files::ResourceFiles;
use biblizap_rs::lens::cache::postgres::PostgresBackend;
use config as conf;
use serde::Deserialize;
use std::env;
use std::path::PathBuf;

mod common;
mod corpus;
mod error;
mod geoip;
mod health;
mod snowball;
mod tracking;
#[path = "../shared/upload_limit.rs"]
mod upload_limit;
mod usage;

use snowball::snowball_request;

// Includes the generated code for static files (frontend build).
include!(concat!(env!("OUT_DIR"), "/generated.rs"));

// Embeds SQL files from `./migrations` into the binary at compile time (`migrations/` is not needed at runtime).
static TRACKING_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

async fn run_tracking_migrations(pool: &sqlx::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    TRACKING_MIGRATOR.run(pool).await
}

/// Application configuration holding necessary secrets/settings.
struct AppConfig {
    lens_api_key: String,
    cache_backend: PostgresBackend,
    cache_database_pool: sqlx::PgPool,
    database_pool: sqlx::PgPool,
}

/// Configuration that can be loaded from `biblizap.toml`.
#[derive(Debug, Deserialize, Default)]
struct FileConfig {
    lens_api_key: Option<String>,
    cache_backend_url: Option<String>,
    database_url: Option<String>,
    openalex_dump_path: Option<PathBuf>,
    bind_address: Option<String>,
    port: Option<u16>,
}

/// Main function to start the Actix-web server.
/// Parses command-line arguments for the API key and port,
/// loads the frontend static files, and serves the application.
#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let args = Args::parse();

    // Initialize logging: prefer RUST_LOG if set, otherwise fall back to the CLI log level.
    // `tracing-subscriber` bridges `log` records from dependencies via `tracing-log`.
    let env_filter = tracing_subscriber::EnvFilter::builder()
        .with_default_directive(args.log_level.into())
        .from_env_lossy();
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    // Load configuration files (defaults < config file < env < CLI)
    // Precedence (highest -> lowest): ./biblizap.toml  >  $XDG_CONFIG_HOME/biblizap/biblizap.toml  >  /etc/biblizap/biblizap.toml
    // Use XDG_CONFIG_HOME if present, otherwise fall back to $HOME/.config
    let user_config_dir = env::var("XDG_CONFIG_HOME").ok().unwrap_or_else(|| {
        let home = env::var("HOME").unwrap_or_default();
        format!("{}/.config", home)
    });

    let builder = conf::Config::builder();
    let builder = if let Some(config_path) = &args.config {
        builder.add_source(conf::File::from(config_path.clone()))
    } else {
        builder
            .add_source(conf::File::with_name("/etc/biblizap/biblizap.toml").required(false))
            .add_source(
                conf::File::with_name(&format!("{}/biblizap/biblizap.toml", user_config_dir))
                    .required(false),
            )
            .add_source(conf::File::with_name("biblizap.toml").required(false))
    };
    let settings = builder
        .add_source(
            conf::Environment::with_prefix("BIBLIZAP")
                .prefix_separator("_")
                .separator("__")
                .try_parsing(true),
        )
        .build()
        .unwrap_or_else(|error| {
            tracing::error!("Unable to load configuration: {error}");
            std::process::exit(1);
        });

    let file_cfg: FileConfig = settings.try_deserialize().unwrap_or_else(|error| {
        tracing::error!("Invalid configuration: {error}");
        std::process::exit(1);
    });

    // Defaults
    const DEFAULT_BIND: &str = "127.0.0.1";
    const DEFAULT_PORT: u16 = 35642;

    // Merge: cli > config file > defaults
    let bind_address = args
        .bind_address
        .clone()
        .or(file_cfg.bind_address)
        .unwrap_or_else(|| DEFAULT_BIND.to_string());

    let port = args.port.or(file_cfg.port).unwrap_or(DEFAULT_PORT);

    // lens api key: CLI -> config file -> env var -> error
    let lens_api_key = args
        .lens_api_key
        .clone()
        .or(file_cfg.lens_api_key)
        .or_else(|| env::var("BIBLIZAP_LENS_API_KEY").ok())
        .unwrap_or_else(|| {
            tracing::error!(
                "Lens API key is required via CLI, config file, or BIBLIZAP_LENS_API_KEY env"
            );
            std::process::exit(1);
        });

    let cache_backend_url = args
        .cache_backend_url
        .clone()
        .or(file_cfg.cache_backend_url)
        .or_else(|| env::var("BIBLIZAP_CACHE_BACKEND_URL").ok())
        .unwrap_or_else(|| {
            tracing::error!(
                "Cache backend URL is required via CLI, config file, or BIBLIZAP_CACHE_BACKEND_URL env"
            );
            std::process::exit(1);
        });

    let openalex_dump_path = args
        .openalex_dump_path
        .clone()
        .or(file_cfg.openalex_dump_path)
        .or_else(|| {
            env::var("BIBLIZAP_OPENALEX_DUMP_PATH")
                .ok()
                .map(PathBuf::from)
        });

    if let Some(path) = &openalex_dump_path {
        tracing::info!("Configured OpenAlex dump path: {}", path.display());
    }

    // For heavy IO workload with 4 workers per CPU
    let worker_count = num_cpus::get() * 4 * 2;

    // Create cache database connection pool with proper sizing for concurrent workers
    // Each worker may need to query the cache, so we allocate 2 connections per worker
    let cache_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(worker_count as u32)
        .connect(&cache_backend_url)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("Unable to connect to the cache database: {e}");
            std::process::exit(1);
        });

    tracing::info!(
        "Connected to cache database with {} max connections",
        worker_count
    );

    // Create PostgresBackend from pre-configured pool (runs migrations automatically)
    let cache_database_pool = cache_pool.clone();
    let cache_backend = biblizap_rs::lens::cache::postgres::PostgresBackend::from_pool(cache_pool)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("Unable to initialize cache backend: {e}");
            std::process::exit(1);
        });

    let tracking_database_url = file_cfg
        .database_url
        .or_else(|| env::var("DATABASE_URL").ok())
        .unwrap_or_else(|| {
            tracing::error!(
                "Tracking database URL is required via database_url, BIBLIZAP_DATABASE_URL, or legacy DATABASE_URL"
            );
            std::process::exit(1);
        });

    // Create tracking database connection pool with proper sizing for concurrent workers
    let database_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(worker_count as u32)
        .connect(&tracking_database_url)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("Unable to connect to tracking database: {e}");
            std::process::exit(1);
        });

    tracing::info!("Connected to tracking database");

    run_tracking_migrations(&database_pool)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("Unable to apply tracking database migrations: {e}");
            std::process::exit(1);
        });
    tracing::info!("Applied tracking database migrations");

    geoip::init();
    tracing::info!("Initialized embedded GeoIP database");

    let config = web::Data::new(AppConfig {
        lens_api_key,
        cache_backend,
        cache_database_pool,
        database_pool,
    });

    tracing::info!("Listening on http://{}:{}", bind_address, port);
    tracing::info!(
        "Running with {} workers (4x {} CPUs) for heavy IO workload",
        worker_count,
        num_cpus::get()
    );

    HttpServer::new(move || {
        let generated = generate();

        App::new()
            .app_data(config.clone())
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
    .bind((bind_address, port))?
    .run()
    .await
}

use clap::Parser;

/// Run an instance of BibliZap
#[derive(Parser, Debug, Clone)]
#[command(
        version,
        about,
        long_about = None,
        after_long_help = color_print::cstr!(
r#"<bold><underline>Configuration:</underline></bold>
Configuration files are searched in the following order:
    ./biblizap.toml
    $XDG_CONFIG_HOME/biblizap/biblizap.toml (falls back to $HOME/.config/biblizap/biblizap.toml)
    /etc/biblizap/biblizap.toml

Use --config PATH to load only an explicit TOML file instead of searching.

Environment variables with the prefix BIBLIZAP_ are also read (e.g. BIBLIZAP_LENS_API_KEY).

Values available in the config:
    - bind_address
    - port
    - lens_api_key
    - cache_backend_url
    - database_url
    - openalex_dump_path

Secrets: keep `biblizap.toml` file mode 600 when it contains API keys or database URLs.

CLI flags override config and env."#),
)]
struct Args {
    /// Explicit TOML configuration file; disables automatic file discovery
    #[arg(long)]
    config: Option<PathBuf>,

    /// Your Lens.org API key (optional; can come from config or env)
    #[arg(short, long)]
    lens_api_key: Option<String>,

    /// An URL to a working postgresql cache database (optional; can come from config or env)
    #[arg(short, long)]
    cache_backend_url: Option<String>,

    /// Path to an OpenAlex gzipped JSON/JSONL dump file or dump directory
    #[arg(long)]
    openalex_dump_path: Option<PathBuf>,

    /// Address to bind the server (optional; overrides config)
    #[arg(short, long)]
    bind_address: Option<String>,

    /// Port on which to listen (optional; overrides config)
    #[arg(short, long)]
    port: Option<u16>,

    /// Log level for the application
    #[arg(short = 'L', long, default_value_t = tracing_subscriber::filter::LevelFilter::INFO)]
    log_level: tracing_subscriber::filter::LevelFilter,
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn database_url_deserializes_from_toml() {
        let config: FileConfig = conf::Config::builder()
            .add_source(conf::File::from_str(
                r#"database_url = "postgres://localhost/biblizap""#,
                conf::FileFormat::Toml,
            ))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();

        assert_eq!(
            config.database_url.as_deref(),
            Some("postgres://localhost/biblizap")
        );
    }

    #[sqlx::test(migrations = false)]
    async fn embedded_tracking_migrations_apply_cleanly_and_are_idempotent(
        pool: sqlx::PgPool,
    ) -> Result<(), sqlx::Error> {
        run_tracking_migrations(&pool).await.unwrap();
        // Re-running on an already-migrated database must be a no-op.
        run_tracking_migrations(&pool).await.unwrap();

        let applied_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = true")
                .fetch_one(&pool)
                .await?;
        assert_eq!(applied_count, TRACKING_MIGRATOR.iter().count() as i64);

        Ok(())
    }
}
