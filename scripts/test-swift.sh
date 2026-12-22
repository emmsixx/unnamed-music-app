#!/usr/bin/env bash
# Run with a Swift host toolchain on Linux or macOS. No signing or simulator.
set -euo pipefail
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-"$PWD/target"}
work=$(mktemp -d "${TMPDIR:-/tmp}/music-swift.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
./scripts/generate-swift.sh "$work" --host-tests
lib=$(cd "$target/debug" && pwd)
flags=(-swift-version 5 -parse-as-library)
# Some Linux Swift distributions package Observation for the LLVM linker.
if [[ $(uname -s) == Linux ]] && command -v ld.lld >/dev/null; then
  flags+=(-use-ld=lld)
fi
swiftc "${flags[@]}" -I "$work" -I crates/ffi/include \
  -import-objc-header apps/ios/Music-Bridging-Header.h \
  "$work/music_ffi.swift" apps/ios/Music/MusicModel.swift apps/ios/Music/PlaybackPresentation.swift \
  apps/ios/Music/OutputController.swift \
  apps/ios/Tests/Snapshot.swift apps/ios/Tests/PlaybackChecks.swift apps/ios/Tests/SessionChecks.swift apps/ios/Tests/OutputChecks.swift \
  -L "$lib" -lmusic_ffi -Xlinker -rpath -Xlinker "$lib" -o "$work/playback-checks"
# The loader searches LD_LIBRARY_PATH before RUNPATH. A second checkout or
# target directory may still contain an older, incompatible snapshot layout.
if [[ $(uname -s) == Linux ]]; then
  export LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
python3 scripts/test_swift_session.py "$work/playback-checks" "$work/account"
