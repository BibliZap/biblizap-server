use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use biblizap_rs::lens::cache::{CacheBackend, PostgresBackend, SqliteBackend};
use biblizap_rs::lens::error::LensError;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use thiserror::Error;

/// Default local SQLite database used when no `database_url` is configured.
pub const DEFAULT_DATABASE_URL: &str = "sqlite://biblizap.db";

const DEFAULT_POSTGRES_MAX_CONNECTIONS: u32 = 20;
const DEFAULT_SQLITE_FILE_MAX_CONNECTIONS: u32 = 4;

static POSTGRES_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
static SQLITE_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations_sqlite");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseBackendKind {
    Postgres,
    Sqlite,
}

impl DatabaseBackendKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::Sqlite => "SQLite",
        }
    }
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("Unsupported database URL ({0}); expected sqlite:... or postgres://...")]
    UnsupportedUrl(String),
    #[error("Invalid PostgreSQL database URL ({0})")]
    InvalidPostgresOptions(String),
    #[error("Invalid SQLite database URL: {0}")]
    InvalidSqliteOptions(#[source] sqlx::Error),
    #[error("Failed to create parent directory '{path}': {source}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Failed to connect to database ({target}): {source}")]
    Connect {
        target: String,
        #[source]
        source: sqlx::Error,
    },
    #[error("Failed to run database migrations: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("Failed to initialize cache backend: {0}")]
    Cache(#[from] LensError),
}

fn describe_url_scheme(url: &str) -> String {
    if let Some((scheme, _)) = url.split_once("://")
        && !scheme.is_empty()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return format!("scheme '{scheme}://'");
    }
    "missing or unrecognized scheme".to_string()
}

pub fn detect_backend(url: &str) -> Result<DatabaseBackendKind, DatabaseError> {
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        Ok(DatabaseBackendKind::Postgres)
    } else if url.starts_with("sqlite:") {
        Ok(DatabaseBackendKind::Sqlite)
    } else {
        Err(DatabaseError::UnsupportedUrl(describe_url_scheme(url)))
    }
}

pub fn backend_label(url: &str) -> &'static str {
    detect_backend(url)
        .map(DatabaseBackendKind::label)
        .unwrap_or("<unrecognized>")
}

fn is_sqlite_memory(url: &str, options: &SqliteConnectOptions) -> bool {
    options.get_filename() == Path::new(":memory:")
        || url == "sqlite::memory:"
        || url.starts_with("sqlite::memory:?")
}

fn format_postgres_target(options: &PgConnectOptions) -> String {
    let host_or_socket = match options.get_socket() {
        Some(socket) => socket.display().to_string(),
        None => format!("{}:{}", options.get_host(), options.get_port()),
    };
    match options.get_database() {
        Some(db) if !db.is_empty() => format!("postgres://{host_or_socket}/{db}"),
        _ => format!("postgres://{host_or_socket}"),
    }
}

fn format_sqlite_target(options: &SqliteConnectOptions) -> String {
    let filename = options.get_filename();
    if filename == Path::new(":memory:")
        || filename
            .to_str()
            .is_some_and(|s| s.starts_with("file:sqlx-in-memory"))
    {
        "sqlite::memory:".to_string()
    } else {
        format!("sqlite://{}", filename.display())
    }
}

async fn connect_postgres_with_timeout(
    url: &str,
    acquire_timeout: Duration,
) -> Result<sqlx::PgPool, DatabaseError> {
    let options = PgConnectOptions::from_str(url)
        .map_err(|_| DatabaseError::InvalidPostgresOptions(describe_url_scheme(url)))?;
    let target = format_postgres_target(&options);
    PgPoolOptions::new()
        .max_connections(DEFAULT_POSTGRES_MAX_CONNECTIONS)
        .acquire_timeout(acquire_timeout)
        .connect_with(options)
        .await
        .map_err(|source| DatabaseError::Connect { target, source })
}

async fn connect_postgres(url: &str) -> Result<sqlx::PgPool, DatabaseError> {
    connect_postgres_with_timeout(url, Duration::from_secs(10)).await
}

async fn connect_sqlite(url: &str) -> Result<sqlx::SqlitePool, DatabaseError> {
    let options =
        SqliteConnectOptions::from_str(url).map_err(DatabaseError::InvalidSqliteOptions)?;
    let is_memory = is_sqlite_memory(url, &options);
    let target = format_sqlite_target(&options);

    if !is_memory
        && let Some(parent) = options
            .get_filename()
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|source| DatabaseError::CreateDirectory {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let options = options
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true)
        .pragma("temp_store", "MEMORY")
        .pragma("cache_size", "-64000");

    // Keep a single connection for `:memory:` so migrations and queries share one DB.
    let max_connections = if is_memory {
        1
    } else {
        DEFAULT_SQLITE_FILE_MAX_CONNECTIONS
    };
    SqlitePoolOptions::new()
        .max_connections(max_connections)
        .connect_with(options)
        .await
        .map_err(|source| DatabaseError::Connect { target, source })
}

/// Unified application and cache database handle selecting PostgreSQL or SQLite at runtime.
#[derive(Clone)]
pub enum Database {
    Postgres(sqlx::PgPool),
    Sqlite(sqlx::SqlitePool),
}

impl Database {
    pub async fn connect(url: &str) -> Result<Self, DatabaseError> {
        match detect_backend(url)? {
            DatabaseBackendKind::Postgres => Ok(Self::Postgres(connect_postgres(url).await?)),
            DatabaseBackendKind::Sqlite => Ok(Self::Sqlite(connect_sqlite(url).await?)),
        }
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            Self::Postgres(_) => DatabaseBackendKind::Postgres.label(),
            Self::Sqlite(_) => DatabaseBackendKind::Sqlite.label(),
        }
    }

    /// Returns a non-secret summary of the connected database target
    /// (`postgres://host:port/db` or SQLite path/`:memory:`).
    pub fn target_summary(&self) -> String {
        match self {
            Self::Postgres(pool) => format_postgres_target(&pool.connect_options()),
            Self::Sqlite(pool) => format_sqlite_target(&pool.connect_options()),
        }
    }

    pub async fn run_migrations(&self) -> Result<(), sqlx::migrate::MigrateError> {
        match self {
            Self::Postgres(pool) => POSTGRES_MIGRATOR.run(pool).await,
            Self::Sqlite(pool) => SQLITE_MIGRATOR.run(pool).await,
        }
    }

    pub async fn init_cache(&self) -> Result<Arc<dyn CacheBackend>, LensError> {
        match self {
            Self::Postgres(pool) => Ok(Arc::new(
                PostgresBackend::from_migrated_pool(pool.clone()).await?,
            )),
            Self::Sqlite(pool) => Ok(Arc::new(SqliteBackend::from_migrated_pool(pool.clone()))),
        }
    }

    pub async fn ping(&self) -> Result<(), sqlx::Error> {
        match self {
            Self::Postgres(pool) => sqlx::query("SELECT 1").execute(pool).await.map(|_| ()),
            Self::Sqlite(pool) => sqlx::query("SELECT 1").execute(pool).await.map(|_| ()),
        }
    }
}

#[cfg(test)]
mod test;
