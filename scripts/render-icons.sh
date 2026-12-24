#!/usr/bin/env bash
# The desktop and iPhone designs have separate source vectors. Both use
# the checked-in output so release builds need no extra graphics tools.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

for tool in rsvg-convert icotool; do
    command -v "$tool" >/dev/null || { echo "Missing $tool (librsvg and icoutils)" >&2; exit 1; }
done

# Render each Windows shell size directly from the vector artwork.
frames=()
for size in 16 20 24 32 40 48 64 96 128 256; do
    rsvg-convert -w "$size" -h "$size" -o "$tmp/$size.png" apps/desktop/assets/icon.svg
    frames+=("--raw=$tmp/$size.png")
done
icotool --create --output="$tmp/icon.ico" "${frames[@]}"

# iOS supplies its own device mask. Render a square without an alpha channel.
sed 's/ clip-path="url(#tile)"//' assets/icon.svg |
    rsvg-convert -w 1024 -h 1024 -o "$tmp/AppIcon.png"
cp "$tmp/icon.ico" assets/icon.ico
cp "$tmp/AppIcon.png" apps/ios/Assets.xcassets/AppIcon.appiconset/AppIcon.png
