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
said otherwise. A share is counted in ten-thousandths (`WHOLE`), so that any number of
lines or columns can be said exactly. A window shows one line at
least. `Event::Focus` and `Event::Scroll` name a window, for pointers. A focus change from
a client waits behind a running script, as keys do, because a script's outcome is applied
to the focused window.

## For scripts

A script asks with `Action::Window`, done after its edits and before anything it shows.
`use-other-window!` followed by `display-buffer` shows the buffer in another window:
see [display rules](display-rules.md#showing).

A script is told of the windows as they were when its command began
(`ScriptCall::windows`). Resizing changes the share of the nearest division that runs the
way asked and has the window on one side; the lines a part has are summed from what its
windows show, so the server needs to know nothing more of the room.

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

## Dragging

A division is named by the first window of its second part, which no other division's
second part starts with. The window puts a strip over each division, and while the button
is held sends `Request::Divide` when the pointer asks for another share, worked out
from where things were when it was pressed (`Drag` in `app/panels.rs`). The server fits
the share to what leaves each part its lines (`Editor::divide_windows`); a division
beside a panel or popup becomes its size.

A floating popup has its own share of the width (`Popup::wide`) beside that of the
lines. Strips along its edges send `Request::Float`; it stays in the middle, so an edge
moves its size by twice what the pointer moves.

## Wrapping

The server wraps ([decision 0017](../decisions/0017-wrapping.md)). The graphical client
says how many columns each window has room for (`Request::Columns`), leaving one for a
cursor after a full row. `vyne-core/src/wrap.rs` parts a line into rows, and a window's
anchor then marks the start of a row instead of a line, so following the cursor, paging,
recentring and scrolling count rows from it. A view sends rows as `Line`s, those after a
line's first marked `continues`; font lock is still matched against whole lines.

Rows are worked out again for each key and view, for the lines in sight only, and
nothing is kept. In a release build on one Mac on 2026-11-29, parting a line once took
0.15 ms at 10 KB and 1.3 ms at 90 KB; a key parts the cursor's line several times, so a
line near the 100,000-byte limit adds several milliseconds to each. Keys as a whole were
not timed with wrapping on.

## Limits

- No minimum widths in columns: side by side, neither part gets less than a twentieth
  of the room. The graphical client says how wide the room is (`Request::Width`) and what each window
  takes beside its text, from which `Editor::set_width` works out the share.
- No restoring a layout.
- A prompt covers lines of the lowest windows without the server being told.
- A file asked for that is read slowly is shown in whichever window has the focus then.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/src/editor/windows.rs` | How lines are shared, and the tree |
| `vyne-core/src/wrap.rs` | Where rows end, and counting them across lines |
| `vyne-server/tests/windows.rs` | Splits, focus, scrolling, killing a shown buffer, the one-window fallback and sixteen wide windows through a server |
| `vyne-script/tests/windows.rs` | Windows stay sound under random commands, resizes, clicks and kills; each returns to its own earlier buffer; moving back |
| `vyne-script/tests/guides.rs` | The command in the user guide |
| `vyne-client/tests/render.rs` | Another renderer draws two windows |
