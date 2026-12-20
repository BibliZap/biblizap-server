#!/usr/bin/env bash
set -euo pipefail

BUILD_MODE="debug"
TRUNK_FLAGS=()
CARGO_FLAGS=()
TARGET=""

# Parse arguments
while [[ $# -gt 0 ]]; do
    case "$1" in
        --release)
            BUILD_MODE="release"
            TRUNK_FLAGS=(--release --cargo-profile wasm-release)
            CARGO_FLAGS+=(--release)
            shift
            ;;
        --target)
            if [[ $# -lt 2 || -z "$2" ]]; then
                echo "❌ --target requires a target triple" >&2
                exit 1
            fi
            TARGET="$2"
            CARGO_FLAGS+=(--target "$TARGET")
            shift 2
            ;;
        -h|--help)
            echo "Usage: ./build.sh [--release] [--target <triple>]"
            exit 0
            ;;
        *)
            echo "❌ Unknown option: $1" >&2
            echo "Usage: ./build.sh [--release] [--target <triple>]" >&2
            exit 1
            ;;
    esac
done

if [[ "$BUILD_MODE" == "release" ]]; then
    echo "🔧 Building in RELEASE mode"
else
    echo "🔧 Building in DEBUG mode (pass --release for optimized build)"
fi

if [[ -n "$TARGET" ]]; then
    echo "🎯 Target triple: $TARGET"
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
trunk build --dist "$STAGE_DIR" "${TRUNK_FLAGS[@]}"
popd > /dev/null

if [ ! -d frontend/dist ] || ! diff -qr "$STAGE_DIR" frontend/dist > /dev/null 2>&1; then
    echo "📄 Frontend assets changed, updating frontend/dist..."
    rm -rf frontend/dist
    mv "$STAGE_DIR" frontend/dist
else
    echo "⏭️  Frontend assets unchanged, keeping frontend/dist..."
fi

case "$TARGET" in
    "")
        ;;
    x86_64-unknown-linux-musl)
        if [[ -z "${CC_x86_64_unknown_linux_musl:-}" ]]; then
            if ! command -v musl-gcc >/dev/null 2>&1; then
                echo "❌ musl-gcc is required for $TARGET (install musl-tools)" >&2
                exit 1
            fi
            export CC_x86_64_unknown_linux_musl=musl-gcc
        fi
        CARGO_FLAGS+=(--bin biblizap-server)
        ;;
    x86_64-pc-windows-gnu)
        if [[ -z "${CC_x86_64_pc_windows_gnu:-}" ]]; then
            if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
                echo "❌ x86_64-w64-mingw32-gcc is required for $TARGET (install mingw-w64)" >&2
                exit 1
            fi
            export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
        fi
        if [[ -z "${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-}" ]]; then
            export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
        fi
        CARGO_FLAGS+=(--bin biblizap-server)
        ;;
    *)
        CARGO_FLAGS+=(--bin biblizap-server)
        ;;
esac

# Build backend with cargo
echo "🛠️ Building Actix backend with Cargo..."
SQLX_OFFLINE=true cargo build "${CARGO_FLAGS[@]}"

echo "✅ Build (${BUILD_MODE}${TARGET:+ / $TARGET}) completed successfully!"
