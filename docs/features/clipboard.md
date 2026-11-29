# The system clipboard

The clipboard belongs to the machine the client runs on, so the server cannot reach it by
itself. A client that declares `clipboard` among its
[capabilities](protocol.md#a-connection) is asked to.

## What happens

- After a command kills or copies text, the server sends the latest kill as
  `SetClipboard`. Kills at several cursors are joined with a line break.
- A command said to read the clipboard (`command-reads-clipboard!`; `yank` is one) is held
  back while the server sends `ReadClipboard` with a number. The client answers with the
  `Clipboard` request. The text becomes the latest kill, unless it is that already, and the
  command runs. So `M-y` reaches what was killed before it.
- Keys pressed meanwhile wait, as they do behind a script. `C-g` gives up.
- A client that cannot read answers with no text. One that does not answer in a second is
  given up on, and a later answer is ignored. Either way the message area says so and the
  command yanks what was killed in the editor.
- The setting `clipboard`, `#t` unless changed, turns all of this off.

The server reads the clipboard only for such a command, never on its own.

## Limits

- At most 8 MiB goes either way. More that is killed stays in the editor, and says so.
- Only text.
- The graphical client has a clipboard. The command-line client declares none.
- A command run from Scheme with `run-command!`, or a script that reads the kill ring, sees
  the editor's kills and does not ask the clipboard.
- A server and client exchange this in tests. The window's calls to macOS have not been
  tried.

## Code

| File | What |
|---|---|
| `crates/vyne-core/src/editor/clipboard.rs` | Offering kills, holding a command back, taking the answer |
| `crates/vyne-server/src/server.rs` | Sending the messages, and giving up after a second |
| `crates/vyne-client/src/frontend.rs` | What a renderer is asked: `take_clipboard` |
| `crates/vyne-gui/src/app.rs` | The system's clipboard |

Tests: `crates/vyne-server/tests/clipboard.rs`.
