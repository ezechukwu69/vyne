# The window

`vyne-gui` shows Vyne in a window. It is a **basic** client, for seeing and trying what
the editor does: it is not ready for daily work, and the screens have not been approved
against the design yet. Keep copies of anything you edit with it. It runs on **macOS only**.

## Building and opening

```sh
cargo build --release -p vyne-gui
target/release/vyne-gui notes.txt
```

It needs Rust 1.100 or newer, and the first build fetches about 500 MB.

The first time, it writes a [starting init file](configuration.md#the-init-file) if you
have none.

This starts a server if none is running, makes a session and shows the file. The server is
the same one the [command-line client](running.md) uses, so both can be attached at once and
see the same buffers. It prints the session's number, with which you can come back to a server
that was [kept](running.md#coming-back):

```sh
target/release/vyne-gui --session 1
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
- Several [windows](windows.md) once you split it, each with its own status line.
- The matches of a [search](search.md), and the search under the status line.
- A status line with the buffer's name, `●` if it has unsaved changes, the cursor's line
  and column, the number of selections if more than one, and the buffer's
  [modes](modes.md). This line is a stand-in until Vyne's status line is built.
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
| Command-Q, Command-W, closing the window | Leaves |

`C-x C-c` also closes the window. The server quits with its last client, keeping unsaved
changes as [recovery copies](editing.md#recovery); it does not ask first. Set
[`keep-server-running`](running.md#coming-back) to keep it, and stop a kept one with
`vyne stop`, or `cargo run -p vyne-cli -- stop`.

If `C-SPC` does nothing, macOS may be using it to switch input sources: turn that shortcut
off in System Settings, under Keyboard Shortcuts.

Clicking a choice in a [prompt](prompts.md) chooses it, as `RET` on it would. Clicking in a
[window](windows.md) gives it the keyboard. The mouse wheel and trackpad
scroll the window under the pointer, by whole lines.

## Limits

- No tabs or workspaces yet, and [windows](windows.md#limits) cannot be resized.
- Clicking does not move the cursor.
- Only pasting reaches the system's clipboard. Killing and yanking do not.
- Option cannot type characters of its own, such as `@` on some layouts, because it is
  `M-`.
- Shift with Control or Option is ignored for letters: `C-S-f` is `C-f`.
- Function keys do nothing.
- A physical keyboard, pasting, the wheel over each window, clicking a window or a
  choice, and input methods, such as for Japanese, have not yet been tried by hand, nor have `C-h` and the
  keys after it, [menus](menus.md), the [list of what follows a key](which-key.md), or
  Option keys such as `M-p` and `M-n`, some of which macOS uses to compose characters. In
  a prompt, an input method's own window appears by the text's cursor.
- Moving the window by its title bar, double-clicking it, where its buttons sit and the
  hollow cursor of a window without the keyboard, or of a split without it, have not been
  tried on a real window.
- Lines are not wrapped, and syntax is not coloured. [Help](help.md) breaks its text at
  78 characters, so a narrower window cuts it off.
- If the connection is lost, the window closes and the terminal says why.
