#!/bin/sh
# Builds dist/Vyne.app: the one `vyne` binary, an Info.plist and an icon. Nothing else.
#   scripts/package-macos.sh                 build `vyne` in release mode, then the bundle
#   VYNE_BIN=path scripts/package-macos.sh   use a binary already built
# Open it with `open dist/Vyne.app`; copy it to /Applications to install. The bundle is
# signed ad hoc only (no Developer ID), so another Mac needs right-click > Open once.
set -eu
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "Vyne.app is built on macOS" >&2; exit 1; }

if [ -z "${VYNE_BIN:-}" ]; then
	cargo build --release --locked -p vyne-cli
	VYNE_BIN=target/release/vyne
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

app=dist/Vyne.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$VYNE_BIN" "$app/Contents/MacOS/vyne"
sed "s/@VERSION@/$version/g" packaging/Info.plist >"$app/Contents/Info.plist"

# The icon: the 1024px PNG, scaled to the sizes an .icns holds.
set_dir=$(mktemp -d)/Vyne.iconset
mkdir -p "$set_dir"
for s in 16 32 128 256 512; do
	sips -z $s $s packaging/vyne.png --out "$set_dir/icon_${s}x${s}.png" >/dev/null
	sips -z $((s * 2)) $((s * 2)) packaging/vyne.png --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/Vyne.icns"

codesign --force --sign - "$app"
echo "built $app (version $version)"
