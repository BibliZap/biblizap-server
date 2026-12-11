# Active Project: Per-Endpoint API Error Handling & Boundary Logging

## Goal
Standardize error handling across all `biblizap-server` API endpoints using idiomatic Actix-web primitives (`Result<HttpResponse, BackendError>` + `impl ResponseError` + a single `middleware::from_fn` boundary): handlers propagate rich backend errors with `?`, `impl ResponseError` transforms `&BackendError` into a lightweight stripped public `*ApiError` via a single `From` conversion before sending HTTP responses, Actix keeps the rich `BackendError` attached in `HttpResponse` via `from_error`, and the middleware logs full details to `tracing` and `bbz_events` in one place.

## Completed

1. **Shared Error Utilities & Fallible Serialization (`aba520e`)**
   - Removed unused legacy `src/pubmed.rs`.
   - Added `SerializationError` (`impl ResponseError`), `sanitized_error_response`, and shared `biblizap_rs::Error` helpers in `src/error.rs`.
   - Switched `src/common.rs::serialized_response` to `Result<HttpResponse, SerializationError>` using `?`.

2. **Per-Endpoint Error Types & `?` Propagation (`6cb70d6`)**
   - Added `SnowballError` (`src/snowball.rs`), expanded `CorpusError` + deduplicated hex/DB lookup (`src/corpus.rs`), and added `UsageError` (`src/usage.rs`), removing `main.rs::Error`.
   - Converted all API handlers to `Result<HttpResponse, EndpointError>` using `?`, sanitizing `InvalidRequest` and `LensError` client outputs.

## Remaining Steps

1. **Explicit `BackendError -> *ApiError` Public/Private Split**
   - Separate rich internal backend errors (`SnowballError`, `CorpusError`, `UsageError`) from compact, closed public client error enums (`SnowballApiError`, `CorpusApiError`, `UsageApiError`) via a single `From<&BackendError>` conversion per endpoint, so internal details (`serde_json::Error`, `sqlx::Error`, `reqwest::Error`, upstream API statuses) cannot structurally cross into client HTTP responses.
   - Keep `Result<HttpResponse, BackendError>` as the handler return type so `impl ResponseError::error_response(&self)` converts to `*ApiError` for the client while Actix preserves the rich `BackendError` in `res.response().error()` for Step 2 below.

2. **`tracing` & `middleware::from_fn` API Boundary (`src/main.rs`, `src/tracking.rs`)**
   - Switch server logging initialization in `src/main.rs` from `env_logger` to `tracing-subscriber` (preserving compatibility with `log` crates and ensuring client IP addresses are never traced or persisted).
   - Generalize `tracking::log_search_error` into endpoint-aware tracking so any `/api*` boundary error logs to `bbz_events` (avoiding `bbz_events` noise from unrouted bot `404` requests).
   - Add an `actix_web::middleware::from_fn` boundary on the `/api*` routes that measures timing, inspects `res.response().error()` (covering `SnowballError`, `CorpusError`, `UsageError`, and Actix extractor errors such as invalid `?format=...` queries, with optional `request_inputs` passed via `req.extensions_mut()`), emits `tracing` logs (`warn` on `4xx`, `error` on `5xx`), and records failures in `bbz_events`.
