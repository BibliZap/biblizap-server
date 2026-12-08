# Active Project: Per-Endpoint API Error Handling & Boundary Logging

## Goal
Standardize error handling across all `biblizap-server` API endpoints using idiomatic Actix-web primitives (`Result<HttpResponse, EndpointError>` + `impl ResponseError` + a single `middleware::from_fn` boundary): each endpoint exposes its own focused error type (`SnowballError`, `CorpusError`, `UsageError`), handlers propagate errors with `?`, Actix attaches the error to `HttpResponse` via `from_error`, and the middleware handles structured `tracing` logs and `bbz_events` error recording in one place.

## Current Gaps
- `src/corpus.rs`: manual error `HttpResponse`s with no logging, plus duplicated hex-hash parsing between `download_corpus` and `enrich_corpus`.
- `src/main.rs` & `src/snowball.rs`: `Error` lives in `main.rs` without `ResponseError`, and `snowball.rs` is the only endpoint calling `tracking::log_search_error`.
- `src/tracking.rs`: `log_search_error` hardcodes `"/api"` and `"search_error"`, and server logging currently uses `env_logger`/`log` rather than `tracing`.

## Planned Steps

1. **Shared Error Utilities & Fallible Serialization (`src/error.rs`, `src/common.rs`)**
   - Remove unused legacy `src/pubmed.rs` (unwired in `src/main.rs`).
   - Add `SerializationError` (`impl ResponseError`), `sanitized_error_response`, and shared `biblizap_rs::Error` status/response helpers in `src/error.rs` (avoiding a monolithic `ApiError` enum).
   - Return `Result<HttpResponse, SerializationError>` from `common::serialized_response` so `postcard` and `serde_json` encoding errors propagate via `?`.

2. **Per-Endpoint Error Types & `?` Propagation Across Handlers**
   - **`SnowballError` (`src/snowball.rs`):** Move `main.rs::Error` to `SnowballError` implementing `ResponseError`, returning `Result<HttpResponse, SnowballError>` from `snowball_request` with `?` everywhere.
   - **`CorpusError` (`src/corpus.rs`):** Extend `CorpusError` with `InvalidHash`, `NotFound`, `Biblizap`, `Serialization` + `impl ResponseError`, deduplicate hex-hash decoding, and return `Result<HttpResponse, CorpusError>` from all corpus handlers.
   - **`UsageError` (`src/usage.rs`):** Introduce `UsageError` (`Database`, `Serialization`) implementing `ResponseError` and return `Result<HttpResponse, UsageError>` from `usage_info_request`.

3. **`tracing` & `middleware::from_fn` API Boundary (`src/main.rs`, `src/tracking.rs`)**
   - Switch server logging initialization in `src/main.rs` from `env_logger` to `tracing-subscriber` (preserving compatibility with `log` crates and ensuring client IP addresses are never traced or persisted).
   - Generalize `tracking::log_search_error` into endpoint-aware tracking so any `/api*` boundary error logs to `bbz_events` (avoiding `bbz_events` noise from unrouted bot `404` requests).
   - Add an `actix_web::middleware::from_fn` boundary on the `/api*` routes that measures timing, inspects `res.response().error()` (covering `SnowballError`, `CorpusError`, `UsageError`, and Actix extractor errors such as invalid `?format=...` queries, with optional `request_inputs` passed via `req.extensions_mut()`), emits `tracing` logs (`warn` on `4xx`, `error` on `5xx`), and records failures in `bbz_events`.
