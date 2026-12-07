# Active Project: Centralized API Error Handling & Boundary Logging

## Goal
Standardize error handling across all `biblizap-server` API endpoints so business logic returns strongly typed `Result<T, ApiError>` via `?`, while a single API boundary layer handles HTTP status mapping, structured `tracing` logs, and `bbz_events` error recording.

## Current Gaps
- `src/pubmed.rs`: multiple manual `match` branches returning `HttpResponse` directly with zero logging, no `bbz_events` tracking, and no upstream status check (`error_for_status()`).
- `src/corpus.rs`: manual error `HttpResponse`s with no logging, plus duplicated hex-hash parsing between `download_corpus` and `enrich_corpus`.
- `src/main.rs` & `src/snowball.rs`: `Error` lives in `main.rs` without `ResponseError`, and `snowball.rs` is the only endpoint calling `tracking::log_search_error`.
- `src/common.rs::serialized_response`: returns `HttpResponse` directly (embedding a `500` inside `HttpResponse` on `postcard` failure), forcing `snowball.rs` and `usage.rs` to inspect `.status().is_success()` and log `bbz_events` success before serialization.
- `src/tracking.rs`: `log_search_error` hardcodes `"/api"` and `"search_error"`, and server logging currently uses `env_logger`/`log` rather than `tracing`.

## Planned Steps

1. **Unified `ApiError` & Fallible Serialization (`src/error.rs`, `src/common.rs`)**
   - Introduce a centralized `ApiError` enum covering validation/client errors (`400`, `404`), upstream HTTP failures (`502`), and internal/database/serialization failures (`500`).
   - Change `serialized_response` to return `Result<HttpResponse, ApiError>` so both `postcard::to_stdvec` and `serde_json::to_vec` failures propagate via `?` instead of returning an opaque `500` `HttpResponse`.

2. **Propagate `Result<T, ApiError>` with `?` Across Handlers**
   - Keep business functions (`snowball.rs`, `corpus.rs`, `pubmed.rs`, `usage.rs`) strongly typed (`Result<Vec<Article>, ApiError>`, `Result<UsageByDay, ApiError>`, `Result<String, ApiError>`, etc.) — never untyped `serde_json::Value`, which breaks `postcard` typing and adds allocation overhead.
   - Replace manual `match` boilerplate with `?`; deduplicate hex-hash decoding in `src/corpus.rs`; verify upstream PubMed responses with `error_for_status()`.

3. **`tracing` & Unified Boundary Tracking (`src/main.rs`, `src/tracking.rs`)**
   - Switch server logging initialization in `src/main.rs` from `env_logger` to `tracing-subscriber` (preserving compatibility with `log` crates and ensuring client IP addresses are never traced or persisted).
   - Generalize `tracking::log_search_error` to accept `endpoint` (or event metadata) so any `/api*` boundary failure records cleanly into `bbz_events` (while avoiding `bbz_events` noise from unrouted bot `404` requests).
   - Handle `Result<HttpResponse, ApiError>` at a single API boundary helper that emits `tracing` logs (`warn` for `4xx`, `error` for `5xx`), records in `bbz_events`, and maps `ApiError` to its HTTP status and body.
