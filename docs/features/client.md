# The client, apart from drawing

`crates/vyne-client` is what every client that draws Vyne does, whatever draws it. The
[window](gui.md) is one renderer on it; the terminal client of the plan
(`vyne-tui`, [M13](../../PLAN.md#m13--terminal-ui)) is another. No renderer's types come into it.

A renderer only receives what to draw and reports what happens. Behaviour is in the
client, so that it stays the same when the renderer is changed.

## The seam

| Part | Is |
|---|---|
| `Event` | What happens: a message from the server, a key, text entered or being composed, a paste, scrolling over a window, choosing one, the number of lines that fit |
| `Frontend` | The client's state. `handle` takes an event and sends requests; `deadline` and `tick` are its only use of time; `frame` says what to draw |
| `Frame` | The [windows](windows.md) as `Panes`, each text with its gutter and status line; a prompt, menu, key hints and message area. Laid out in columns and rows |
| `Space` | The room a renderer has: columns, the columns its margins and icons take, rows for key hints |
| `Renderer` | `space`, `rows`, `notices` and `draw` |
| `drive` | The render loop for a renderer that puts frames on a screen itself |

The client starts no timer. Whatever runs it waits no longer than `deadline` says, then
calls `tick`: `drive` does so by waiting for events with a time limit, and the window with
a task of GPUI's.

GPUI draws by itself and asks for the window's contents when it wants them, so it has its
own loop: its `draw` returns elements, and `Renderer::Drawn` is what differs between the
two kinds. Each text area asks for `Frontend::text` of its window once it knows its own size.

## Parts

| File | Holds |
|---|---|
| `frontend.rs` | Events, what is sent for them, and the delays before key hints and before a command is said to be waited for |
| `frame.rs` | What to draw, and how much of each thing there is room for |
| `render.rs` | `Renderer` and `drive` |
| `connection.rs` | The threads that receive from and send to the server, and the capabilities declared |
| `model.rs` | The latest view, style, error and why the connection ended |
| `keys.rs` | A key press written as the protocol writes keys |
| `layout.rs` | A text window turned into rows: shown text, faces and cursors, by byte of the shown text, and which indent guide is that of the cursor's block |
| `look.rs` | The faces, fonts and sizes to draw with, from the style |
| `icons.rs` | The icons of candidates, as SVG, and which a candidate has |
| `menu.rs` | Where the input matches a candidate, what of a long input shows, and the columns of key hints |
| `status.rs` | The words of the status line, message area and prompt count |

## Adding a renderer

1. Implement `Renderer`. For a terminal, a column is a cell, so `space` is the terminal's
   width, margins and icons take whole cells, and `rows` is its height less the lines
   below the text.
2. Send what the terminal reports as `Event`s on the channel given to `drive`, and have
   the connection send `Event::Server` on the same one.
3. Draw the `Frame`. Colours come from `look::Palette`, with `Frontend::model`'s style.

`tests/render.rs` is a complete renderer of a few dozen lines, which draws frames as
characters and is run by `drive` against a server.

## Limits

- The window and `vyne-tui` ([the terminal](../site/terminal.md)) use it; `vyne attach` is a
  separate line-at-a-time client that prints views itself.
- Sideways scrolling is each renderer's, since only it knows how wide glyphs are.
- Clipboard keys, and leaving, are each renderer's. A renderer driven by `drive` answers
  what the server asks of the clipboard through `Renderer::clipboard`; by default it holds
  nothing and answers every read with no text.
- `Connection::open` takes the `Capabilities` to declare; `connection::capabilities()` is
  the window's set. A client that draws less, or more, passes its own.
- Text from the server that reaches a terminal goes through `status::printable`, which
  replaces control characters (`vyne attach` does); `one_line` only joins lines.
- The matching shown in candidates, and the layout of panels, are stand-ins for what the
  server is to describe ([window](gui.md#stand-ins)).
- `vyne-tui` draws into its own diffed grid of cells and writes text only through the grid's
  one sanitising function. It sends `Columns`, `Width` and `Resize` to itself on the `drive`
  channel while drawing, once per change, since `Renderer` has no hook for measuring.
- A renderer without a clipboard of its own to read from (the terminal) writes by OSC 52 and
  answers reads at once as unavailable.

## Surfaces

A window whose `surface` is set shows a plugin surface: the client keeps `Surface` messages in `Model::surfaces`, lays the tree out with `surface::layout`, and a renderer paints the boxes. See [plugin surfaces](ui.md).
