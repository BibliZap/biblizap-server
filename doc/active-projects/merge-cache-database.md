# Active Project: Optional Unified PostgreSQL Database (Cache + Tracking)

## Priority
3 (Low priority / Nice-to-have)

## Goal
Allow `biblizap-server` to run against a single PostgreSQL database by making `cache_backend_url` optional and falling back to `database_url` (ideally isolating cache tables in a dedicated PostgreSQL schema), while preserving backward compatibility for deployments that configure two separate databases.

## Context & Trade-offs
- Currently `biblizap-server` opens two pools (`cache_pool` via `cache_backend_url` and `database_pool` via `database_url`), each sized to `num_cpus * 8` connections, and checks both in `/health`.
- Cache tables (`article_references`, `article_citations`, `article_data`, `pending_fetches` as `UNLOGGED`, plus `id_mappings`) are ephemeral and high-volume, whereas `bbz_events` and `bbz_corpora` are durable analytics/user data.
- Production already runs cleanly with two databases, so this is not urgent; its main benefit is simplifying self-hosting setup (especially paired with cross-platform binaries) and halving idle connection pools when one database is used.

## Planned Steps

1. **Schema Isolation Option in `PostgresBackend` (`lib/src/lens/cache/postgres.rs`)**
   - Support placing cache tables in a dedicated schema (e.g. `lens_cache`) when sharing a database, making backups (`pg_dump --exclude-schema=lens_cache`) and cache wipes clean.

2. **Make `cache_backend_url` Optional (`src/main.rs`, `src/health.rs`, config/install)**
   - Fall back to `database_pool` when `cache_backend_url` is unset (skipping duplicate pool creation and duplicate `SELECT 1` health checks on the same pool).
   - Keep explicit `cache_backend_url` supported for existing production configs.
