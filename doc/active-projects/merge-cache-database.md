# Active Project: Unified Database & Pluggable SQLite/PostgreSQL Backend

## Priority
1 (Immediate — precedes `cross-platform-binaries.md`)

## Goal
Simplify configuration, deployment, and self-hosting by collapsing the server's two database configurations (`database_url` + `cache_backend_url`) into a single unified database, and then adding a runtime-selectable SQLite backend so `biblizap-server` can default to a local SQLite database out of the box while still supporting PostgreSQL for multi-user production deployments.

## Rationale & Guardrails
- **Single database everywhere:** Require at most one `database_url` (`--database-url`, `BIBLIZAP_DATABASE_URL`, `database_url` in `biblizap.toml`, or legacy `DATABASE_URL`) and drop `cache_backend_url`.
- **Single SQLx migration source:** Provision cache tables (`article_references`, `article_citations`, `article_data`, `id_mappings`, `pending_fetches`) alongside tracking/corpora tables in `migrations/` (`006_cache_tables.sql`) so `PostgresBackend::from_migrated_pool` uses plain static SQL without runtime schema rewriting (keeping `from_pool` / `from_url` intact for standalone `biblizap-rs` callers).
- **Optional cache opt-out:** Keep caching enabled by default, and expose `--no-cache` (plus `use_cache = false` config/env) using `biblizap_rs::snowball_with_exclusions(..., None, ...)`.
- **Same codebase supports both scale and zero-setup:** PostgreSQL (`migrations/`, `sqlx::query!`) remains first-class for concurrent production instances; SQLite (`SqlitePool` shared between tracking and `SqliteBackend`, `migrations_sqlite/`) becomes the zero-dependency default once Step 2 lands.

## Steps

1. **Unified Single PostgreSQL Database (`migrations/006_cache_tables.sql`, `lib/src/lens/cache/postgres.rs`, `src/main.rs`, `src/snowball.rs`, `src/corpus.rs`, `src/health.rs`, config/install)**
   - Add `migrations/006_cache_tables.sql` and `PostgresBackend::from_migrated_pool(pool)` (runs `ANALYZE`, skips duplicate DDL) while keeping `postgres.rs` queries as plain static SQL strings.
   - Remove `cache_backend_url` / `cache_database_pool` from `AppConfig`, CLI flags, `health`, `biblizap.example.toml`, `install.sh`, and `README.md`.
   - Add `-d, --database-url` and `--no-cache` (`use_cache` config option) and wire `AppConfig::cache() -> Option<&dyn CacheBackend>` into `snowball` and `corpus`.
   - Verify with `./scripts/ci.sh` and `#[sqlx::test]`.

2. **Pluggable Storage Backend (PostgreSQL / SQLite) + Default to SQLite**
   - Add `SqliteBackend::from_pool(SqlitePool)` / `from_migrated_pool(SqlitePool)` in `lib/src/lens/cache/sqlite.rs` (configuring `create_if_missing`, WAL, `busy_timeout`, and per-connection pragmas) so tracking and cache share one `SqlitePool` cleanly.
   - Extract an app storage interface (for tracking, daily usage, corpora, and health) with both a PostgreSQL implementation (preserving `migrations/` and `.sqlx` offline checks) and a SQLite implementation (`migrations_sqlite/` via `sqlx::migrate!`).
   - Select backend at startup from `database_url`, defaulting to a local SQLite database file when no URL is configured.
