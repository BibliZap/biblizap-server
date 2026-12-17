# Active Project: Embedded Startup Migrations, Security Audit & Minimal CI

## Priority
3 (Steps 1 & 2 complete; optional Step 3 deferred until release binary pipeline)

## Goal
Make `biblizap-server` self-contained regarding tracking database schema updates on startup, and establish a lightweight, vendor-neutral CI/security workflow (standard `cargo audit`, `trunk build`, `clippy`, `sqlx` tests) that relies as little as possible on GitHub-specific tooling.

## Rationale & Guardrails
- **Portable automation:** Keep checks in standard Cargo / shell commands (`cargo audit`, `./build.sh`, `cargo test`) so GitHub Actions acts only as a thin trigger that can be reproduced locally or moved to another CI host at any time.
- **No `sqlx-cli` needed in production:** `sqlx::migrate!("./migrations")` embeds SQL files into the compiled binary at build time (compatible with `SQLX_OFFLINE=true`), matching `PostgresBackend::from_pool` for the cache DB and embedded `frontend/dist` + GeoIP assets.
- **Keep `.sqlx/` workflow unchanged:** Compile-time checked `sqlx::query!` macros still validate against the local DB in dev and `.sqlx/` metadata under `SQLX_OFFLINE=true`; when adding schema-changing migrations, apply locally first and run `cargo sqlx prepare`.

## Steps

1. **Embedded Tracking Migrations on Startup (`build.rs`, `src/main.rs`) — Done**
   - Watch `./migrations` in `build.rs` via `change_detection` so new `.sql` files always trigger macro re-expansion.
   - Run `sqlx::migrate!("./migrations").run(&database_pool).await` in `src/main.rs` right after connecting to the tracking database and before binding `HttpServer`.
   - Verify offline build (`SQLX_OFFLINE=true`), `clippy`, and `#[sqlx::test]` idempotency.

2. **Reproducible CI & Security Audit (`cargo audit` + Build/Test) — Done**
   - Add a minimal CI workflow running `trunk build`, `SQLX_OFFLINE=true cargo clippy --all-targets`, `cargo test` (with a PostgreSQL service container for `#[sqlx::test]`), and `cargo audit` against RustSec.
   - Keep CI checks strictly isolated from deployment secrets.

3. **Optional `release` Deployment Script (Future / Trigger-Agnostic)**
   - Create a standalone deploy script (and optionally wire a `release` branch workflow to it later) to deploy the compiled binary, restart systemd, and verify `/health` with rollback on failure.
