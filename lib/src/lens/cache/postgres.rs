//! PostgreSQL backend implementation for the Lens cache

use crate::lens::article::{ArticleData, ArticleWithData};
use crate::lens::error::LensError;
use crate::lens::lensid::LensId;
use async_trait::async_trait;
use sqlx::PgPool;
use std::collections::HashMap;

use super::CacheBackend;

#[derive(sqlx::FromRow)]
struct ReferencesRow {
    pub lens_id: String,
    pub references_json: String,
}

impl ReferencesRow {
    fn extract(self) -> Result<(LensId, Vec<LensId>), LensError> {
        let lens_id = LensId::try_from(self.lens_id.as_str())?;
        let relationships: Vec<LensId> = serde_json::from_str(&self.references_json)
            .ok()
            .unwrap_or_default();

        Ok((lens_id, relationships))
    }
}

#[derive(sqlx::FromRow)]
struct CitationsRow {
    pub lens_id: String,
    pub citations_json: String,
}

impl CitationsRow {
    fn extract(self) -> Result<(LensId, Vec<LensId>), LensError> {
        let lens_id = LensId::try_from(self.lens_id.as_str())?;
        let citations: Vec<LensId> = serde_json::from_str(&self.citations_json)
            .ok()
            .unwrap_or_default();

        Ok((lens_id, citations))
    }
}

#[derive(sqlx::FromRow)]
struct ArticleRow {
    pub lens_id: String,
    pub article_json: String,
}

impl ArticleRow {
    fn extract(self) -> Result<ArticleWithData, LensError> {
        let lens_id = LensId::try_from(self.lens_id.as_str())?;
        let article_data: ArticleData = serde_json::from_str(&self.article_json)?;

        Ok(ArticleWithData {
            lens_id,
            article_data,
        })
    }
}

/// PostgreSQL-based cache backend
///
/// Uses two tables:
/// - `article_references`: stores immutable outgoing edges
/// - `article_citations`: stores mutable incoming edges with timestamps
///
/// Optimized for bulk operations with:
/// - Chunked multi-row inserts (more generous limits than SQLite)
/// - Single-transaction commits
/// - Native array operations with ANY() for efficient queries
/// - JSONB columns for better performance than TEXT
pub struct PostgresBackend {
    pool: PgPool,
}

impl PostgresBackend {
    /// Get current Unix timestamp.
    ///
    /// Returns an error if the system clock is set before Unix epoch (Jan 1, 1970),
    /// which would indicate a serious system clock issue.
    fn get_unix_timestamp() -> Result<i64, LensError> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs() as i64;
        Ok(timestamp)
    }
}

#[async_trait]
impl CacheBackend for PostgresBackend {
    async fn get_references(
        &self,
        ids: &[LensId],
    ) -> Result<HashMap<LensId, Vec<LensId>>, LensError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }

        // PostgreSQL allows us to use ANY with an array - more efficient than JSON
        let ids_vec: Vec<String> = ids.iter().map(|id| id.as_ref().to_string()).collect();

        let rows: Vec<ReferencesRow> = sqlx::query_as(
            r#"
                SELECT lens_id, references_json
                FROM article_references
                WHERE lens_id = ANY($1)
            "#,
        )
        .bind(&ids_vec)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(|x| x.extract()).collect()
    }

    async fn store_references(&self, batch: &[(LensId, Vec<LensId>)]) -> Result<(), LensError> {
        if batch.is_empty() {
            return Ok(());
        }

        // PostgreSQL has higher parameter limits, so we can use larger chunks
        // Postgres default max_prepared_transactions is 32767 parameters
        // With 3 params per row: 32767 / 3 = ~10922, use 5000 for safety
        const CHUNK_SIZE: usize = 5000;

        // Start transaction for all chunks
        let mut tx = self.pool.begin().await?;

        let rough_timestamp = Self::get_unix_timestamp()?;

        for chunk in batch.chunks(CHUNK_SIZE) {
            // Pre-serialize all JSON (handles errors before building query)
            let rows: Vec<(String, String, i64)> = chunk
                .iter()
                .map(|(id, refs)| {
                    let id_str = id.as_ref().to_string();
                    let refs_json = serde_json::to_string(refs)?;

                    Ok((id_str, refs_json, rough_timestamp))
                })
                .collect::<Result<Vec<_>, LensError>>()?;

            // Build multi-row INSERT
            let mut builder = sqlx::QueryBuilder::new(
                "INSERT INTO article_references (lens_id, references_json, fetched_at) ",
            );

            builder.push_values(rows, |mut b, (id_str, refs_json, timestamp)| {
                b.push_bind(id_str)
                    .push_bind(refs_json)
                    .push_bind(timestamp);
            });

            // References are immutable, so just ignore conflicts
            builder.push(" ON CONFLICT (lens_id) DO NOTHING");

            builder.build().execute(&mut *tx).await?;
        }

        // Commit once at the end
        tx.commit().await?;

        Ok(())
    }

    async fn get_citations(
        &self,
        ids: &[LensId],
    ) -> Result<HashMap<LensId, Vec<LensId>>, LensError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }

        // Calculate timestamp for 2 weeks ago (in Unix epoch seconds)
        let two_weeks_ago = Self::get_unix_timestamp()? - (14 * 24 * 60 * 60); // 14 days in seconds

        // Use PostgreSQL's native array operations + timestamp filter
        let ids_vec: Vec<String> = ids.iter().map(|id| id.as_ref().to_string()).collect();

        let rows: Vec<CitationsRow> = sqlx::query_as(
            r#"
                SELECT lens_id, citations_json
                FROM article_citations
                WHERE lens_id = ANY($1)
                AND fetched_at >= $2
            "#,
        )
        .bind(&ids_vec)
        .bind(two_weeks_ago)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(|x| x.extract()).collect()
    }

    async fn store_citations(&self, batch: &[(LensId, Vec<LensId>)]) -> Result<(), LensError> {
        if batch.is_empty() {
            return Ok(());
        }

        const CHUNK_SIZE: usize = 5000;

        // Start transaction for all chunks
        let mut tx = self.pool.begin().await?;

        let rough_timestamp = Self::get_unix_timestamp()?;

        for chunk in batch.chunks(CHUNK_SIZE) {
            // Pre-serialize all JSON (handles errors before building query)
            let rows: Vec<(String, String, i64)> = chunk
                .iter()
                .map(|(id, citations)| {
                    let id_str = id.as_ref().to_string();
                    let citations_json = serde_json::to_string(citations)?;

                    Ok((id_str, citations_json, rough_timestamp))
                })
                .collect::<Result<Vec<_>, LensError>>()?;

            // Build multi-row INSERT
            let mut builder = sqlx::QueryBuilder::new(
                "INSERT INTO article_citations (lens_id, citations_json, fetched_at) ",
            );

            builder.push_values(rows, |mut b, (id_str, citations_json, timestamp)| {
                b.push_bind(id_str)
                    .push_bind(citations_json)
                    .push_bind(timestamp);
            });

            // For citations, we want to update with fresh data on conflict
            builder.push(
                " ON CONFLICT (lens_id) DO UPDATE SET citations_json = EXCLUDED.citations_json, fetched_at = EXCLUDED.fetched_at",
            );

            builder.build().execute(&mut *tx).await?;
        }

        // Commit once at the end
        tx.commit().await?;

        Ok(())
    }

    async fn get_article_data(&self, ids: &[LensId]) -> Result<Vec<ArticleWithData>, LensError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        // PostgreSQL allows us to use ANY with an array - more efficient than JSON
        let ids_vec: Vec<String> = ids.iter().map(|id| id.as_ref().to_string()).collect();

        let rows: Vec<ArticleRow> = sqlx::query_as(
            r#"
                SELECT lens_id, article_json
                FROM article_data
                WHERE lens_id = ANY($1)
            "#,
        )
        .bind(&ids_vec)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(|x| x.extract()).collect()
    }

    async fn store_article_data(&self, batch: &[ArticleWithData]) -> Result<(), LensError> {
        if batch.is_empty() {
            return Ok(());
        }

        // PostgreSQL has higher parameter limits, so we can use larger chunks
        // Postgres default max_prepared_transactions is 32767 parameters
        // With 3 params per row: 32767 / 3 = ~10922, use 5000 for safety
        const CHUNK_SIZE: usize = 5000;

        // Start transaction for all chunks
        let mut tx = self.pool.begin().await?;

        let rough_timestamp = Self::get_unix_timestamp()?;

        for chunk in batch.chunks(CHUNK_SIZE) {
            // Pre-serialize all JSON (handles errors before building query)
            let rows: Vec<(String, String, i64)> = chunk
                .iter()
                .map(|article_with_data| {
                    let id_str = article_with_data.lens_id.as_ref().to_string();
                    let article_json = serde_json::to_string(&article_with_data.article_data)?;

                    Ok((id_str, article_json, rough_timestamp))
                })
                .collect::<Result<Vec<_>, LensError>>()?;

            // Build multi-row INSERT
            let mut builder = sqlx::QueryBuilder::new(
                "INSERT INTO article_data (lens_id, article_json, fetched_at) ",
            );

            builder.push_values(rows, |mut b, (id_str, refs_json, timestamp)| {
                b.push_bind(id_str)
                    .push_bind(refs_json)
                    .push_bind(timestamp);
            });

            // References are immutable, so just ignore conflicts
            builder.push(" ON CONFLICT (lens_id) DO NOTHING");

            builder.build().execute(&mut *tx).await?;
        }

        // Commit once at the end
        tx.commit().await?;

        Ok(())
    }

    async fn get_id_mapping(
        &self,
        string_ids: &[String],
    ) -> Result<HashMap<String, LensId>, LensError> {
        if string_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let ids_vec: Vec<String> = string_ids.to_vec();

        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"
                SELECT string_id, lens_id
                FROM id_mappings
                WHERE string_id = ANY($1)
            "#,
        )
        .bind(&ids_vec)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|(string_id, lens_id_str)| {
                let lens_id = LensId::try_from(lens_id_str.as_str())?;
                Ok((string_id, lens_id))
            })
            .collect()
    }

    async fn store_id_mapping(&self, batch: &[(String, LensId)]) -> Result<(), LensError> {
        if batch.is_empty() {
            return Ok(());
        }

        const CHUNK_SIZE: usize = 5000;

        let mut tx = self.pool.begin().await?;

        let rough_timestamp = Self::get_unix_timestamp()?;

        for chunk in batch.chunks(CHUNK_SIZE) {
            let rows: Vec<(String, String, i64)> = chunk
                .iter()
                .map(|(string_id, lens_id)| {
                    let lens_id_str = lens_id.as_ref().to_string();
                    (string_id.clone(), lens_id_str, rough_timestamp)
                })
                .collect();

            let mut builder = sqlx::QueryBuilder::new(
                "INSERT INTO id_mappings (string_id, lens_id, fetched_at) ",
            );

            builder.push_values(rows, |mut b, (string_id, lens_id_str, timestamp)| {
                b.push_bind(string_id)
                    .push_bind(lens_id_str)
                    .push_bind(timestamp);
            });

            builder.push(" ON CONFLICT (string_id) DO NOTHING");

            builder.build().execute(&mut *tx).await?;
        }

        tx.commit().await?;

        Ok(())
    }

    async fn mark_as_fetching(&self, id: &LensId) -> Result<bool, LensError> {
        let id_str = id.as_ref().to_string();
        let now = Self::get_unix_timestamp()?;

        // Stale threshold: 60 seconds
        let stale_threshold = now - 60;

        // Try to insert, or update if the existing record is stale (>60s old)
        let result = sqlx::query(
            r#"
            INSERT INTO pending_fetches (lens_id, started_at)
            VALUES ($1, $2)
            ON CONFLICT (lens_id) DO UPDATE
            SET started_at = EXCLUDED.started_at
            WHERE pending_fetches.started_at < $3
            "#,
        )
        .bind(&id_str)
        .bind(now)
        .bind(stale_threshold)
        .execute(&self.pool)
        .await?;

        // If rows_affected > 0, we successfully marked it (either inserted or updated stale)
        Ok(result.rows_affected() > 0)
    }

    async fn unmark_as_fetching(&self, id: &LensId) -> Result<(), LensError> {
        let id_str = id.as_ref().to_string();

        sqlx::query("DELETE FROM pending_fetches WHERE lens_id = $1")
            .bind(&id_str)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn is_being_fetched(&self, id: &LensId) -> Result<bool, LensError> {
        let id_str = id.as_ref().to_string();
        let now = Self::get_unix_timestamp()?;

        let stale_threshold = now - 60;

        let row: Option<(i64,)> = sqlx::query_as(
            r#"
            SELECT started_at FROM pending_fetches
            WHERE lens_id = $1 AND started_at >= $2
            "#,
        )
        .bind(&id_str)
        .bind(stale_threshold)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.is_some())
    }

    async fn mark_as_fetching_batch(
        &self,
        ids: &[LensId],
    ) -> Result<Vec<(LensId, bool)>, LensError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        let now = Self::get_unix_timestamp()?;
        let stale_threshold = now - 60;

        let ids_vec: Vec<String> = ids.iter().map(|id| id.as_ref().to_string()).collect();

        // Use PostgreSQL's UNNEST to insert multiple rows at once
        let rows: Vec<(String,)> = sqlx::query_as(
            r#"
            INSERT INTO pending_fetches (lens_id, started_at)
            SELECT unnest($1::text[]), $2
            ON CONFLICT (lens_id) DO UPDATE
            SET started_at = EXCLUDED.started_at
            WHERE pending_fetches.started_at < $3
            RETURNING lens_id
            "#,
        )
        .bind(&ids_vec)
        .bind(now)
        .bind(stale_threshold)
        .fetch_all(&self.pool)
        .await?;

        // Create a set of successfully marked IDs
        let marked_ids: std::collections::HashSet<String> =
            rows.into_iter().map(|(id,)| id).collect();

        // Build result vec matching input order
        let results = ids
            .iter()
            .map(|id| {
                let id_str = id.as_ref().to_string();
                let success = marked_ids.contains(&id_str);
                (id.clone(), success)
            })
            .collect();

        Ok(results)
    }

    async fn unmark_as_fetching_batch(&self, ids: &[LensId]) -> Result<(), LensError> {
        if ids.is_empty() {
            return Ok(());
        }

        let ids_vec: Vec<String> = ids.iter().map(|id| id.as_ref().to_string()).collect();

        sqlx::query(
            r#"
            DELETE FROM pending_fetches
            WHERE lens_id = ANY($1)
            "#,
        )
        .bind(&ids_vec)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn clear_pending_fetches(&self) -> Result<(), LensError> {
        sqlx::query("DELETE FROM pending_fetches")
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn clear(&self) -> Result<(), LensError> {
        let mut tx = self.pool.begin().await?;

        sqlx::query("DELETE FROM article_references")
            .execute(&mut *tx)
            .await?;

        sqlx::query("DELETE FROM article_citations")
            .execute(&mut *tx)
            .await?;

        sqlx::query("DELETE FROM article_data")
            .execute(&mut *tx)
            .await?;

        sqlx::query("DELETE FROM id_mappings")
            .execute(&mut *tx)
            .await?;

        sqlx::query("DELETE FROM pending_fetches")
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        Ok(())
    }
}

impl PostgresBackend {
    /// Create a new PostgreSQL backend from a pre-configured connection pool
    ///
    /// This method allows you to configure the connection pool size and other
    /// parameters before creating the backend. **Recommended for high-concurrency
    /// scenarios** where the default pool size (10 connections) may be insufficient.
    ///
    /// # Arguments
    /// * `pool` - Pre-configured sqlx PgPool
    ///
    /// # Example
    /// ```ignore
    /// use sqlx::postgres::PgPoolOptions;
    ///
    /// // Configure pool for high concurrency (e.g., 300+ concurrent users)
    /// let pool = PgPoolOptions::new()
    ///     .max_connections(50)  // Increase for high concurrency
    ///     .min_connections(10)  // Keep connections warm
    ///     .acquire_timeout(std::time::Duration::from_secs(5))
    ///     .connect("postgres://localhost/lens_cache")
    ///     .await?;
    ///
    /// let backend = PostgresBackend::from_pool(pool).await?;
    /// ```
    pub async fn from_pool(pool: PgPool) -> Result<Self, LensError> {
        let backend = Self { pool };
        backend.run_migrations().await?;
        backend.optimize_postgres().await?;

        Ok(backend)
    }

    /// Creates a PostgreSQL backend assuming the cache schema has already been
    /// provisioned (for example by `sqlx::migrate!` in `biblizap-server`).
    pub async fn from_migrated_pool(pool: PgPool) -> Result<Self, LensError> {
        let backend = Self { pool };
        backend.optimize_postgres().await?;

        Ok(backend)
    }

    /// Create a new PostgreSQL backend from a connection URL
    ///
    /// Uses default connection pool settings (max 10 connections). For high-concurrency
    /// scenarios (e.g., 16+ workers, 300+ concurrent users), consider using `from_pool()`
    /// with custom `PgPoolOptions` instead.
    ///
    /// # Arguments
    /// * `url` - PostgreSQL connection URL (e.g., "postgres://user:pass@localhost/dbname")
    ///
    /// # Example
    /// ```ignore
    /// let backend = PostgresBackend::from_url("postgres://localhost/lens_cache").await?;
    /// ```
    pub async fn from_url(url: &str) -> Result<Self, LensError> {
        let pool = PgPool::connect(url).await?;
        Self::from_pool(pool).await
    }

    /// Run database migrations (creates tables if they don't exist)
    async fn run_migrations(&self) -> Result<(), LensError> {
        // LensId tables (optimized with NoHasher)
        sqlx::query(
            r#"
            CREATE UNLOGGED TABLE IF NOT EXISTS article_references (
                lens_id TEXT PRIMARY KEY,
                references_json TEXT NOT NULL,
                fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE UNLOGGED TABLE IF NOT EXISTS article_citations (
                lens_id TEXT PRIMARY KEY,
                citations_json TEXT NOT NULL,
                fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        // Create index on fetched_at for citations (useful for TTL queries)
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_citations_fetched ON article_citations(fetched_at)",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE UNLOGGED TABLE IF NOT EXISTS article_data (
                lens_id TEXT PRIMARY KEY,
                article_json TEXT NOT NULL,
                fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        // ID mappings table (PMID/DOI/etc → LensId)
        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS id_mappings (
                string_id TEXT PRIMARY KEY,
                lens_id TEXT NOT NULL,
                fetched_at BIGINT NOT NULL DEFAULT extract(epoch from now())
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        // Pending fetches table (for request deduplication)
        sqlx::query(
            r#"
            CREATE UNLOGGED TABLE IF NOT EXISTS pending_fetches (
                lens_id TEXT PRIMARY KEY,
                started_at BIGINT NOT NULL DEFAULT extract(epoch from now())
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Apply PostgreSQL-specific optimizations
    async fn optimize_postgres(&self) -> Result<(), LensError> {
        // Analyze tables to update statistics for the query planner
        // This is safe to run even if tables are empty
        let _ = sqlx::query("ANALYZE article_references")
            .execute(&self.pool)
            .await;

        let _ = sqlx::query("ANALYZE article_citations")
            .execute(&self.pool)
            .await;

        Ok(())
    }
}

#[cfg(test)]
mod test;
