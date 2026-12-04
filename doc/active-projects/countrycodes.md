# Active Project: Country Provenance Analytics (`CountryCode`)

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
   - `src/geoip/lookup.rs`: Embeds MMDB via `include_bytes!`, initializes `LazyLock<maxminddb::Reader<Vec<u8>>>`, and implements `pub fn lookup_country(ip: IpAddr) -> Option<CountryCode>` (`ip.to_canonical()`, non-routable IPv4/IPv6 filter, `country.iso_code` fallback to `registered_country.iso_code`).

## Remaining Steps

1. **Client IP Extraction & Wiring (`src/geoip/` + `src/snowball.rs`)**
   - Add `extract_client_ip(req: &HttpRequest) -> Option<IpAddr>`:
     - Trust `X-Real-IP` first (since Nginx overwrites it with `$remote_addr`), or the **last** entry of `X-Forwarded-For` as fallback, **only** when `req.peer_addr()` is loopback (`127.0.0.1` / `::1` after `.to_canonical()`).
     - Ignore proxy headers when the TCP peer is not loopback; parse `IpAddr` (with `SocketAddr` fallback if a port is attached).
   - In `snowball_request`, pass `extract_client_ip(&req).and_then(geoip::lookup_country)` into `tracking::log_search_success` so `IpAddr` never leaves the handler frame, never hits logs, and never enters `tokio::spawn`.
   - Remove temporary `#[allow(dead_code)]` / `#[allow(unused_imports)]` in `src/geoip/lookup.rs` and `src/geoip/mod.rs`.
   - Optionally warm up the `LazyLock` reader at startup in `src/main.rs` (`geoip::init()`).

2. **Backend Country Usage Endpoint (`src/usage.rs` & `src/main.rs`)**
   - Add country usage aggregation query decoding `CountryCode` directly via `sqlx` (`WHERE event_type = 'search_success' AND country_code IS NOT NULL`), returning daily/bucketed aggregate counts without exposing raw `bbz_events`.
   - Run `cargo sqlx prepare` against a migrated Postgres DB to update `.sqlx/`.
   - Remember to apply `migrations/004_country_code.sql` on the production database (`sqlx migrate run` or `psql`) before deploying the new server binary.

3. **Frontend `/usage` Country Breakdown (`frontend/src/usage/`)**
   - Import `shared/country_code.rs` in `frontend/src/` (matching `shared/upload_limit.rs`).
   - Add a country breakdown card on `/usage` synced with `TimeRange` (`1W`–`ALL`) — either ranked horizontal bars or world SVG choropleth map + bar list.
