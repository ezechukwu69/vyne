#!/bin/sh
# Installs the `vyne` binary, its three .desktop entries and the icon, so Vyne is in the application menu.
#   scripts/install-linux.sh [PREFIX]    default PREFIX is ~/.local; VYNE_BIN=path skips the build
# Building needs the system libraries GPUI uses on Linux: see docs/packaging.md.
set -eu
cd "$(dirname "$0")/.."
case "${1:-}" in
-h | --help)
	echo "usage: scripts/install-linux.sh [PREFIX]   (default ~/.local; VYNE_BIN=path skips the build)"
	echo "scripts/install.sh --help has install, update and uninstall"
	exit 0
	;;
esac
prefix="${1:-$HOME/.local}"

if [ -z "${VYNE_BIN:-}" ]; then
	cargo build --release --locked -p vyne-cli
	VYNE_BIN=target/release/vyne
fi
install -d "$prefix/bin" "$prefix/share/applications" "$prefix/share/icons/hicolor/scalable/apps"
install -m755 "$VYNE_BIN" "$prefix/bin/vyne"
install -m644 packaging/vyne.svg "$prefix/share/icons/hicolor/scalable/apps/vyne.svg"
# Absolute Exec, so the entry works when the menu's PATH lacks $prefix/bin.
# vyne-board.desktop opens the board; vyne-url.desktop is the vyne:// scheme handler.
# The Board entry is off pending review: VYNE_BOARD=1 installs it too.
for entry in vyne ${VYNE_BOARD:+vyne-board} vyne-url; do
	sed "s|^Exec=vyne|Exec=$prefix/bin/vyne|" "packaging/$entry.desktop" >"$prefix/share/applications/$entry.desktop"
done
if command -v update-desktop-database >/dev/null; then update-desktop-database "$prefix/share/applications" || true; fi
# Makes it the default for vyne:// links; only the user's own association file changes.
if command -v xdg-mime >/dev/null && [ "$prefix" = "$HOME/.local" ]; then xdg-mime default vyne-url.desktop x-scheme-handler/vyne || true; fi
echo "installed to $prefix"
