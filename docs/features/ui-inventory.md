# Built-in interface: what moves to the UI framework (M28)

The first item of M28 in `PLAN.md`. Every built-in that draws an interface, with one verdict:
**moved** (already drawn through M20's framework), **moves** (to the named elements, not yet
built), or **stays** (with why). Decision (9) of M20 sorts most of it: text that is edited
stays text with decorations, and only structures that are navigated, not edited, move.
Checked against the code on 2026-12-02; nothing was seen in a real window.

| Feature | Verdict | Where, and why |
|---|---|---|
| Process monitor (M30) | **Moved** | `monitor.scm`: `ui-table`, canvas, controls |
| Debug panel (M16) | **Moved** | `debug.scm`: `ui-list`, `ui-tree`, `ui-table` |
| Image view (M12) | **Moved** | an `image` surface (`editor/surfaces.rs::open_picture`), see [pictures](images.md) |
| Plugin trees, status items, gutter marks, context menu (M20) | **Moved** | they were built on it |
| Explorer tree (M3) | **Moves** to `ui-tree` in the left panel | Not built. Needs: a Scheme accessor for the cursor row of a surface model (none exists; `ui-event` gives the key only for an event); `explorer-*` commands (add, rename, copy, move, delete, paste, revert, filter, hidden/ignored toggles, follow) reading that key in place of `%explorer-row`; Git letters as the row `face`. Plain keys `n j p k l h ^ . Z H I / a r c m d y P g q` are not taken by the surface (only `s` on a table, `SPC`, `RET`, arrows, `C-n/p/f/b/v`, `M-v/</>`), so they fall through to `explorer-mode`; `RET`, `SPC`, `C-f`, `C-b` change from "open"/"move" to the surface's own `activate`/`toggle`/`expand`/`collapse`, which `explorer-open` and `explorer-close-folder` must answer alike. The 90-minute `built_ins.rs` explorer tests read the buffer's text and need rewriting with it |
| Dired listing (M3) | **Stays** text | names are edited in place (decision 9); it takes decorations only |
| Help, documentation at the cursor | **Stays** text for now | `help.scm` buffers are read-only prose with links the cursor follows; a `text` element has no links yet. Moves when the framework has a link element and a reader that keeps search and copy (M20 addition) |
| Transient menus, which-key, prompts, command menu (M2) | **Stays** in the clients | `vyne-client/src/menu.rs` lays out candidates; they are the completion interface that M20's context menu and `status-items` already use. Replacing them needs a `Popup::surface` or a bottom-list element, which is not built |
| Popups, completion lists, hover (M5) | **Stays**, open | needs `Popup::surface` (named in `ui.md` as not built): protocol, server and both clients |
| Status line, tab line, workspace bar (M18) | **Stays**, open | `status.rs` in the client; a segment can already carry an action (U8); the tab line and workspace bar have no element and no click path through `Request::Ui` yet |
| Project search, compilation, diagnostics lists | **Stay** text with decorations | their results are meant to stay editable (PLAN); `project_search.rs` and the compile buffer are text, marked with faces |
| Gutter marks from language servers | **Stay** in Rust | `view.rs::signs`, per keystroke; a plugin's marks already go through `decorate.rs` and are merged there |
| Git change marks (M27) | **Stay** in Rust | `view.rs::changes` is recomputed from the typed-in text off the interactive path (decision 0028); a Scheme round trip per keystroke would be slower |
| Terminal tab chrome (M22) | **Stays**, open | the screen is a `TextWindow::terminal` painted by `draw.rs::terminal`; no chrome is drawn beside it to move yet, and the emulator is another session's |

What the framework lacks for the open rows, to add to M20 and not draw beside it: a cursor
accessor for surface models, a link element, a bottom-list or popup surface, and a click path
for the tab line and workspace bar.
