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

# Web pages

A `browser` element (`(browser (list 'url "https://example.com" 'label "Example"))`) is a
web page for browsing, not a way to build interface. The window on macOS shows it with a web view (made with `wry`, placed by GPUI under popups); a
page can post text to the script with `window.vyne.postMessage(text)`, and only http, https and
about:blank pages are loaded. the Linux window and a terminal show no page, and there is no Windows build;
any other client, and a window that cannot, is sent the line `[web page: Example]
https://example.com` instead. Options and events are in [panels and charts](plugin-ui.md).
Once a page has the keyboard, the keys the editor needs still reach the editor: a Control or
Option chord (`C-x`, `M-x`, `C-g`) and Esc (unless you are typing in one of its fields) are kept from
the page, the keyboard goes back to the window, and the rest of a chord (`C-x b`) is typed there.
Plain typing and Command's keys (copy, paste, select all, undo) stay the page's. Option's keys
are read as a US keyboard has them.
Where the element names `'on-link'`, a click, a right click or Enter on a web link is not
followed: the command is told the address, and the page in *browser* asks where to open it.
What a page sends reaches only the command that `'on-message` (or `'on-navigated`,
`'on-title`, `'on-link`) names, never `ui-event`, and over 64 KiB is dropped.
