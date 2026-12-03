# 0030: The embedded terminal: Vyne owns the process, an emulator behind one trait owns the screen

Date: 2026-12-01. Status: **accepted for an optional feature (2026-12-02). The owner approved the spike and
chose the Ghostty emulator; it is built behind the cargo feature `ghostty`, off by default;
the built-in emulator remains the default.**

## Context

M22 runs shells and full-screen programs in a window. A program's output is untrusted
bytes; typing must never wait for it; a client that reattaches must see the same screen;
the workspace forbids `unsafe` outside crates that opt in (decision 0019 did so once).

## Decision, so far

1. **Vyne owns the process and its pseudoterminal.** The server opens the pseudoterminal
   with `rustix` (already locked, `pty` and `termios` features, no new crate and no
   `unsafe`) and starts the program through a one-line helper mode of the `vyne` binary
   that makes a session, takes the terminal as its controlling one and `exec`s. A pipe, as
   M7's processes have, cannot run a shell or a pager.
2. **The screen is Vyne's own model** (`vyne-core::terminal::Screen`: a grid of cells, a
   cursor, a title, scrollback), not any library's. An **`Emulator` trait** turns bytes
   into changes to it. Clients, the wire, tests and the scripts see only the model, so the
   library can be replaced without touching them.
3. **Emulators**: a small built-in one (text, the usual controls, cursor movement, erasing,
   colours) so that the whole path works and is tested without a library, and
   `libghostty-vt` behind a Cargo feature once approved (Option A below).
4. **Colours are theme faces.** The wire carries a colour as *default*, *palette index*
   or *RGB*; a client maps the 16 palette indices to the faces `term-black` ...
   `term-bright-white`, `term-foreground`, `term-background`, `term-cursor`, so a theme
   restyles a running terminal.
5. **A program cannot act on the editor.** Its output is only ever turned into screen
   changes, a title (control characters removed, length-capped) and *requests* that are
   dropped unless the user allowed them: no OSC 52 clipboard read (writes are a
   per-terminal setting, off), no answerbacks that echo text the program chose, no
   Scheme, no editor commands. The keys the user types go to the program; one
   *escape key*, `C-]` (the classic "back to the local side" key, no meaning to a
   terminal), makes the next key an editor command, and `C-] C-]` sends it on.
6. **Ports.** Output is scanned for `localhost`/`127.0.0.1`/`0.0.0.0`/`[::]` with a port,
   once per port per terminal; the editor asks "open in embedded browser / external
   browser / not at all" in a prompt that takes none of the keys being typed into the
   terminal (it has its own focus; the terminal keeps its input while it is shown).

## Approval needed from the owner: building `libghostty-vt` (as asked on 2026-12-01; the Toolchain, Library and Recommendation rows are corrected under "Spike result")

Nothing below has been added, installed or fetched.

| | |
|---|---|
| **Crates** | `libghostty-vt` 0.2.2 (safe API, MIT OR Apache-2.0) and `libghostty-vt-sys` 0.2.2 (FFI, same licence), repository `uzaaft/libghostty-rs` (MIT), commit `d3a306c` at the time of writing. Transitive: `bitflags` (already locked), `int-enum`; optional features (`png`, `log`, `tracing`, `allocator_api`) left off. MSRV 1.96; we have rustc 1.100. |
| **Library** | Ghostty `vt-1.0.2`, commit `573c4a21e02311ae87844af26b6a7a179f82858e` (pinned inside `build.rs`), MIT. C code built by Zig, linked **statically** (`libghostty-vt.a`); dependence on platform runtime libraries only. |
| **Toolchain** | **Zig 0.17.x** on `PATH` or `ZIG`. This machine has Zig **0.15.2** and **0.16.0** (mise); neither is 0.17, so either 0.17 is installed (`mise install zig@0.17`, about 100 MB, nothing system-wide), or the spike tries 0.16 and reports whether it builds. |
| **Network** | By default `build.rs` clones Ghostty and Zig fetches package dependencies **during the build**. The build supports `GHOSTTY_SOURCE_DIR` (a checked-out source) and `GHOSTTY_ZIG_SYSTEM_DIR` (pre-fetched Zig packages, passed as `zig build --system`). The no-network build therefore needs those two directories prepared once by the owner or with the owner's approval (a one-time fetch outside the build), then **vendored or cached in the repository's `third_party` with their hashes**. |
| **Build cost** | Not yet measured. Expected: a few minutes cold for Zig to compile the C library; none when unchanged. Debug profile builds `Debug`, release `ReleaseFast`; `LIBGHOSTTY_VT_SYS_CPU=baseline` is the default. |
| **`unsafe`** | None in Vyne's crates: the safe wrapper holds it. The wrapper is young (five releases since March 2026), pre-1.0 C API, so a wrapper crate of ours (`vyne-vt`) would hide it behind the `Emulator` trait and could be replaced. |
| **Licences** | MIT (Ghostty, bindings) / Apache-2.0 alternative. Compatible with AGPL-3.0-or-later (0006). Notice entry added to `docs/theme-notices.md`-style file on acceptance. |
| **If it fails** | Option B: the pure-Rust `vte` parser (MIT OR Apache-2.0, no dependencies, 1 crate) driving our own `Screen`, extended as needed; or `alacritty_terminal` (Apache-2.0, includes the grid and scrollback, depends on `vte` and a few others). Both keep the trait and everything built on it; only the emulator file changes. Option C: keep the built-in emulator (works for shells and simple programs, not for full-screen editors). |
| **Recommendation** | Approve the spike: install Zig 0.17 via mise, fetch Ghostty `vt-1.0.2` and its Zig packages once into `third_party/ghostty/` (hash-checked), build offline with `GHOSTTY_SOURCE_DIR`/`GHOSTTY_ZIG_SYSTEM_DIR`, on macOS here and on Linux in CI. If anything above is off, take Option B. |

## Consequences

- Everything but the emulator is built and tested without the library; the decision on
  the library changes one file and one Cargo feature.
- Vyne's models of the screen and its keys are the contract; Ghostty's richer features
  (Kitty graphics, shell integration marks) are added to the model only when used.

## Spike result (2026-12-02, macOS arm64, Zig 0.17.1, rustc 1.100)

`libghostty-vt` 0.2.2 built from Ghostty `vt-1.0.2` (573c4a2) and ran (`Terminal::new`,
`vt_write`) from a scratch crate outside the repository. **A rebuild from an empty Cargo
target directory with the network denied (`sandbox-exec ... (deny network*)`) passed, in
9 min 12 s** while other builds ran. Linux was not tried.

**Correction, same day, from building the real feature:** the spike above built Ghostty
`vt-1.0.2` (573c4a2) with Zig 0.17. That library is *not* the one the crate was written
for: `libghostty-vt-sys` 0.2.2 pins Ghostty `a887df42c56f` in its `build.rs`, which needs
**Zig 0.15.2**, and the safe wrapper calls functions the `vt-1.0.2` library lacks (it
returned `InvalidValue` for the reply callback, failed to link `Terminal::mode`, and
crashed with `SIGBUS` reading cells). The working pairing is the pinned commit with Zig
0.15.2 (mise has it). On macOS 26 Zig 0.15 cannot read the system SDK (every libSystem
symbol is "undefined"); an older SDK from the Command Line Tools (15.x) fixes it, given
to Zig through an `xcrun` shim that `scripts/ghostty.sh prepare` writes. `PATH` must still
put `/usr/bin` first (Homebrew's GNU `libtool` fails with `unrecognised option '-static'`).
Cargo does not rerun the library's build when the source directory changes: after
changing it, `cargo clean -p libghostty-vt-sys -p libghostty-vt`.

## What was built (2026-12-02)

- `vyne-server` has the optional feature `ghostty` (also on `vyne-cli`, `vyne-tui`,
  `vyne-gui`), pulling `libghostty-vt` `=0.2.2` only when asked for. Builds without it need
  no Zig and are unchanged.
- `crates/vyne-server/src/ghostty.rs` implements `Emulator`: after each write it copies the
  library's render state (cells, colours, attributes, cursor, title, scrollback count)
  into Vyne's `Screen`. The modes a program sets and its two queries (cursor position,
  device attributes) are read from its output by a small scanner of Vyne's own, and the
  answers are Vyne's fixed forms, the same as the built-in emulator's. The library's types cannot change threads, so the emulator is
  made and used on the terminal's reader thread, which publishes a copy of the screen.
- `scripts/ghostty.sh prepare` fetches the pinned Ghostty source and, by one build with
  the network, the Zig packages into `~/.cache/vyne-ghostty`; `eval "$(scripts/ghostty.sh env)"`
  sets `GHOSTTY_SOURCE_DIR`, `ZIG_GLOBAL_CACHE_DIR` and the `PATH` (shim, `/usr/bin`).
  Zig 0.15.x must be the `zig` found first.

Linux (2026-12-03, M34): in a `rust:bookworm` container on arm64 with Zig 0.15.2,
`scripts/ghostty.sh prepare` fetched and built once; then, with no network
(`docker run --network none`), `libghostty-vt-sys` was cleaned and rebuilt from the cache in
28 s. That is the offline rebuild for the pinned commit too. Ghostty's emulator test and
the terminal tests passed there, and a terminal in `vyne tui` ran a shell with colour.

Still open: CI (it builds without the `ghostty` feature); the library's own replies are not yet limited to the fixed forms
the built-in emulator uses (its answers to queries echo no program-chosen text, but this
has not been audited); wide characters are marked (tail cells are NUL) but not drawn
specially.
