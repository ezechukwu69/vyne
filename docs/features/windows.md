# Windows and splits

For users, see [windows](../site/windows.md).

| Part | Where |
|---|---|
| The layout, splitting, closing and moving between windows | `vyne-core/src/editor/windows.rs` |
| The helpers and commands | `vyne-script/src/context.rs`, `helpers.rs`, `commands.scm` |
| The tree sent to clients | `vyne-server/src/view.rs` |
| Frames of several windows | `vyne-client/src/frame.rs` |
| Drawing them, and clicks and the wheel | `vyne-gui/src/app/panels.rs`, `app/text.rs` |

## In the core

A session has the window with the focus, `Session::window`, which is what commands act
on, the other windows beside it, and a `Layout`: a binary tree whose leaves are window
numbers and whose branches say whether the second part is below or to the right. Moving
the focus swaps a window with the focused one, so that code that acts on "the window"
needs no change. `in_window` does the same for the length of one operation, as following
a cursor after text was changed elsewhere does.

Whatever keeps something for every window visits them all: closing a buffer, rewriting
a buffer only Vyne writes in, appending to `*messages*`, resizing, and ending a session.
Hooks, searches, prompts and the documentation at the cursor concern the focused window
alone.

The server owns the sizes. `Event::Viewport` says how many lines of text a session's room
holds for one window, and they are shared down the tree: a part above another gives up one
line for its status line, and each part of a split gets its share, half unless a [display rule](display-rules.md)
said otherwise. A window shows one line at
least. `Event::Focus` and `Event::Scroll` name a window, for pointers. A focus change from
a client waits behind a running script, as keys do, because a script's outcome is applied
to the focused window.

## For scripts

A script asks with `Action::Window`, done after its edits and before anything it shows.
`use-other-window!` followed by `display-buffer` shows the buffer in another window:
see [display rules](display-rules.md#showing).

## On the wire

Several windows are a tree of [`split` nodes](protocol.md#elements) with two children
each. A client that does not declare the kind is sent the focused window alone.

A view of several windows has to fit one message. Past 1,001 lines in all, which only
windows side by side or a very tall client reach, each line is sent in a part as much
shorter than usual as there are more lines, and the windows share the limit on
selections.

## Drawing

`vyne-client` turns the tree into `Panes`. The window gives each part above another the
height of its lines and status lines, one line of text each, and the last part what is
left, so that the sizes agree with the server's. Only the focused window takes text input.

## Limits

- No resizing, balancing or minimum widths. The server knows no widths.
- No window numbers in Scheme, or restoring a layout.
- A prompt covers lines of the lowest windows without the server being told.
- A file asked for that is read slowly is shown in whichever window has the focus then.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/src/editor/windows.rs` | How lines are shared, and the tree |
| `vyne-server/tests/windows.rs` | Splits, focus, scrolling, killing a shown buffer, the one-window fallback and sixteen wide windows through a server |
| `vyne-script/tests/windows.rs` | Windows stay sound under random commands, resizes, clicks and kills; each returns to its own earlier buffer; moving back |
| `vyne-script/tests/guides.rs` | The command in the user guide |
| `vyne-client/tests/render.rs` | Another renderer draws two windows |
