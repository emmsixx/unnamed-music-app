#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
out=${1:-"$root/apps/ios/Generated"}
target=${CARGO_TARGET_DIR:-"$root/target"}
unset CARGO_BUILD_TARGET
case "$(uname -s)" in
    Darwin) suffix=dylib ;;
    Linux) suffix=so ;;
    *) echo "Run the Swift binding generator on macOS or Linux." >&2; exit 1 ;;
esac
# Generate metadata with the host toolchain. Never ship the CLI in the iOS library.
mkdir -p "$out"
cargo build -p music-ffi --locked --features bindgen --lib --bin music-bindgen
"$target/debug/music-bindgen" generate "$target/debug/libmusic_ffi.$suffix" \
    --language swift --no-format --metadata-no-deps --out-dir "$out"
test -s "$out/music_ffi.swift"
test -s "$out/music_ffiFFI.h"
