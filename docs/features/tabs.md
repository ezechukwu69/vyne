# Tabs

How tab lines work inside Vyne. What they do for the user is in
[the user page](../site/tabs.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-core/src/editor/tabs.rs` | Each window's tabs, what commands and clicks do to them, and labels |
| `vyne-server/src/view.rs` | The tabs sent with a window |
| `vyne-client/src/frame.rs` | Which tabs there is room for |
| `vyne-gui/src/app/panels.rs` | Drawing and clicks |

## Keeping the list

A `Window` has `tabs`, the buffers on its line, and `preview`. Nothing that shows a
buffer knows of tabs: after each event `settle_tabs` adds what a window shows and drops
buffers that are gone, so that every way of showing one counts. A command that acts on
tabs settles them first, as what it showed itself may not be a tab yet.

A preview is asked for with `Action::Preview`, which travels with the file being opened
(`Session::preview`, then `previewing` once it is shown). Settling then puts the new tab
in the place of the window's earlier preview, unless that has unsaved changes. A buffer
opened without asking stops being a preview.

## Room

A tab line takes `TAB_ROWS` lines of a window, taken off in `arrange` for ordinary
windows, when the session's client draws tab lines and the `tab-line` setting is on.
`TextWindow.rows` is what is left for text. A change of setting or of what the client
draws arranges the windows again.

## Protocol

A client that names `tab-line` among its elements is sent `TextWindow.tabs`, each
`Tab { buffer, label, modified, preview, active }`, and no other client is. It asks with
`Request::Tab { window, buffer, close }`, which is taken in with the keys, in order, and
ignored if by then the window has no such tab.

Which tabs to draw is worked out by the client from the width in characters: all of
them, or a run that holds the one shown, as far to the left as that allows.
