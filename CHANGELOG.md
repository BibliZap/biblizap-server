# Changelog

All notable changes to `biblizap-server` are documented in this file.
Release notes for each `v*` tag are extracted automatically from its matching `## [x.y.z]` section by `scripts/package-release.sh`.

## [Unreleased]

## [2.0.0] - 2026-12-20

First production release of the Rust (`actix-web`) + WebAssembly (`yew`) rewrite, succeeding the original R Shiny v1 application.

### Highlights
- **Single self-contained executable:** embeds the compiled Yew/WASM frontend, compressed GeoIP database, and SQL database migrations directly into one binary.
- **Standalone cross-platform builds:** reproducible static Linux (`x86_64-unknown-linux-musl` with `mimalloc`, 12.9 MB archive) and Windows (`x86_64-pc-windows-gnu`, 12.8 MB archive) packages containing the binary, `biblizap.example.toml`, `README.md`, and `LICENSE`, plus `SHA256SUMS.txt`.
- **Unified database with SQLite default:** merges cache and tracking into a single database supporting both local SQLite (default, auto-created) and PostgreSQL, with embedded startup migrations.
- **Binary Postcard API:** `/api`, `/api/corpus/enrich`, and `/api/usage_info/` default to compact Postcard payloads (`?format=json` still supported).
- **Interactive usage & country analytics:** embedded IP-to-country GeoIP lookup with daily usage charts and country breakdown on `/usage`.
- **Modernized results & systematic review UI:** infinite scroll and list layout (#1), plus streamlined systematic review without manual seed selection.
- **Hardened configuration & errors:** typed startup config with unknown-key warnings and secret-redacted logging (Unix and Windows default paths), structured `tracing`, and client-safe API error boundaries.
- **Deployment & CI:** portable `scripts/ci.sh` (`build.sh`, Clippy, tests, `cargo audit`), tag-gated release pipeline, and Nginx/fail2ban installer scripts.
