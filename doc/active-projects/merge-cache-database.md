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

1. **Unified Single PostgreSQL Database — Done (`f529f2a`)**
   - Added `migrations/006_cache_tables.sql` and `PostgresBackend::from_migrated_pool(pool)`.
   - Removed `cache_backend_url` / `cache_database_pool` and added `-d, --database-url` and `--no-cache` (`use_cache` config option).

2. **Pluggable Storage Backend (PostgreSQL / SQLite) + Default to SQLite — Done (pending review)**
   - Added `SqliteBackend::from_pool` / `from_migrated_pool` in `lib/src/lens/cache/sqlite.rs`.
   - Added `Database` backend abstraction (`src/db.rs`) + `migrations_sqlite/` (`sqlx::migrate!`), preserving `.sqlx` offline checks on PostgreSQL and supporting runtime SQLite/PostgreSQL selection defaulting to `sqlite://biblizap.db`.
