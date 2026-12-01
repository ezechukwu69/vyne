# Pictures

M12, first half. How a picture file or an `image` element gets drawn.

| Where | What |
|---|---|
| `vyne-core/src/editor/surfaces.rs` | `open_picture`: a file whose extension is a picture is not read; a read-only buffer holds a `vyne`-owned surface of one `image` node (`path`, `label`, `rows 1000`) |
| `vyne-client/src/image.rs` | Header parsing (PNG, JPEG, GIF, WebP, BMP) for format and size, the limits, a cache by path and modification time, the PNG bytes for a terminal |
| `vyne-client/src/surface.rs` | Lays out `image` like `canvas` (the width, `rows` high, 12 by default) as `Paint::Image` |
| `vyne-client/src/connection.rs` | Declares `image` version 1 in the capabilities |
| `vyne-server/src/surfaces.rs` | A client that did not declare `image` is sent a text node `[picture: label]` |
| `vyne-tui/src/canvas.rs` | `paint_picture`: Kitty `f=100` transmission of the PNG itself, fitted and centred, else text lines |
| `vyne-gui/src/app/surface.rs` | GPUI `img(path)`, contained in the box |

Decisions: no decoder crate was added. GPUI already decodes for the window; the terminal can
only be given a PNG as it is, so other formats there are described, not drawn (decoding them
needs the `image` crate in `vyne-tui`). The clients read the file themselves, as the server
and clients share a machine; a server on another machine would need the bytes sent, which is
not built. GPUI keeps decoded files by path, so a picture changed on disk may show the old
one until it is closed and opened again.
