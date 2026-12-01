# Pictures

Opening a PNG, JPEG, GIF, WebP or BMP file (by its extension) shows it as a picture in the
window instead of as text. The buffer is read-only and has no text; kill it as any buffer.

| Client | What you see |
|---|---|
| The window | The picture, whole, in its own shape, within the window (GPUI decodes it) |
| A terminal with the Kitty graphics protocol (kitty, Ghostty, WezTerm) | A PNG, scaled to fit and never made larger than it is |
| Any other terminal, tmux or screen, or a file that is not a PNG | Lines naming the file with its format, size in pixels and in bytes, and why it is not drawn |

`VYNE_CANVAS=kitty` or `text` overrides what the terminal is thought to speak, as for charts.

Limits: a file over 32 MiB or 64 million pixels is not loaded, and the window says so; a PNG
over 8 MiB is not sent to a terminal. A picture is never read into the editor: the window or
terminal reads the file, and the server holds only its name.

Plugins show one with `(image (list 'path "/absolute/file.png" 'label "What it shows" 'rows 8))`:
see [panels and charts](plugin-ui.md).
