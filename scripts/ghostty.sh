#!/bin/sh
# Prepares what the `ghostty` cargo feature needs so that building it fetches nothing:
#   scripts/ghostty.sh prepare   fetch Ghostty's source (pinned) and its Zig packages, once
#   scripts/ghostty.sh env       print the variables to build with: eval "$(scripts/ghostty.sh env)"
# Needs git and Zig 0.15.2 as the `zig` on PATH (mise install zig@0.15.2): the Ghostty
# commit libghostty-vt-sys 0.2.2 pins is built by that Zig. Everything goes to
# ~/.cache/vyne-ghostty (VYNE_GHOSTTY_CACHE to move it).
set -eu

COMMIT=a887df42c56f6de86c0fe6da9c4eeca37931e083 # the commit libghostty-vt-sys 0.2.2 pins in its build.rs
ROOT="${VYNE_GHOSTTY_CACHE:-$HOME/.cache/vyne-ghostty}"
SDKS=/Library/Developer/CommandLineTools/SDKs

case "${1:-}" in
env)
	# /usr/bin first: Homebrew's GNU libtool shadows Apple's and breaks the static link.
	# The shim is for macOS 26: Zig 0.15 cannot read its SDK, so `xcrun` is made to name
	# an older one (prepare makes the shim when there is one).
	echo "export GHOSTTY_SOURCE_DIR='$ROOT/src' ZIG_GLOBAL_CACHE_DIR='$ROOT/zigcache' PATH='$ROOT/shim':/usr/bin:\$PATH"
	;;
prepare)
	case "$(zig version)" in 0.15.*) ;; *) echo "needs zig 0.15.x first on PATH, found $(zig version)" >&2; exit 1 ;; esac
	mkdir -p "$ROOT/zigcache" "$ROOT/shim"
	if [ "$(uname)" = Darwin ]; then
		old=$(ls -d "$SDKS"/MacOSX15*.sdk 2>/dev/null | sort | tail -n 1 || true)
		if [ -n "$old" ]; then
			printf '#!/bin/sh\ncase "$*" in *--show-sdk-path*) echo %s;; *) exec /usr/bin/xcrun "$@";; esac\n' "$old" >"$ROOT/shim/xcrun"
			chmod +x "$ROOT/shim/xcrun"
		fi
	fi
	if [ ! -d "$ROOT/src/.git" ]; then
		git init -q "$ROOT/src"
		git -C "$ROOT/src" remote add origin https://github.com/ghostty-org/ghostty.git
	fi
	git -C "$ROOT/src" fetch -q --depth 1 origin "$COMMIT"
	git -C "$ROOT/src" checkout -q --detach "$COMMIT"
	# The Zig packages are lazy: building the library fetches the few it needs (hash-checked
	# by Zig) into the cache, so build once here with the network; later builds are offline.
	eval "$("$0" env)"
	cargo build -p vyne-server --features ghostty
	echo "ready: eval \"\$(scripts/ghostty.sh env)\" then cargo build --features ghostty"
	;;
*)
	echo "usage: $0 prepare|env" >&2
	exit 2
	;;
esac
