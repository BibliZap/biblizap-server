#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT_DIR"

CARGO_VERSION=$(awk '
    /^\[package\]$/ { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && $1 == "version" && $2 == "=" {
        gsub(/"/, "", $3)
        print $3
        exit
    }
' Cargo.toml)

if [[ -z "$CARGO_VERSION" ]]; then
    echo "❌ Could not read [package].version from Cargo.toml" >&2
    exit 1
fi

TAG="${1:-v${CARGO_VERSION}}"
if [[ "$TAG" != "v${CARGO_VERSION}" ]]; then
    echo "❌ Release tag '$TAG' does not match Cargo.toml version '$CARGO_VERSION' (expected 'v${CARGO_VERSION}')" >&2
    exit 1
fi

for cmd in trunk musl-gcc x86_64-w64-mingw32-gcc tar zip sha256sum; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "❌ Missing required tool: $cmd" >&2
        exit 1
    fi
done

CHANGELOG_FILE="$ROOT_DIR/CHANGELOG.md"
NOTES_FILE="$ROOT_DIR/target/RELEASE_NOTES.md"

if [[ ! -f "$CHANGELOG_FILE" ]]; then
    echo "❌ Missing $CHANGELOG_FILE" >&2
    exit 1
fi

mkdir -p "$ROOT_DIR/target"
awk -v ver="$CARGO_VERSION" '
    BEGIN { prefix = "## [" ver "]" }
    index($0, prefix) == 1 {
        rest = substr($0, length(prefix) + 1)
        if (rest == "" || rest ~ /^[[:space:]-]/) {
            found = 1
            next
        }
    }
    found && /^## / { exit }
    found { lines[++n] = $0 }
    END {
        if (!found) exit 2
        start = 1
        while (start <= n && lines[start] ~ /^[[:space:]]*$/) start++
        end = n
        while (end >= start && lines[end] ~ /^[[:space:]]*$/) end--
        if (start > end) exit 3
        for (i = start; i <= end; i++) print lines[i]
    }
' "$CHANGELOG_FILE" > "$NOTES_FILE" || {
    rc=$?
    rm -f "$NOTES_FILE"
    if [[ "$rc" -eq 2 ]]; then
        echo "❌ Missing '## [${CARGO_VERSION}]' section in CHANGELOG.md" >&2
    elif [[ "$rc" -eq 3 ]]; then
        echo "❌ '## [${CARGO_VERSION}]' section in CHANGELOG.md is empty" >&2
    else
        echo "❌ Failed to extract release notes from CHANGELOG.md (exit $rc)" >&2
    fi
    exit 1
}
echo "📝 Extracted release notes for ${TAG} from CHANGELOG.md"

echo "📦 Packaging biblizap-server ${TAG}..."

./build.sh --release --target x86_64-unknown-linux-musl

LINUX_BIN="target/x86_64-unknown-linux-musl/release/biblizap-server"
ACTUAL_VERSION="$("$LINUX_BIN" --version)"
if [[ "$ACTUAL_VERSION" != "biblizap-server ${CARGO_VERSION}" ]]; then
    echo "❌ Unexpected Linux binary --version output: '$ACTUAL_VERSION' (expected 'biblizap-server ${CARGO_VERSION}')" >&2
    exit 1
fi
echo "✅ Linux musl smoke check passed: $ACTUAL_VERSION"

./build.sh --release --target x86_64-pc-windows-gnu
WIN_BIN="target/x86_64-pc-windows-gnu/release/biblizap-server.exe"

OUT_DIR="$ROOT_DIR/target/release-dist"
rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"

STAGE_DIR=$(mktemp -d "$ROOT_DIR/target/release-stage.XXXXXX")
trap 'rm -rf "$STAGE_DIR"' EXIT

LINUX_PKG="biblizap-server-${TAG}-x86_64-unknown-linux-musl"
mkdir -p "$STAGE_DIR/$LINUX_PKG"
cp "$LINUX_BIN" biblizap.example.toml README.md LICENSE "$STAGE_DIR/$LINUX_PKG/"
tar -C "$STAGE_DIR" -czf "$OUT_DIR/${LINUX_PKG}.tar.gz" "$LINUX_PKG"

WIN_PKG="biblizap-server-${TAG}-x86_64-pc-windows-gnu"
mkdir -p "$STAGE_DIR/$WIN_PKG"
cp "$WIN_BIN" biblizap.example.toml README.md LICENSE "$STAGE_DIR/$WIN_PKG/"
(cd "$STAGE_DIR" && zip -qr "$OUT_DIR/${WIN_PKG}.zip" "$WIN_PKG")

(cd "$OUT_DIR" && sha256sum "${LINUX_PKG}.tar.gz" "${WIN_PKG}.zip" > SHA256SUMS.txt)

echo "✅ Release artifacts written to $OUT_DIR:"
ls -lh "$OUT_DIR"
cat "$OUT_DIR/SHA256SUMS.txt"
