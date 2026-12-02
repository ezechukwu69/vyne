# Plugin surfaces

How a Scheme component becomes pixels or cells. What it does for the user is in
[the user page](../site/plugin-ui.md); the plan is [m20-plugin-ui-plan.md](../m20-plugin-ui-plan.md).
Which built-in screens use it and which do not: [the M28 inventory](ui-inventory.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-script/src/ui.scm` | `define-component`, `ui-open!`, `ui-set-state!`, and the element constructors |
| `vyne-script/src/ui.rs` | Reads the tree and state Scheme made into core types |
| `vyne-core/src/ui.rs`, `editor/surfaces.rs` | `UiNode`, limits, `Surfaces`; a surface is held by a buffer of no text |
| `vyne-server/src/surfaces.rs` | Converts to protocol `Node`, sends `Surface` before the view that names it, `Dropped` after |
| `vyne-client/src/surface.rs` | Layout in cells (once, for both clients) |
| `vyne-client/src/canvas.rs` | Canvas model, braille rasteriser, Kitty bitmap |
| `vyne-tui/src/draw.rs`, `canvas.rs` | Paints placed boxes; pictures go after the cell diff |
| `vyne-client/src/image.rs`, `vyne-tui/src/canvas.rs::paint_picture` | The `image` element: see [pictures](images.md) |
| `vyne-gui/src/app/surface.rs` | Paints placed boxes, and a canvas with GPUI paths and quads |

## Flow

A command calls `ui-open!`: Scheme renders the component, `Action::Ui` reaches the core,
which checks the limits (5,000 elements, 16 deep, 256 KiB of text, 1 MiB of state, 64
surfaces) and opens a buffer for it. A surface's revision changes only when its tree does.
Clients say they draw surfaces with `versions: surface 1`; to the others the window shows
the buffer's ordinary (empty) text.

## Layout

`surface::layout(root, columns, rows, measure)` gives `Placed` boxes in cells, so both
clients agree on what goes where. Text is measured through a function the client passes,
as the client has no width table. Unknown kinds draw as `[kind]`.

## Limits of what is built

A render runs in the command that opens or sets state, and an event's command runs as a
command, not beside typing. The terminal paths are tested against a real server; the window
and Kitty output have not been seen in a real window or terminal. Not built: mouse clicks on
rows, controls and `above` rows, a right-click context menu, `decorate-hover!` and decorations that move with edits. Images are in [pictures](images.md).

## Lists, trees and keys (U5)

A `list` or `tree` element (`ui-list`, `ui-tree`) names a **model**: rows that Rust keeps,
filled from Scheme with `ui-model-set!`, `ui-model-add!` and `ui-model-remove!` (rows are
`key parent text icon children face`, at most 50,000 a batch and 1,000,000 a model). The
server sends a client the 500 rows around the cursor (`ModelPage`), and the client's layout
shows as many as the box has rows (`vyne_client::surface::visible`), keeping the cursor in view.

Every element gets an `id` attribute when a tree is stored. The cursor, the open nodes
and the element with the keyboard live in Rust, per surface, not in the plugin's state.

Keys that a window showing a surface takes before its keymap (so `C-x`, `M-x` and `C-g`
still work as in any window): `TAB` next element, `M-TAB` previous, `C-n`/`C-p`/arrows move,
`C-v`/`M-v`/PageDown/PageUp page, `M-<`/`M->`/Home/End the ends, `RET` activates, `SPC`
opens or closes a node, `C-f`/right opens, `C-b`/left closes.

An event runs, in this order: the command named by the element's `on-<event>` attribute
(given the surface name, the row key and the event by `command-data`); otherwise, for
`activate`, `expand`, `collapse` and `toggle`, the component's handler through the command
`ui-event`, whose result becomes the new state. `select` (a cursor move) runs only an
`on-select` command, since it is too frequent for a handler.

Client side: a click sends `Request::Ui` (`activate` or `select` with the row key as value).

## Tables, progress and timers (U7)

A table is a list whose rows have more cells: `ui-table` takes the names of the columns,
and `ui-table-row` makes a row of a key and its cells. The server sorts (`s` cycles the
columns, numbers by value, and then backwards by the first) and filters
(`ui-model-filter!`) in Rust, over every row, and sends the page around the cursor with the
column sorted by. Clients cut each cell to its column (`vyne_client::surface::widths`,
`line`, `header`). `ui-progress` is drawn as text with the percentage, so it does not
rest on colour. `ui-every!` fires an event for the handler every n seconds (at least one)
while a window shows the surface: the server's loop wakes for it (`Editor::surface_due`,
`Event::SurfaceTick`). `ui-task!` is `start-task!` for a surface and is cancelled when it
closes. Checked in tests only: no real window or terminal showed a table.

## Decorations, clickable status items and the context menu (U8)

`crates/vyne-core/src/decorate.rs` keeps what plugins draw on text without changing it, by
buffer, owner and key: gutter marks, text at the end of a line, a row above one, and a face
over a stretch of bytes. `vyne-server/src/view.rs` merges them into `signs`, `notes` (with
`Note::above`) and `font_lock` when it builds a view; no script runs then. A status item
with an action carries `Segment::action` and a `label`; a click is `Request::Ui` with
`UiTarget::Segment`, which runs `status-item-run`. `status-items` and `context-menu` use the
completion interface, so nothing needs the mouse. Checked in tests only: no client sends the
segment click yet, and clients write an `above` row after the line's text.

## Controls and layouts (U9)

`ui-button`, `ui-toggle`, `ui-field` and `ui-choice` take keys in Rust
(`Surface::control`), tell the handler `activate`, `toggle`, `input`/`submit` and `choose`
with the value in `ui-event-value`, and are drawn as one line of text (`Paint::Control`,
the focused one reversed). `ui-selection` is a column of toggles. `ui-grid`, `ui-stack`,
`ui-scroll` and `ui-split` are laid out in `vyne_client::surface`, once for both clients.
Checked in tests only: nothing was typed in a real window or terminal.

## Limits that protect typing, and what is said (U10)

The command of a surface's event is stopped with `C-g`'s mechanism after
`EVENT_LIMIT` (two seconds, `editor/surfaces.rs`); the server wakes for it as for timers.
A tree is refused unless everything that takes keys, and each drawing, has a `label`;
moving the focus puts the label, the kind and the setting in the message area
(`Surface::announcement`). The `ui-*` faces fall back to theme faces in
`vyne_client::look::Palette`. Checked in tests only.

## M28 additions: link, popup surface, clicks on segments

- `ui-link label target`: a control (`link` node) with the keyboard like a button. It is drawn
  `label →` in the link colour, and gives `activate` with the target as its value.
- `ui-popup! cx component name` and `ui-popup-close!`: a surface at the cursor, wire
  `Popup::surface` (serde default). The server names it with the view and sends it as for a window;
  a client that draws no surfaces gets no popup. The terminal draws it in a box of up to 60 by 12
  cells below the cursor or above it. The window draws it at the foot of the text, since the cursor
  is known only to the text as it paints (a choice, not seen in a real window). It never takes the
  keyboard. One at a time.
- `ui-model-cursor` and `ui-model-view!` read and set a model's cursor row and open nodes.
- A click on a status line, tab line or workspace bar segment that has an action sends
  `Request::Ui` with `UiTarget::Segment` (`Event::Segment` in the client); both clients do it.
  Nothing here was seen in a real window or terminal.
