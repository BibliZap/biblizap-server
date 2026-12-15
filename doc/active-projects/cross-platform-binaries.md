# Active Project: Portable Cross-Platform Executables

## Priority
2 (After `migrations-and-ci.md`)

## Goal
Produce portable, self-contained `biblizap-server` executables targeting Linux (static binary that runs across distributions regardless of `glibc` version), Windows, and later macOS.

## Technical Context
- `biblizap-server` already uses pure-Rust TLS/HTTP/Postgres (`rustls` + `ring` via `reqwest`, pure-Rust `sqlx-postgres`) rather than `openssl-sys` (only the separate `monitor/` crate pulls `native-tls`/`openssl` via `lettre`).
- Frontend assets (`frontend/dist`), GeoIP data (`data/user-country.mmdb.zst`), and migrations (once Project 1 Step 1 is done) are all compiled directly into a single binary.
- Native C/assembly build dependencies in `biblizap-server` are `zstd-sys` and `ring`.

## Planned Steps

1. **Static Linux x86_64 Binary (`x86_64-unknown-linux-musl`)**
   - Verify compilation with `musl` / `cargo-zigbuild` (including `ring` and `zstd-sys`) and check runtime behavior/allocator performance under concurrency.
   - Make `build.sh` (or a sibling release script) able to target static Linux builds cleanly.

2. **Windows Support (`x86_64-pc-windows-gnu` / `msvc`)**
   - Add Windows-idiomatic config discovery (`%APPDATA%` / `USERPROFILE`) alongside existing Unix `/etc/biblizap` and XDG paths in `src/main.rs`.
   - Verify cross-compilation from Linux (`cargo-zigbuild` / `mingw-w64`) and document running `biblizap-server.exe` with PostgreSQL.

3. **macOS Support (`aarch64-apple-darwin` / `x86_64-apple-darwin`) — Later**
   - Evaluate CI runner build vs cross-compilation (`osxcross` / Apple SDK caveats for `ring` and `zstd-sys`) and add reproducible build instructions / release packaging.
