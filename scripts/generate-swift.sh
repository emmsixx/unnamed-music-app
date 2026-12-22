#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
app_bindings="$root/apps/ios/Generated"
out=${1:-"$app_bindings"}
target=${CARGO_TARGET_DIR:-"$root/target"}
unset CARGO_BUILD_TARGET
case "$(uname -s)" in
    Darwin) suffix=dylib ;;
    Linux) suffix=so ;;
    *) echo "Run the Swift binding generator on macOS or Linux." >&2; exit 1 ;;
esac
# Generate metadata with the host toolchain. Never ship the CLI in the iOS library.
mkdir -p "$out"
features=bindgen
if [[ ${2:-} == --host-tests && ! "$out" -ef "$app_bindings" ]]; then
    features=bindgen,host-tests
elif (( $# > 1 )); then
    echo "Host tests require a separate binding directory." >&2
    exit 1
fi
versions=$(python3 scripts/build_version.py)
read -r release build <<< "$versions"
printf 'MARKETING_VERSION = %s\nCURRENT_PROJECT_VERSION = %s\n' "$release" "$build" > "$out/Version.xcconfig"
export MUSIC_BUILD_NUMBER="$build"
cargo build -p music-ffi --locked --features "$features" --lib --bin music-bindgen
"$target/debug/music-bindgen" generate "$target/debug/libmusic_ffi.$suffix" \
    --language swift --no-format --metadata-no-deps --out-dir "$out"
test -s "$out/music_ffi.swift"
test -s "$out/music_ffiFFI.h"
