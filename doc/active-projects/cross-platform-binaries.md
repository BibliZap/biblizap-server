# Active Project: Portable Cross-Platform Executables

## Priority
1 (Next — after archived `merge-cache-database.md`)

## Goal
Produce portable, self-contained `biblizap-server` executables targeting Linux (static binary that runs across distributions regardless of `glibc` version), Windows, and later macOS.

## Technical Context
- `biblizap-server` uses pure-Rust TLS/HTTP/Postgres (`rustls` + `aws-lc-rs` via `reqwest`, pure-Rust `sqlx-postgres`) rather than `openssl-sys` (only the separate `monitor/` crate pulls `native-tls`/`openssl` via `lettre`).
- Frontend assets (`frontend/dist`), GeoIP data (`data/user-country.mmdb.zst`), and migrations are compiled directly into a single binary.
- Native C/assembly build dependencies in `biblizap-server` are `zstd-sys`, `aws-lc-sys`, and `libsqlite3-sys`.
- On `linux-musl`, multi-threaded Actix Web workloads should use a scalable allocator (e.g., `mimalloc`) instead of musl's default allocator.

## Planned Steps

1. **Static Linux x86_64 Binary (`x86_64-unknown-linux-musl`) — Done**
   - Enabled `mimalloc` (`#[global_allocator]` under `cfg(target_env = "musl")`) in `Cargo.toml` / `src/main.rs`.
   - Verified static-pie compilation and tests with `musl-gcc` (`aws-lc-sys`, `zstd-sys`, `libsqlite3-sys`, `libmimalloc-sys`).
   - Added `--target <triple>` support to `build.sh` (`./build.sh --release --target x86_64-unknown-linux-musl`).

2. **Windows Support (`x86_64-pc-windows-gnu` / `msvc`) — Done**
   - Added Windows config discovery (`%PROGRAMDATA%`, `%APPDATA%`, `%USERPROFILE%\.config`, `.\biblizap.toml`) alongside Unix `/etc/biblizap` and XDG paths in `src/config.rs`, with unit tests covering both Unix and Windows path resolution.
   - Added `x86_64-pc-windows-gnu` (`mingw-w64`) support to `build.sh` and verified standalone `biblizap-server.exe` release build (links only stock Windows system/UCRT DLLs).

3. **macOS Support (`aarch64-apple-darwin` / `x86_64-apple-darwin`) — Later**
   - Evaluate CI runner build (`macos-latest`, noting GitLab SaaS free-tier runner constraints) vs cross-compilation (`osxcross` / Apple SDK caveats for `aws-lc-sys`, `zstd-sys`, `libsqlite3-sys`, and Apple system frameworks) and add reproducible build instructions / release packaging.
