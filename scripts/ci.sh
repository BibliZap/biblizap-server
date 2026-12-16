#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT_DIR"

export SQLX_OFFLINE=true

if ! command -v cargo-audit >/dev/null 2>&1; then
    echo "❌ cargo-audit is not installed. Please run: cargo install --locked cargo-audit" >&2
    exit 1
fi

echo "🔨 Running full build (frontend Trunk + backend Cargo)..."
./build.sh

echo "📎 Running Clippy on non-WASM workspace targets..."
cargo clippy --locked --workspace --exclude biblizap-frontend --all-targets -- -D warnings

echo "📎 Running Clippy on WASM frontend..."
cargo clippy --locked -p biblizap-frontend --target wasm32-unknown-unknown --all-targets -- -D warnings

echo "🧪 Running server tests (uses DATABASE_URL for #[sqlx::test])..."
cargo test --locked --bin biblizap-server

echo "🧪 Running frontend unit tests..."
cargo test --locked -p biblizap-frontend

echo "🧪 Running monitor unit tests..."
cargo test --locked -p biblizap-monitor

echo "🔒 Running cargo audit..."
cargo audit

echo "✅ All CI checks passed!"
