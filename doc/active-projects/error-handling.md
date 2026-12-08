# Active Project: Centralized API Error Handling & Boundary Logging

## Goal
Standardize error handling across all `biblizap-server` API endpoints using idiomatic Actix-web primitives (`Result<HttpResponse, ApiError>` + `impl ResponseError` + a single `middleware::from_fn` boundary): handlers propagate errors with `?`, Actix attaches `ApiError` to `HttpResponse` via `from_error`, and the middleware handles structured `tracing` logs and `bbz_events` error recording in one place.

## Current Gaps
- `src/pubmed.rs`: multiple manual `match` branches returning `HttpResponse` directly with zero logging, no `bbz_events` tracking, and no upstream status check (`error_for_status()`).
- `src/corpus.rs`: manual error `HttpResponse`s with no logging, plus duplicated hex-hash parsing between `download_corpus` and `enrich_corpus`.
- `src/main.rs` & `src/snowball.rs`: `Error` lives in `main.rs` without `ResponseError`, and `snowball.rs` is the only endpoint calling `tracking::log_search_error`.
- `src/common.rs::serialized_response`: returns `HttpResponse` directly (embedding a `500` inside `HttpResponse` on `postcard` failure), forcing `snowball.rs` and `usage.rs` to inspect `.status().is_success()` and log `bbz_events` success before serialization.
- `src/tracking.rs`: `log_search_error` hardcodes `"/api"` and `"search_error"`, and server logging currently uses `env_logger`/`log` rather than `tracing`.

## Planned Steps

1. **Unified `ApiError` (`impl ResponseError`) & Fallible Serialization (`src/error.rs`, `src/common.rs`)**
   - Introduce `ApiError` implementing `actix_web::ResponseError` (`status_code()` + `error_response()`) covering validation/client errors (`400`, `404`), upstream HTTP failures (`502`), and internal/database/serialization failures (`500`, keeping raw internal details in `ApiError` while keeping client `500` messages safe).
   - Change `serialized_response` to return `Result<HttpResponse, ApiError>` so both `postcard::to_stdvec` and `serde_json::to_vec` failures propagate via `?` instead of returning an opaque `500` `HttpResponse`.

2. **Return `Result<HttpResponse, ApiError>` with `?` Across Handlers**
   - Refactor `snowball.rs`, `corpus.rs`, `pubmed.rs`, and `usage.rs` handlers to return `Result<HttpResponse, ApiError>` (keeping internal helpers typed like `Result<Vec<Article>, ApiError>` / `Result<UsageByDay, ApiError>`), replacing manual `match` boilerplate with `?`.
   - Deduplicate hex-hash decoding in `src/corpus.rs` and check upstream PubMed HTTP statuses with `error_for_status()`.

3. **`tracing` & `middleware::from_fn` API Boundary (`src/main.rs`, `src/tracking.rs`)**
   - Switch server logging initialization in `src/main.rs` from `env_logger` to `tracing-subscriber` (preserving compatibility with `log` crates and ensuring client IP addresses are never traced or persisted).
   - Generalize `tracking::log_search_error` into endpoint-aware tracking so any `/api*` boundary error logs to `bbz_events` (avoiding `bbz_events` noise from unrouted bot `404` requests).
   - Add an `actix_web::middleware::from_fn` boundary on the `/api*` routes that measures timing, inspects `res.response().error()` (covering both handler `ApiError`s and Actix extractor errors such as invalid `?format=...` queries, with optional `request_inputs` passed via `req.extensions_mut()`), emits `tracing` logs (`warn` on `4xx`, `error` on `5xx`), and records failures in `bbz_events`.
