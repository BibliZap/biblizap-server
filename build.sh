#!/usr/bin/env bash
set -euo pipefail

BUILD_MODE=""
TRUNK_FLAGS=""
CARGO_FLAGS=""

# Parse arguments
if [[ "${1:-}" == "--release" ]]; then
    BUILD_MODE="release"
    TRUNK_FLAGS="--cargo-profile wasm-release"
    CARGO_FLAGS="--release"
    echo "🔧 Building in RELEASE mode"
else
    echo "🔧 Building in DEBUG mode (pass --release for optimized build)"
fi

# Check for Trunk
if ! command -v trunk &> /dev/null; then
    echo "❌ trunk is not installed. Please run: cargo install trunk"
    exit 1
fi

# Stage Trunk output so unchanged asset contents preserve frontend/dist mtimes for Cargo
ROOT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
cd "$ROOT_DIR"
mkdir -p target
STAGE_DIR=$(mktemp -d "$ROOT_DIR/target/trunk-stage.XXXXXX")
trap 'rm -rf "$STAGE_DIR"' EXIT

# Build frontend with trunk
echo "📦 Building Yew frontend with Trunk..."
pushd frontend > /dev/null
trunk build --dist "$STAGE_DIR" $TRUNK_FLAGS
popd > /dev/null

if [ ! -d frontend/dist ] || ! diff -qr "$STAGE_DIR" frontend/dist > /dev/null 2>&1; then
    echo "📄 Frontend assets changed, updating frontend/dist..."
    rm -rf frontend/dist
    mv "$STAGE_DIR" frontend/dist
else
    echo "⏭️  Frontend assets unchanged, keeping frontend/dist..."
fi

# Build backend with cargo
echo "🛠️ Building Actix backend with Cargo..."
SQLX_OFFLINE=true cargo build $CARGO_FLAGS

echo "✅ Build ($BUILD_MODE) completed successfully!"
