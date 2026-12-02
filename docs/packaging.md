# Packaging

Vyne is one binary, `vyne`. Nothing is packaged beside it: no helper, no sidecar.

## macOS: `Vyne.app`

```sh
scripts/package-macos.sh        # builds target/release/vyne, then dist/Vyne.app
open dist/Vyne.app              # or copy it to /Applications
```

`VYNE_BIN=path scripts/package-macos.sh` uses a binary already built. The bundle holds
`Contents/MacOS/vyne`, `Contents/Info.plist` (from `packaging/Info.plist`, version from
`Cargo.toml`) and `Contents/Resources/Vyne.icns`, made from `packaging/vyne.png`. The icon
is a placeholder; `packaging/vyne.svg` is its source.

Signed ad hoc only, with no Developer ID and no notarisation: on another Mac, right-click
and Open once. Opened from the Dock, `vyne` runs with no subcommand and so opens the window.

## Linux

```sh
scripts/install-linux.sh [PREFIX]    # default ~/.local
```

Builds `vyne` and installs `bin/vyne`, `share/applications/vyne.desktop` (with an absolute
`Exec`) and `share/icons/hicolor/scalable/apps/vyne.svg`. `VYNE_BIN=path` skips the build.

Status: the window is **not built for Linux yet**. The GPUI and web view dependencies are
declared for macOS only (`crates/vyne-gui/Cargo.toml`), and `vyne` on Linux says the window
runs only on macOS and points to `vyne tui`. What the Linux build does contain is everything
else, which CI builds and tests on `ubuntu-latest`. So a menu entry opens `vyne`, which
today prints that message; it does not open a window.

To bring the window up on Linux (not done, and not possible to check from macOS):

- Declare `gpui` and `gpui_platform` for Linux too. GPUI on Linux uses Wayland or X11 and
  needs system packages (Debian names: `libxkbcommon-x11-dev libwayland-dev libxcb1-dev
  libvulkan-dev libasound2-dev libfontconfig-dev libssl-dev`; check against the pinned
  GPUI commit) and a Vulkan-capable GPU or software driver.
- `crates/vyne-gui/src/app` is written against macOS: the web view embedding
  (`WebViewExtMacOS`, decision 0005) has no Linux counterpart, so the browser is compiled
  out there, as M34 says, and the rest of `app` needs its macOS-only calls found by a Linux
  compile.
- Windows is later (M49).
