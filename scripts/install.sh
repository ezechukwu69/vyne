#!/bin/sh
# Builds, installs, updates and removes Vyne on this machine. `scripts/install.sh --help`
# says how. Nothing is written outside the places below; see docs/packaging.md.
set -eu
cd "$(dirname "$0")/.."

usage() {
	cat <<'EOF'
usage: scripts/install.sh [COMMAND] [OPTIONS]

Commands:
  install      Build Vyne and install it (the default).
               macOS: Vyne.app into /Applications (~/Applications if that is not
               writable), and PREFIX/bin/vyne linked to the binary inside it.
               Linux: PREFIX/bin/vyne, the three .desktop entries and the icon
               (scripts/install-linux.sh).
  update       Pull this checkout's branch (fast-forward only, refused with local
               changes), then install.
  uninstall    Remove what install wrote: Vyne.app and PREFIX/bin/vyne on macOS;
               PREFIX/bin/vyne, the .desktop entries and the icon on Linux. Vyne's
               settings, state and notes are kept.
  help         Show this.

Options:
  --prefix DIR   Where bin/vyne goes, and on Linux the menu entries
                 (default ~/.local; also VYNE_PREFIX).
  --apps DIR     macOS: where Vyne.app goes (also VYNE_APPS).
  --bin PATH     Install a `vyne` already built instead of building one
                 (also VYNE_BIN).
  -h, --help     Show this.

After installing, `vyne --help` lists Vyne's own commands:
  vyne [FILE]          open the window          vyne tui [FILE]   open in this terminal
  vyne server | stop   run or stop the server   vyne attach       line-by-line client
  vyne mergetool | diffedit | askpass
  (The Board is off while it is reviewed: `cargo build --features board` brings it back.)
  vyne api | call      Scheme interface         vyne --version
EOF
}

die() {
	echo "install.sh: $*" >&2
	exit 2
}

command=install
case "${1:-}" in
install | update | uninstall)
	command=$1
	shift
	;;
help | -h | --help)
	usage
	exit 0
	;;
esac

while [ $# -gt 0 ]; do
	case "$1" in
	--prefix) [ $# -ge 2 ] || die "--prefix needs a directory"; VYNE_PREFIX=$2; shift 2 ;;
	--prefix=*) VYNE_PREFIX=${1#*=}; shift ;;
	--apps) [ $# -ge 2 ] || die "--apps needs a directory"; VYNE_APPS=$2; shift 2 ;;
	--apps=*) VYNE_APPS=${1#*=}; shift ;;
	--bin) [ $# -ge 2 ] || die "--bin needs a path"; VYNE_BIN=$2; shift 2 ;;
	--bin=*) VYNE_BIN=${1#*=}; shift ;;
	-h | --help) usage; exit 0 ;;
	*) die "unknown argument: $1 (try --help)" ;;
	esac
done
export VYNE_BIN="${VYNE_BIN:-}"
[ -n "$VYNE_BIN" ] || unset VYNE_BIN

prefix="${VYNE_PREFIX:-$HOME/.local}"
system=$(uname)
case "$system" in
Darwin | Linux) ;;
*) echo "Vyne installs on macOS and Linux only so far" >&2; exit 1 ;;
esac

apps() {
	apps="${VYNE_APPS:-}"
	if [ -z "$apps" ]; then
		if [ -w /Applications ]; then apps=/Applications; else apps="$HOME/Applications"; fi
	fi
}

install_vyne() {
	if [ "$system" = Darwin ]; then
		scripts/package-macos.sh
		apps
		mkdir -p "$apps" "$prefix/bin"
		# A running copy keeps going; the new one is used from its next start.
		rm -rf "$apps/Vyne.app"
		cp -R dist/Vyne.app "$apps/Vyne.app"
		# One binary: the command line runs the one inside the app.
		ln -sf "$apps/Vyne.app/Contents/MacOS/vyne" "$prefix/bin/vyne"
		echo "installed $apps/Vyne.app and $prefix/bin/vyne"
	else
		scripts/install-linux.sh "$prefix"
	fi
	case ":$PATH:" in
	*":$prefix/bin:"*) ;;
	*) echo "note: $prefix/bin is not on your PATH; add it to run \`vyne\` from a shell" ;;
	esac
	echo "run \`vyne --help\` for its commands; \`vyne tui\` opens it in a terminal"
}

uninstall_vyne() {
	removed=
	if [ "$system" = Darwin ]; then
		apps
		if [ -d "$apps/Vyne.app" ]; then rm -rf "$apps/Vyne.app"; removed="$removed $apps/Vyne.app"; fi
		# The Board launcher older versions linked on their first run, only if it is our link.
		board="${VYNE_APPLICATIONS_DIR:-/Applications}/Vyne Board.app"
		if [ -L "$board" ]; then rm -f "$board"; removed="$removed $board"; fi
	else
		# vyne-board: written by older versions.
		for entry in vyne vyne-board vyne-url; do
			file="$prefix/share/applications/$entry.desktop"
			if [ -f "$file" ]; then rm -f "$file"; removed="$removed $file"; fi
		done
		icon="$prefix/share/icons/hicolor/scalable/apps/vyne.svg"
		if [ -f "$icon" ]; then rm -f "$icon"; removed="$removed $icon"; fi
		if command -v update-desktop-database >/dev/null; then update-desktop-database "$prefix/share/applications" || true; fi
	fi
	# The link or binary on the command line, whichever install put there.
	if [ -L "$prefix/bin/vyne" ] || [ -f "$prefix/bin/vyne" ]; then
		rm -f "$prefix/bin/vyne"
		removed="$removed $prefix/bin/vyne"
	fi
	if [ -z "$removed" ]; then
		echo "nothing to remove: Vyne is not installed under $prefix"
	else
		echo "removed:$removed"
		echo "kept: Vyne's settings, state and notes (~/.config/vyne, ~/.local/state/vyne)"
	fi
}

case "$command" in
install) install_vyne ;;
update)
	[ -z "$(git status --porcelain --untracked-files=no)" ] || die "this checkout has local changes; commit or set them aside first"
	git pull --ff-only
	install_vyne
	;;
uninstall) uninstall_vyne ;;
esac
