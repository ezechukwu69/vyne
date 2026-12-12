# Display rules

For users, see [where buffers open](../site/display-rules.md).

| Part | Where |
|---|---|
| Rules, matching and choosing a window | `vyne-core/src/editor/display.rs` |
| Shares, panels, quitting and closing made windows | `vyne-core/src/editor/windows.rs` |
| Popups | `vyne-core/src/editor/popups.rs` |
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

`window-limit` and the first window are `window_for`'s concern, not `split_window`'s,
which also serves the user's own splits. Where `Showing::elsewhere` is not set, the first
window of the main tree is never taken over, and at the limit `Session::spare` gives a
window there is instead of making one. A rule that leaves the keyboard where it is should
end in a popup, or the buffer replaces what the focused window shows when no window can be
taken.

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
window's earlier buffer, and forgets the one quit, so that the next quit does not go back
to it. Killing the buffer closes it too.

## Panels

A session keeps its panels, one at most at each edge, apart from the tree of windows that
are split and closed (`Session::layout`, `panels`). `Session::layout()` puts them around
that tree when asked, in the order of `Edge`, so splitting and `delete-other-windows`
cannot move them. A panel is made only if every window keeps two lines. Anything that
works on the tree must allow for the focus being outside it: `next_main` gives the window
a showing or `use-other-window!` goes to from a panel.

## Popups

A session has one popup window at most (`Popups::up`), which shows the buffer popped up
last. `Popups::known` holds every buffer popped up with its place and size, in order, for
`next-popup`. An edge popup is put around the layout as a panel is; a floating one is not
in it (`Session::floating`) but is a window like the others, last in `Session::order`.

Popping a window out (`Editor::take_out`) moves the window itself from the tree or the
panels to `Popups::up`, so it is in one of the three at all times, and `Popups::homes`
remembers by its buffer where it was: a panel's edge and shares, or the division it
shared and the windows on the other side of it (`Spot`). `Editor::dock_popup` puts it
back and forgets the popup. `Popup::ruled` is the place a popup was asked for, so that
one since moved is brought back where it was moved to.

`Editor::show` puts the popup away before showing another buffer where the focus is in
it, so the window only ever shows its own buffer. Code that must change a popup's buffer
while it is up, as when that buffer is killed, uses `put`.

`C-g` is handled by the core: if a popup is up and `only_popup_to_quit` finds nothing
else to cancel, it puts the popup away and no command runs. A binding of `C-g` in a
user's keymap therefore does not run for that press.

## On the wire

A floating popup is a `float` node around the root: its first child is the layout and its
second the window, with `share` the percent of the lines. A server sends one only to a
client that declares `float`; for others the core pops up at the bottom.

A `split` node has the attribute `share`, the percent of the room for its second child,
and `fine-share`, the same in ten-thousandths, which a client goes by if it can.
A client that ignores it draws equal halves while the server counts lines for the share,
so a client that draws splits should honor it.

## Limits

- A size in lines or columns is worked out as the window is made (`Editor::size_made`,
  which resizes it as the commands do), and columns once more when the client first
  says what the window takes beside its text (`Window::awaited`). Later it is a share
  like any other.
- Panels and popups last as long as their session.
- The widths of windows are not known to the server, so no rule can refuse to split a
  narrow window.
