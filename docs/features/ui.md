# Plugin surfaces

How a Scheme component becomes pixels or cells. What it does for the user is in
[the user page](../site/plugin-ui.md); the plan is [m20-plugin-ui-plan.md](../m20-plugin-ui-plan.md).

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

No focus, keys, models or events yet; every surface's owner is `user`. A render runs in
the command that opens or sets state. The terminal paths are tested against a real
server; the window and Kitty output have not been seen in a real window or terminal.
