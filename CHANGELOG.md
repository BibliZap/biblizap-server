# Changelog

All notable changes to `biblizap-server` are documented in this file.
Release notes for each `v*` tag are extracted automatically from its matching `## [x.y.z]` section by `scripts/package-release.sh`.

## [2.0.0] - 2026-12-20

First tagged GitHub release of `biblizap-server`. **Why v2.0.0?** `v1` was the original R Shiny application (Aug–Nov 2023, outside this repository); this release consolidates the Rust (`actix-web`) + WebAssembly (`yew`) rewrite developed continuously since October 2023 into a versioned, standalone release. See `CHANGELOG.md` for the full 2023–2026 timeline.

### Nov–Dec 2026 (Leading into v2.0.0)
- **Standalone cross-platform releases:** minimized static Linux (`x86_64-unknown-linux-musl` with `mimalloc`, 12.9 MB archive) and Windows (`x86_64-pc-windows-gnu`, 12.8 MB archive) packages containing the binary, `biblizap.example.toml`, `README.md`, and `LICENSE`, plus `SHA256SUMS.txt` (`strip = "symbols"`, `lto = "thin"`, `wasm-opt -Oz`, unused assets removed).
- **Unified database defaulting to SQLite:** merged cache and tracking into a single database supporting local SQLite (default, auto-created) and PostgreSQL, with embedded startup migrations.
- **Binary Postcard API:** `/api`, `/api/corpus/enrich`, and `/api/usage_info/` default to compact Postcard payloads (`?format=json` still supported).
- **Usage & country analytics:** embedded GeoIP MMDB lookup, interactive `/usage` charts, and country breakdown.
- **Direct systematic review flow:** runs systematic review directly without manual seed selection.
- **Hardened config & error handling:** extracted `config` module with Unix/Windows default paths, unknown-key warnings, and secret-redacted logging; added structured `tracing`, client-safe `*ApiError` types, and `/api` error-boundary middleware.
- **Production ops, CI & release pipeline:** Nginx/fail2ban installer scripts, portable `scripts/ci.sh` + GitHub Actions CI (`build.sh`, Clippy, tests, `cargo audit`), and tag-gated release publishing using `CHANGELOG.md`.

## Earlier History (untagged)

- **2026-06 – 2026-10 — Monitoring, ranking & browser extensions:** added `/api/usage_info/` and prototype usage page, `/health` endpoint and standalone stateful `biblizap-monitor` crate, `sqlx` offline mode, deterministic ordering (`score > lensid`), exclusion lists applied before cutting `N` with multi-file uploads, and Firefox/Chrome browser extensions.
- **2026-04 – 2026-05 — Systematic review, PubMed search & monorepo:** added corpus/denylist API with multi-file uploads (including `.nbib` for PubMed compatibility) and filtering/sorting, DOI/PMID enrichment with caching, Systematic Review and Seed Selection pages, client-side free-text PubMed search with seed picker, and merged `biblizap-rs` into the workspace monorepo.
- **2026-02 – 2026-03 — Caching, analytics & UI overhaul:** added PostgreSQL Lens response caching, switched to privacy-respecting request-only analytics (personal tracking removed), modernized the results view with infinite scroll & list layout (#1), added SPA routing, separated search/results pages with `BiblizapSearchBar`, re-added advanced query settings, slimmed WASM output, and added `biblizap.example.toml`.
- **2023-10 – 2025-10 — Core Rust/Yew rewrite & service install:** initial `actix-web` + Yew/WASM rewrite (first commit `2023-10-02`), bundled frontend into the executable (`2024-02`), RIS & BibTeX exports with article selection downloads, TOML config file support, configurable bind address/port, and `systemd` installer script.
- **2023-08 – 2023-11 *(v1, outside this repository)*:** original R Shiny application.
