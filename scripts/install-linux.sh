#!/bin/sh
# Installs the `vyne` binary, vyne.desktop and the icon, so Vyne is in the application menu.
#   scripts/install-linux.sh [PREFIX]    default PREFIX is ~/.local; VYNE_BIN=path skips the build
# Building needs the system libraries GPUI uses on Linux: see docs/packaging.md.
set -eu
cd "$(dirname "$0")/.."
prefix="${1:-$HOME/.local}"

if [ -z "${VYNE_BIN:-}" ]; then
	cargo build --release --locked -p vyne-cli
	VYNE_BIN=target/release/vyne
fi
install -d "$prefix/bin" "$prefix/share/applications" "$prefix/share/icons/hicolor/scalable/apps"
install -m755 "$VYNE_BIN" "$prefix/bin/vyne"
install -m644 packaging/vyne.svg "$prefix/share/icons/hicolor/scalable/apps/vyne.svg"
# Absolute Exec, so the entry works when the menu's PATH lacks $prefix/bin.
sed "s|^Exec=vyne|Exec=$prefix/bin/vyne|" packaging/vyne.desktop >"$prefix/share/applications/vyne.desktop"
if command -v update-desktop-database >/dev/null; then update-desktop-database "$prefix/share/applications" || true; fi
echo "installed to $prefix"
