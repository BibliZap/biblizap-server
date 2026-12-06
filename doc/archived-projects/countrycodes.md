# Archived Project: Country Provenance Analytics (`CountryCode`)

## Goal
Record approximate country provenance (`CountryCode`) for successful `/api` searches in `bbz_events` without ever storing client IP addresses, and display aggregate country usage statistics on `/usage`.

## Completed

1. **Infrastructure & Privacy Policy**
   - `deploy/biblizap.nginx.conf`: Nginx configured to skip `access_log` on `2xx`/`3xx` responses (`map $status $biblizap_log_error`), keeping IP logging only for `4xx`/`5xx` security/fail2ban monitoring, plus in-memory `limit_req_zone`.
   - `deploy/biblizap.fail2ban.conf`: `biblizap-limit-req` and `biblizap-botsearch` jails (`backend = auto`).
   - `frontend/src/legal.rs` (`087841e`): Updated Privacy Policy to document transient in-memory GeoIP resolution, `4xx`/`5xx` security logs, aggregate `/usage` analytics (GDPR Art. 6(1)(f)), and non-identifiability (GDPR Art. 11).

2. **Database & First-Class `CountryCode` Type (`6ded92f`)**
   - `migrations/004_country_code.sql`: Adds nullable `country_code VARCHAR(2)` (`CHECK (country_code IS NULL OR country_code ~ '^[A-Z0-9]{2}$')`) and partial index `idx_bbz_events_country_code` to `bbz_events`.
   - `shared/country_code.rs`: Stack-allocated 2-byte `#[repr(transparent)] pub struct CountryCode([u8; 2])` (`Copy`, `Eq`, `Hash`, `Ord`, `Display`, `FromStr`, `Serialize`/`Deserialize` as `"FR"`).
   - `src/geoip/country_code.rs`: Generic SQLx `Type<DB>`, `Encode<'q, DB>`, `Decode<'r, DB>` (for any `DB: sqlx::Database` supporting `str`/`&str`), plus `PgHasArrayType` and Postgres roundtrip test.
   - `src/tracking.rs`: `log_search_success` accepts `country_code: Option<CountryCode>` (passed via `country_code as _` in `sqlx::query!`, `.sqlx` metadata updated). `log_search_error` leaves `country_code` `NULL` because `4xx`/`5xx` requests log client IP in Nginx `biblizap_access.log`.

3. **Embedded GeoIP Database & Lookup (`a96b620`, `0956e7e`)**
   - `data/user-country.mmdb.zst` (~3.11 MiB): `zstd -19` compressed `sapics/ip-location-db` `user-country.mmdb` (PDDL-1.0 public domain, IPv4 + IPv6, GeoLite2-Country schema).
   - `src/geoip/lookup.rs`: Embeds MMDB via `include_bytes!`, initializes `LazyLock<maxminddb::Reader<Vec<u8>>>` (with exact `zstd` frame-size pre-allocation + `3x` fallback and `shrink_to_fit()`), and implements `lookup_country`.

4. **Client IP Extraction & Wiring (`bd42926`)**
   - `src/geoip/error.rs` & `src/geoip/request.rs`: Added `GeoIpError`, `extract_client_ip`, and `request_country` (trusting `X-Real-IP`, then rightmost `X-Forwarded-For`, only on loopback peer connections).
   - `src/main.rs`: Warms the embedded GeoIP reader at startup via `geoip::init()`.
   - `src/snowball.rs`: Resolves `country_code` transiently in `snowball_request` for `Ok` responses (logging warnings only on `Err`) and passes it to `tracking::log_search_success`.

5. **Backend Country Usage Endpoint (`de81a6b`)**
   - `src/usage.rs`: Updated `db_get_daily_usage` and `POST /api/usage_info/` to return `BTreeMap<i32, BTreeMap<Option<CountryCode>, i64>>` serialized via `postcard`, preserving `None` as unknown country; updated `.sqlx/` offline metadata and added Postgres aggregation tests.
   - `frontend/src/main.rs` & `frontend/src/usage/data.rs`: Imported `shared/country_code.rs` in frontend and switched `fetch_usage_data` / `UsageData` to decode `postcard` responses.

6. **Frontend `/usage` Country Breakdown (`48769e7`)**
   - `frontend/src/usage/countries.rs`, `frontend/src/usage/data.rs`, `frontend/src/usage/mod.rs`, `frontend/css/usage.css`: Added sorted ISO 3166-1 lookup, flag rendering, `build_country_breakdown`, and responsive `Geographic Breakdown` bar card (top 10 + `Show all`, `Unknown` row, synced with `TimeRange` and chart drag selections), plus moved the collapsible period table directly inside the chart card.
