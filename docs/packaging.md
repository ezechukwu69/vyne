# Packaging

Vyne is one binary, `vyne`. Nothing is packaged beside it: no helper, no sidecar.

## Install in one step

```sh
scripts/install.sh              # or: scripts/install.sh install
scripts/install.sh update       # pull this checkout's branch, then install
scripts/install.sh uninstall    # remove what install wrote
scripts/install.sh --help       # the commands and options
```

| Option | Does |
|---|---|
| `--prefix DIR` | Where `bin/vyne` goes, and on Linux the menu entries (default `~/.local`; also `VYNE_PREFIX`) |
| `--apps DIR` | macOS: where `Vyne.app` goes (also `VYNE_APPS`) |
| `--bin PATH` | Install a `vyne` already built instead of building one (also `VYNE_BIN`) |

`update` refuses while the checkout has changes of its own, and only fast-forwards.
`uninstall` removes `Vyne.app` (and the Vyne Board link older versions made in `/Applications`)
on macOS, the `.desktop` entries (with the `vyne-board.desktop` older versions wrote) and the
icon on Linux, and `bin/vyne` on both; it keeps
Vyne's settings (`~/.config/vyne`), state (`~/.local/state/vyne`) and your notes. After
installing, `vyne --help` lists Vyne's own commands.

On macOS `install` builds `dist/Vyne.app` (below), copies it to `/Applications`, or to
`~/Applications` when `/Applications` is not writable, and links `~/.local/bin/vyne` to the
binary inside it, so `vyne tui`, `vyne mcp` and the rest run from a shell. On Linux it runs
`scripts/install-linux.sh ~/.local` (below). `VYNE_APPS` and `VYNE_PREFIX` move the two
places; `VYNE_BIN` uses a binary already built. It says so when the prefix's `bin` is not
on `PATH`. The `vyne://` scheme is declared by `Vyne.app`'s `Info.plist` on macOS and by
`vyne-url.desktop` on Linux.

## macOS: `Vyne.app`

```sh
scripts/package-macos.sh        # builds target/release/vyne, then dist/Vyne.app
open dist/Vyne.app              # or copy it to /Applications
```

`VYNE_BIN=path scripts/package-macos.sh` uses a binary already built. The bundle holds
`Contents/MacOS/vyne`, `Contents/Info.plist` (from `packaging/Info.plist`, version from
`Cargo.toml`) and `Contents/Resources/Vyne.icns`, made from `packaging/vyne.png`. The icon
is Vyne's mark, as the start screen has it; `packaging/vyne.svg` is its source, and
`rsvg-convert -w 1024 -h 1024 packaging/vyne.svg -o packaging/vyne.png` draws it anew.

`Vyne.app`'s `Info.plist` declares the `vyne://` scheme. (The `Vyne Board.app` stub it once
carried was removed on 2026-12-17, with the launcher entries.)

Signed ad hoc only, with no Developer ID and no notarisation: on another Mac, right-click
and Open once. Opened from the Dock, `vyne` runs with no subcommand and so opens the window.

## Links (M36)

The *Vyne Board* launcher entries and `vyne launchers`, which registered them on the first
run, were removed on 2026-12-17 at the owner's word. `scripts/install-linux.sh` writes
`vyne.desktop` and `vyne-url.desktop` (`Exec=vyne %u`, `MimeType=x-scheme-handler/vyne`,
hidden) and, for the default `~/.local` prefix, runs `xdg-mime default`.

`vyne vyne://board[/PROJECT[/CARD]]` is how a link arrives where it is an argument (Linux);
it means `vyne board --project PROJECT`, the card opening in the window (M39). On macOS the link
arrives as an event, which the window process (`vyne` or `vyne board`) takes through
GPUI's `on_open_urls` and asks the running window process for a Board window. Names are
used as written; `%` and control characters are refused. Not yet seen working in
Launch Services, and the Settings UI has no button for repair yet.

## Linux

```sh
scripts/install-linux.sh [PREFIX]    # default ~/.local
```

Builds `vyne` and installs `bin/vyne`, `share/applications/vyne.desktop` (with an absolute
`Exec`) and `share/icons/hicolor/scalable/apps/vyne.svg`. `VYNE_BIN=path` skips the build.

Status (M34, 2026-12-03): the window is built for Linux. `gpui_platform` is declared with
its `x11` and `wayland` features: without them GPUI on Linux starts headless and no window
appears. Building needs these Debian packages, which CI installs too:

```sh
sudo apt-get install libxkbcommon-x11-dev libxkbcommon-dev libwayland-dev libxcb1-dev \
  libx11-xcb-dev libvulkan-dev libasound2-dev libfontconfig-dev libfreetype-dev \
  libssl-dev libzstd-dev clang cmake pkg-config
```

Running needs a Vulkan driver (Mesa's `mesa-vulkan-drivers` for one with no GPU). What
differs from macOS:

- No web view: a `browser` element shows its address (`app/no_browser.rs`), and the
  window does not tell the server it can draw pages.
- No title-bar button placement, and no Needs You notifications.
- The default font is DejaVu Sans Mono, where macOS has Menlo.

Tried in a `rust:bookworm` container on arm64 (software Vulkan, no GPU):

- `vyne tui` and a terminal in it ran.
- Under Wayland (headless Sway), Vyne installed with this script and started from
  `vyne.desktop` by `gio launch`, as a menu starts it, drew its start screen, and
  `vyne board` opened the Board window beside it.
- Under X11 (Xvfb) the window opened and took its title but drew nothing, as a bare GPUI
  window there did not either: not checked on a real X11 desktop.

Windows is later (M49).
