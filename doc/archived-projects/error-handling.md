# Archived Project: Per-Endpoint API Error Handling & Boundary Logging

## Goal
Standardize error handling across all `biblizap-server` API endpoints using idiomatic Actix-web primitives (`Result<HttpResponse, BackendError>` + `impl ResponseError` + a single `middleware::from_fn` boundary): handlers propagate rich backend errors with `?`, `impl ResponseError` transforms `&BackendError` into a lightweight stripped public `*ApiError` via a single `From` conversion before sending HTTP responses, Actix keeps the rich `BackendError` attached in `HttpResponse` via `from_error`, and the middleware logs full details to `tracing` and `bbz_events` in one place.

## Completed

1. **Shared Error Utilities & Fallible Serialization (`aba520e`)**
   - Removed unused legacy `src/pubmed.rs`.
   - Added `SerializationError` (`impl ResponseError`), `text_error_response` (initially alongside `sanitized_error_response`), and shared `biblizap_rs::Error` helpers in `src/error.rs`.
   - Switched `src/common.rs::serialized_response` to `Result<HttpResponse, SerializationError>` using `?`.

2. **Per-Endpoint Error Types & `?` Propagation (`6cb70d6`)**
   - Added `SnowballError` (`src/snowball.rs`), expanded `CorpusError` + deduplicated hex/DB lookup (`src/corpus.rs`), and added `UsageError` (`src/usage.rs`), removing `main.rs::Error`.
   - Converted all API handlers to `Result<HttpResponse, EndpointError>` using `?`.

3. **Explicit `BackendError -> *ApiError` Public/Private Split (`60dd703`)**
   - Separated rich internal backend errors (`SnowballError`, `CorpusError`, `UsageError`, `biblizap_rs::Error`) from closed, client-safe HTTP enums (`SnowballApiError`, `CorpusApiError`, `UsageApiError`, `BiblizapApiError`) via `From<&BackendError>`, removing `sanitized_error_response`.
   - Kept `Result<HttpResponse, BackendError>` as the handler return type so Actix preserves the rich `BackendError` in `res.response().error()` while `impl ResponseError` serializes only `*ApiError` to HTTP clients.

4. **`tracing` & `middleware::from_fn` API Boundary (`f0e8ef7`)**
   - Replaced `env_logger` and `log` across `src/` (including `biblizap-openalex`) with `tracing` and `tracing-subscriber` (`env-filter` + `tracing-log` bridge), keeping client IP addresses out of all logs and persisted events.
   - Grouped `/api`, `/api/corpus/download/{hash_hex}`, `/api/corpus/upload`, `/api/corpus/enrich/{hash_hex}`, and `/api/usage_info/` under `web::scope("/api")` wrapped by `tracking::api_boundary` (`actix_web::middleware::from_fn`), with `extract_error_info` + `record_api_error`.
   - Generalized `tracking::log_search_error` into endpoint-aware `api_error` persistence in `bbz_events` (`status`, optional `RequestInputs` from request extensions, `error`, `country_code = NULL`) and split tracking tests into `src/tracking/test.rs`.
