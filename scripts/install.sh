#!/bin/sh
# Builds and installs Vyne for this machine, in one step.
#   scripts/install.sh            macOS: Vyne.app into /Applications (~/Applications if that
#                                 is not writable) and `vyne` linked into ~/.local/bin;
#                                 Linux: scripts/install-linux.sh into ~/.local
#   VYNE_APPS=dir                 macOS: where Vyne.app goes
#   VYNE_PREFIX=dir               the prefix for bin/vyne (and, on Linux, the menu entries)
#   VYNE_BIN=path                 use a `vyne` already built instead of building one
# Nothing is written outside those places. The launcher entries (Vyne Board, the vyne://
# scheme) are registered by Vyne itself the first time the installed copy runs.
set -eu
cd "$(dirname "$0")/.."
prefix="${VYNE_PREFIX:-$HOME/.local}"

case "$(uname)" in
Darwin)
	scripts/package-macos.sh
	apps="${VYNE_APPS:-}"
	if [ -z "$apps" ]; then
		if [ -w /Applications ]; then apps=/Applications; else apps="$HOME/Applications"; fi
	fi
	mkdir -p "$apps" "$prefix/bin"
	# A running copy keeps going; the new one is used from its next start.
	rm -rf "$apps/Vyne.app"
	cp -R dist/Vyne.app "$apps/Vyne.app"
	# One binary: the command line runs the one inside the app.
	ln -sf "$apps/Vyne.app/Contents/MacOS/vyne" "$prefix/bin/vyne"
	echo "installed $apps/Vyne.app and $prefix/bin/vyne"
	;;
Linux)
	scripts/install-linux.sh "$prefix"
	;;
*)
	echo "Vyne installs on macOS and Linux only so far" >&2
	exit 1
	;;
esac

case ":$PATH:" in
*":$prefix/bin:"*) ;;
*) echo "note: $prefix/bin is not on your PATH; add it to run \`vyne\` from a shell" ;;
esac
