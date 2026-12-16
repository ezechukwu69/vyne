# The window

`vyne` with no subcommand shows Vyne in a window. It is a **basic** client, for seeing and trying what
the editor does: it is not ready for daily work, and the screens have not been approved
against the design yet. Keep copies of anything you edit with it. It runs on **macOS only**.

## Building and opening

```sh
cargo build --release -p vyne-cli
target/release/vyne notes.txt
```

The window is part of the one `vyne` program, behind the `gui` feature, which is on by
default. A second `vyne` while a window is open asks that window's process to open another
window, shows the file there and leaves. `cargo build --release -p vyne-cli --no-default-features`
builds without the window, for a machine that only runs the server or the other commands.

It needs Rust 1.100 or newer, and the first build fetches about 500 MB.

The first time, it writes a [starting init file](configuration.md#the-init-file) if you
have none.

This starts a server if none is running, makes a session and shows the file. The server is
the same one the [command-line client](running.md) uses, so both can be attached at once and
see the same buffers. It prints the session's number, with which you can come back to a server
that was [kept](running.md#coming-back):

```sh
target/release/vyne --session 1
```

| Option | Does |
|---|---|
| `--socket PATH` | Uses the server at this socket, as `VYNE_SOCKET` does |
| `--session NUMBER` | Takes up a session instead of making one |
| `--list-fonts` | Prints the fonts installed, for the [font settings](configuration.md#fonts) |
| `server` | Runs the server in this terminal, as `vyne server` does |
| `--help`, `--version` | Says what the options and the version are |

A server that is already running goes on running the version it was started from. After
building a new one, [stop it](running.md#the-server) to see the change.

## What it shows

- A title bar with the buffer's name. Drag it to move the window; double-click it as you
  would any window's.
- The buffer, with line numbers, the cursor's line, the cursor and selections. A window
  that does not have the keyboard shows the cursor hollow.
- Several [windows](windows.md) once you split it, each with its own status line and
  [tab line](tabs.md).
- A bar of [workspaces](workspaces.md) under the title bar, once there are two.
- The matches of a [search](search.md), and the search under the status line.
- A [status line](status-line.md) above each window, or under it in the classic style.
- A [prompt](prompts.md) such as `M-x`: how many choices there are, what is asked and what
  you typed, then the choices. Each has an icon for what it is (a command, folder, buffer,
  or a kind of file), its name and keys, and a description. What you typed is marked in each
  name. A narrow window leaves out descriptions.
- After a pause in a sequence such as `C-x`, [what can follow](which-key.md).
- The message area: messages, errors, the keys of a sequence not yet complete, and what is
  being waited for.

Colours, fonts and sizes are those of the [themes and settings](themes.md) in force; see
[configuring Vyne](configuration.md). The light or dark theme follows the system's
appearance.

A line too long for the window moves the text sideways to keep the cursor in sight.

## Keys

Keys are the editor's [usual ones](keys.md).

| On a Mac | Is |
|---|---|
| Control | `C-` |
| Option | `M-` |
| Command-V | Pastes the system's clipboard |
| `C-y` | [Yanks](killing.md#the-systems-clipboard) the system's clipboard, or the latest kill |
| Command-W, closing the window | Leaves from this window, as `C-x C-c` does |
| Command-Q | Leaves from every window |

`C-x C-c` also closes the window. The server quits with its last client; with unsaved
changes it [asks first](running.md#coming-back). Quitting from the Dock and logging out
do not ask: the changes are then kept as [recovery copies](editing.md#recovery). Set
[`keep-server-running`](running.md#coming-back) to keep the server, and stop a kept one
with `vyne stop`, or `cargo run -p vyne-cli -- stop`.

If `C-SPC` does nothing, macOS may be using it to switch input sources: turn that shortcut
off in System Settings, under Keyboard Shortcuts.

Clicking a choice in a [prompt](prompts.md) chooses it, as `RET` on it would. Clicking in a
[window](windows.md) gives it the keyboard. The mouse wheel and trackpad
scroll the window under the pointer, by whole lines. Drag the status line between two
[windows](windows.md) one above the other, or the line between two side by side, to
[move the division](windows.md#resizing-with-the-mouse).

## How the window looks

Put these in your [init file](configuration.md#the-init-file), or try them [while Vyne
runs](live.md). Except for the size, an open window changes at once.

```scheme
(set-setting! 'window-opacity 85)  ; percent, from 20 to 100
(set-setting! 'window-blur #t)     ; blur what shows through
(set-setting! 'title-bar #f)       ; no title bar, and no buttons
(set-setting! 'window-width 1200)  ; as a window opens, in pixels
(set-setting! 'window-height 800)
```

- **Opacity** is for the background behind the text. Status lines, menus and popups stay
  solid. The colour is the theme's `bg` face.
- **Without a title bar** the window cannot be dragged, and its close, minimise and zoom
  buttons are out of sight. `Command-Q` still quits, and your window manager can still
  move the window.
- **The size** is used when a window opens. A size below 300 by 200 is raised to it, and a
  width or height of 0 is the usual one, 900 by 600.

## Scrollbars, dividers and prompts

```scheme
(set-setting! 'scrollbar #t)           ; mark which lines of the buffer a window shows
(set-setting! 'prompt-position 'top)   ; prompts and their candidates above the windows
(set-setting! 'border-width 2)         ; the lines between side-by-side windows and panels
(set-face! 'border 'foreground "#ff8800")
```

- **The scrollbar** is a thin mark at a window's right edge, in the theme's `subtle`
  colour. It appears when the buffer has more lines than the window shows. It only shows
  where you are: it cannot be dragged or clicked.
- **A prompt** is below the windows unless `prompt-position` is `'top`. Menus and the keys
  that can follow a prefix stay below.
- **Dividers** are `border-width` pixels in the `border` face, and `0` draws none.
  Windows one above the other are parted by their status lines.

## Limits

- Clicking does not move the cursor.
- Option cannot type characters of its own, such as `@` on some layouts, because it is
  `M-`.
- Shift with Control or Option is ignored for letters: `C-S-f` is `C-f`.
- Function keys do nothing.
- The window has been tried by hand once and reported to work (2026-11-29), without a
  list of what was tried. Pasting, the wheel over each window, clicking a window or a
  choice, and input methods, such as for Japanese, are not known to have been tried. Some
  Option keys, such as `M-n`, are ones macOS uses to compose characters. In a prompt, an
  input method's own window appears by the text's cursor.
- Dragging a division between windows has been checked with simulated pointer events and
  drawn images only: not by hand, so not the pointer's shape over it either.
- Moving the window by its title bar, double-clicking it, where its buttons sit and the
  hollow cursor of a window without the keyboard, or of a split without it, have not been
  tried on a real window.
- Syntax is not coloured. Long lines run off the edge unless
  [wrapping](themes.md#long-lines) is on. [Help](help.md) breaks its text at 78
  characters.
- If the connection is lost, the window closes and the terminal says why.
