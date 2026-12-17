use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use biblizap_rs::lens::cache::{CacheBackend, PostgresBackend, SqliteBackend};
use biblizap_rs::lens::error::LensError;
use sqlx::postgres::PgPoolOptions;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use thiserror::Error;

/// Default local SQLite database used when no `database_url` is configured.
pub const DEFAULT_DATABASE_URL: &str = "sqlite://biblizap.db";

const DEFAULT_POSTGRES_MAX_CONNECTIONS: u32 = 10;
const DEFAULT_SQLITE_FILE_MAX_CONNECTIONS: u32 = 4;

static POSTGRES_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
static SQLITE_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations_sqlite");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseBackendKind {
    Postgres,
    Sqlite,
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("Unsupported database URL ({0}); expected sqlite:... or postgres://...")]
    UnsupportedUrl(String),
    #[error("Invalid SQLite database URL: {0}")]
    InvalidSqliteOptions(#[source] sqlx::Error),
    #[error("Failed to create parent directory '{path}': {source}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Failed to connect to database: {0}")]
    Connect(#[source] sqlx::Error),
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

fn is_sqlite_memory(url: &str, options: &SqliteConnectOptions) -> bool {
    options.get_filename() == Path::new(":memory:")
        || url == "sqlite::memory:"
        || url.starts_with("sqlite::memory:?")
}

/// Unified application and cache database handle selecting PostgreSQL or SQLite at runtime.
#[derive(Clone)]
pub enum Database {
    Postgres(sqlx::PgPool),
    Sqlite(sqlx::SqlitePool),
}

impl Database {
    pub async fn connect(url: &str) -> Result<Self, DatabaseError> {
        Self::connect_with_max_connections(url, DEFAULT_POSTGRES_MAX_CONNECTIONS).await
    }

    pub async fn connect_with_max_connections(
        url: &str,
        postgres_max_connections: u32,
    ) -> Result<Self, DatabaseError> {
        match detect_backend(url)? {
            DatabaseBackendKind::Postgres => {
                let pool = PgPoolOptions::new()
                    .max_connections(postgres_max_connections)
                    .connect(url)
                    .await
                    .map_err(DatabaseError::Connect)?;
                Ok(Self::Postgres(pool))
            }
            DatabaseBackendKind::Sqlite => {
                let options = SqliteConnectOptions::from_str(url)
                    .map_err(DatabaseError::InvalidSqliteOptions)?;
                let is_memory = is_sqlite_memory(url, &options);

                if !is_memory
                    && let Some(parent) = options
                        .get_filename()
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                {
                    std::fs::create_dir_all(parent).map_err(|source| {
                        DatabaseError::CreateDirectory {
                            path: parent.to_path_buf(),
                            source,
                        }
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
                let pool = SqlitePoolOptions::new()
                    .max_connections(max_connections)
                    .connect_with(options)
                    .await
                    .map_err(DatabaseError::Connect)?;
                Ok(Self::Sqlite(pool))
            }
        }
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            Self::Postgres(_) => "PostgreSQL",
            Self::Sqlite(_) => "SQLite",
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
