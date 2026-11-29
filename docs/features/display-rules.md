# Display rules

For users, see [where buffers open](../site/display-rules.md).

| Part | Where |
|---|---|
| Rules, matching and choosing a window | `vyne-core/src/editor/display.rs` |
| Shares, quitting and closing made windows | `vyne-core/src/editor/windows.rs` |
| The Scheme API | `vyne-script/src/prelude.scm`, `runtime.rs` |
| The share of a split | `vyne-protocol`, `vyne-server/src/view.rs`, `vyne-client`, `vyne-gui` |

## Rules are data

The core shows some buffers by itself: a file that has been read, what fills a window
after a kill, and the buffer `write-file` asks about. It must not wait for a script to do
so (decision 0009), so a script declares each rule once, as `Event::DeclareRules`, and
the core keeps them. This is how modes are declared too.

A rule matching by a procedure is the exception. The core knows only its name.
`display-buffer` asks every such procedure about the buffer and sends the names that
matched with the command's outcome, as `Action::Matched`. A showing that no script took
part in matches none of them.

## Showing

`Editor::display` takes the first matching rule and tries its places in order. A place
that cannot be had, because the window is too short, there are too many or the client
declared no `split` element (`Event::Drawing`), is passed over. The end of the list, or
`this-window`, shows the buffer in the focused window.

A command that calls `use-other-window!` and then shows or opens something does not split
first. The request is carried to the showing, which excludes the focused window and gives
the focus to the one it finds, so that a rule is followed and only one window is made.
For a file still to be read, the session remembers the request until it arrives.

A showing made for a [task](tasks.md) never takes the focus: `this-window` is not tried,
`other-window` is tried after the rule's places, and where no window is to be had the
buffer is left unshown and a message names it.

## Closing

A window made by a rule records the buffer it was made for and the window that had the
focus. `quit-window!` closes it if it still shows that buffer; otherwise it shows the
window's earlier buffer. Killing the buffer closes it too.

## On the wire

A `split` node has the attribute `share`, the percent of the room for its second child.
A client that ignores it draws equal halves while the server counts lines for the share,
so a client that draws splits should honor it.

## Limits

- No panels at an edge of the frame.
- The widths of windows are not known to the server, so no rule can refuse to split a
  narrow window.
