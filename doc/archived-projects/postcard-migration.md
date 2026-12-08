# Archived Project: Binary Wire Codec Migration (`postcard`)

## Goal
Migrate internal Rust-to-Rust endpoints between `biblizap-server` and `biblizap-frontend` from JSON to `postcard` for native Rust typing (`Option<CountryCode>`, integer map keys) and lower WASM deserialization memory/CPU cost on large article sets — while retaining opt-in JSON (`?format=json`) on API endpoints for scripting and debugging.

## Rationale & Guardrails
- **`postcard` over `bincode`:** `bincode` `1.x` is unmaintained (and only appears transitively via Yew's `gloo-worker`). `postcard` is actively maintained, `serde`-based, compact (`varint`-encoded), and `no_std`/WASM-friendly.
- **HTTP compression note (measured at 1,000 articles):** `actix_web::middleware::Compress::default()` makes wire sizes nearly identical (`628,216` bytes `postcard` vs `628,712` bytes JSON over `--compressed` HTTP, since abstract text dominates once JSON keys are compressed), so the practical win is native Rust typing and zero intermediate `serde_json::Value` DOM allocation in WASM.
- **Single source of truth before binary framing:** Because `postcard` is non-self-describing (matching fields strictly by declaration order rather than names), shared wire structs live in `shared/` and are included via `#[path = ...]` so backend and frontend stay locked in field order.

## Completed

1. **Deduplicate `Article` into `shared/article.rs` (`cc243b0`)**
   - Extracted `Article` into `shared/article.rs`, included via `#[path = ...]` in `lib/src/lib.rs` and `frontend/src/results/article.rs` (keeping `From<lens::article::Article>` in `lib/` and UI helpers in `frontend/`).

2. **Usage Statistics Endpoint (`POST /api/usage_info/`, `de81a6b`)** *(part of `./countrycodes.md`)*
   - Added `postcard` (`use-std`) to root and `frontend` crates.
   - Switched `POST /api/usage_info/` and `frontend/src/usage/data.rs` to `postcard` (`BTreeMap<i32, BTreeMap<Option<CountryCode>, i64>>`).

3. **Main Snowball Search & Corpus Enrich Endpoints (`287e657`, `50c379e`)**
   - Backend (`src/common.rs`, `src/snowball.rs`, `src/corpus.rs`, `src/usage.rs`): refactored `handle_request` to return `Vec<Article>` (`articles.len()` replaces `"\"doi\":"` counting) and added `FormatQuery` / `serialized_response` (`postcard` default, `?format=json` override).
   - Frontend (`frontend/src/common.rs`, `frontend/src/results/mod.rs`, `frontend/src/seed_selection.rs`, `frontend/src/usage/data.rs`): added shared `decode_postcard_response` helper, switched `/api` and `/api/corpus/enrich/{hash}` to `postcard::from_bytes`, and eliminated the intermediate `serde_json::Value` DOM pass.
