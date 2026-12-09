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

# The Board is off pending review: VYNE_BOARD=1 (with a vyne built `--features board`) adds
# its stub.
board="$app/Contents/Library/Vyne Board.app"
if [ -n "${VYNE_BOARD:-}" ]; then
# Vyne Board.app: a stub that runs `vyne board`, so there is still one real binary. It is
# linked into /Applications by `vyne launchers` (first run), not by this script.
mkdir -p "$board/Contents/MacOS" "$board/Contents/Resources"
cp packaging/board-stub.sh "$board/Contents/MacOS/vyne-board"
chmod +x "$board/Contents/MacOS/vyne-board"
sed "s/@VERSION@/$version/g" packaging/Board-Info.plist >"$board/Contents/Info.plist"
cp "$app/Contents/Resources/Vyne.icns" "$board/Contents/Resources/Vyne.icns"
fi

# Inside out: the stub first, then the bundle that holds it.
if [ -n "${VYNE_BOARD:-}" ]; then codesign --force --sign - "$board"; fi
codesign --force --sign - "$app"
echo "built $app (version $version)"
