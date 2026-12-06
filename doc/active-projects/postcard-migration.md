# Active Project: Binary Wire Codec Migration (`postcard`)

## Goal
Migrate internal Rust-to-Rust endpoints between `biblizap-server` and `biblizap-frontend` from JSON to `postcard` for native Rust typing (`Option<CountryCode>`, integer map keys), lower WASM deserialization memory/CPU cost on large article sets, and smaller uncompressed payloads — while retaining opt-in JSON (`?format=json`) on API endpoints for scripting and debugging.

## Rationale & Guardrails
- **`postcard` over `bincode`:** `bincode` `1.x` is unmaintained (and only appears transitively via Yew's `gloo-worker`). `postcard` is actively maintained, `serde`-based, compact (`varint`-encoded), and `no_std`/WASM-friendly.
- **HTTP compression stays active:** `actix_web::middleware::Compress::default()` in `src/main.rs` (`zstd` / `brotli` / `gzip`) compresses binary `application/octet-stream` payloads just like JSON, compressing repeated strings (`title`, `summary`, country codes) on the wire.
- **Single source of truth before binary framing:** Because `postcard` is non-self-describing (matching fields strictly by declaration order rather than names), shared wire structs must live in `shared/` and be included via `#[path = ...]` so backend and frontend can never drift out of order.

## Completed

1. **Deduplicate `Article` into `shared/article.rs` (`cc243b0`)**
   - Extracted `Article` into `shared/article.rs`, included via `#[path = ...]` in `lib/src/lib.rs` and `frontend/src/results/article.rs` (keeping `From<lens::article::Article>` in `lib/` and UI helpers in `frontend/`).

2. **Usage Statistics Endpoint (`POST /api/usage_info/`, `de81a6b`)** *(part of `../archived-projects/countrycodes.md`)*
   - Added `postcard` (`use-std`) to root and `frontend` crates.
   - Switched `POST /api/usage_info/` and `frontend/src/usage/data.rs` to `postcard` (`BTreeMap<i32, BTreeMap<Option<CountryCode>, i64>>`).

## Remaining Steps

1. **Main Snowball Search & Corpus Enrich Endpoints (`POST /api`, `GET /api/corpus/enrich/{hash_hex}`)**
   - Refactor `src/snowball.rs::handle_request` to return `Vec<Article>` (counting results via `articles.len()` instead of scanning `"\"doi\":"`).
   - Return `postcard` by default from `POST /api` (`src/snowball.rs`) and `GET /api/corpus/enrich/{hash_hex}` (`src/corpus.rs`), adding a query parameter (`?format=json`) for scripting and manual inspection (`curl`).
   - Update `frontend/src/results/mod.rs` (also removing the intermediate `serde_json::Value` DOM pass) and `frontend/src/seed_selection.rs` to decode `postcard` directly.
