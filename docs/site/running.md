# Running Vyne

**Vyne has no window yet.** What runs today is the server and a client that reads commands
as lines of text. It is useful for trying and testing the editor, not for daily work. Keep
copies of anything you edit with it. Unsaved changes to files are kept for
[recovery](editing.md#recovery).

The server describes what to show as a tree of parts, and sends a client only the kinds it
says it can draw. So far there is just the text window, which the command-line client draws
as lines of text.

## Building

```sh
cargo build --release -p vyne-cli
```

The program is `target/release/vyne`. It runs on macOS and Linux.

## Attaching

```sh
vyne attach notes.txt
```

This starts a server if none is running, makes a session and shows the file. Then type one
command per line:

| Line | Does |
|---|---|
| `key C-x C-s` | Presses [keys](keys.md), written as in Emacs |
| `text Hello` | Enters text |
| `run undo` | Runs a command by name |
| `open other.txt` | Shows another file |
| `show` | Prints the window, and any [prompt](prompts.md) or [search](search.md) below it |
| `resize 40`, `scroll -10` | Sets the window's height; scrolls. `scroll 0 32768` starts the window halfway down its first line, which this client says but cannot draw |
| `detach` | Leaves, keeping the session. So does the end of input |
| `end` | Ends the session |
| `help` | Lists these |

If a command takes too long, `key C-g` gives up on it.

## Coming back

When you leave, `vyne` prints your session's number. The server keeps its buffers, cursor
and undo history:

```sh
vyne attach --session 1
```

Attaching to a session that another client holds takes it over.

## The server

| Command | Does |
|---|---|
| `vyne server` | Runs the server in this terminal. Interrupting it leaves unsaved changes to [recovery](editing.md#recovery) |
| `vyne stop` | Stops the server. Refused while files have unsaved changes |
| `vyne stop --force` | Stops it. The unsaved changes remain only as recovery copies |

All three, and `attach`, take `--socket PATH`; the variable `VYNE_SOCKET` does the same. The
socket's directory must be yours alone, with mode 0700; `vyne` makes it if need be.
The socket's full path must be short, as the system requires: under about 100 bytes. A
longer one is refused, with `path must be shorter than SUN_LEN` or, from `attach`, with
`no server answered`.

Piped input is not held back for a save to finish: a script that ends just after
`C-x C-s` may leave before the file is written, and without hearing whether it was. The
server still writes it.

A server started by `attach` writes what goes wrong to a file beside its socket
(`server.log` for the default one), except the first time, before the directory exists.
