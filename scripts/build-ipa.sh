#!/usr/bin/env bash
# Produce an unsigned arm64 device package. Signing happens entirely in Feather.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
if [[ $(uname -s) != Darwin ]]; then
    echo "The unsigned device build needs macOS with full Xcode and the iPhoneOS SDK." >&2
    exit 1
fi
for tool in cargo rustup xcodebuild xcrun xcodegen cmake python3; do
    command -v "$tool" >/dev/null || { echo "Missing required tool $tool. See README.md." >&2; exit 1; }
done
xcrun --sdk iphoneos --show-sdk-path >/dev/null
ios="$root/apps/ios"
generated="$ios/Generated"
dist="$root/dist"
target=${CARGO_TARGET_DIR:-"$root/target"}
mkdir -p "$dist" "$generated" "$target"
target=$(cd "$target" && pwd)
export CARGO_TARGET_DIR="$target"
export CMAKE_POLICY_VERSION_MINIMUM=3.5
rustup target add aarch64-apple-ios
"$root/scripts/generate-swift.sh" "$generated"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
cargo build --release --locked --lib -p music-ffi --target aarch64-apple-ios
cp "$target/aarch64-apple-ios/release/libmusic_ffi.a" "$generated/libmusic_ffi.a"
xcrun --sdk macosx swift scripts/app-icon.swift "$generated/Assets.xcassets"
(cd "$ios" && xcodegen generate --spec project.yml)
derived="$target/xcode-device"
xcodebuild -project "$ios/Music.xcodeproj" -scheme Music -configuration Release \
    -sdk iphoneos -destination 'generic/platform=iOS' -derivedDataPath "$derived" \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY='' \
    "PRODUCT_BUNDLE_IDENTIFIER=${MUSIC_BUNDLE_ID:-app.unnamedmusic.player}" build

products="$derived/Build/Products/Release-iphoneos"
stage=$(mktemp -d "$target/unsigned-ipa.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/Music.app"
ditto --norsrc --noextattr --noqtn "$products/Music.app" "$app"
plutil -lint "$app/Info.plist"
xcrun lipo "$app/Music" -verify_arch arm64
if codesign -d "$app/Music" 2>/dev/null; then
    codesign --remove-signature "$app/Music"
fi
if codesign -d "$app/Music" 2>/dev/null; then
    echo "The device binary still has a signature. Packaging stopped." >&2
    exit 1
fi
python3 scripts/package-ipa.py "$app" "$dist/UnnamedMusic-unsigned.ipa"
if [[ -d "$products/Music.app.dSYM" ]]; then
    ditto -c -k --norsrc --keepParent "$products/Music.app.dSYM" "$dist/UnnamedMusic.dSYM.zip"
fi
echo "Ready for Feather at $dist/UnnamedMusic-unsigned.ipa"
