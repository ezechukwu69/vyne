# Built-in interface: what moves to the UI framework (M28)

The first item of M28 in `PLAN.md`. Every built-in that draws an interface, with one verdict:
**moved** (already drawn through M20's framework), **moves** (to the named elements, not yet
built), or **stays** (with why). Decision (9) of M20 sorts most of it: text that is edited
stays text with decorations, and only structures that are navigated, not edited, move.
Checked against the code on 2026-12-02, and again on 2026-12-06; nothing was seen in a real window.

| Feature | Verdict | Where, and why |
|---|---|---|
| Process monitor (M30) | **Moved** | `monitor.scm`: `ui-table`, canvas, controls |
| Debug panel (M16) | **Moved** | `debug.scm`: `ui-list`, `ui-tree`, `ui-table` |
| Image view (M12) | **Moved** | an `image` surface (`editor/surfaces.rs::open_picture`), see [pictures](images.md) |
| Plugin trees, status items, gutter marks, context menu (M20) | **Moved** | they were built on it |
| Explorer tree (M3) | **Moved** (2026-12-02) | `explorer.scm`: a `ui-tree` under a header in the left panel. The cursor row is read with `ui-model-cursor`, and the cursor and open folders are set with `ui-model-view!`. `n j p k` are `explorer-next`/`explorer-previous`; `RET`, `SPC`, `C-f`, `C-b` are the tree's, and `explorer-open` and `explorer-close-folder` answer its `activate`/`expand`/`collapse` events. Git letters stay in the text and colour the row's face. Not seen in a real window |
| Dired listing (M3) | **Stays** text | names are edited in place (decision 9); it takes decorations only |
| Help, documentation at the cursor | **Moved** (2026-12-06) | `help.scm` writes its pages with `set-linked-text!` and `ui-link`: text with inline links, so search, copy and the cursor are kept. Documentation at the cursor is the popup `show-markdown-at-cursor!` draws |
| Transient menus, which-key, prompts, command menu (M2) | **Stay**, made of public parts | A bottom list of surface elements is built (`ui-field` with `'list`) and was captured beside a real prompt: it takes a window, has no kind icons, count or panel, and its field cannot be edited as the prompt's input can. Plugins have `prompt!` and `define-menu` |
| Popups, completion lists, hover (M5) | **Stay** rows | `ui-popup-beside!` now places a surface at the cursor, above or below, and was captured beside completion: it is not as wide or as high as its content and does not line up under the word; completion's detail column is not in a list |
| Status line, tab line, workspace bar (M18) | **Stays**, click path built | `status.rs` in the client; a segment can already carry an action (U8); a click on a segment with an action now sends `Request::Ui` with `UiTarget::Segment` from both clients (2026-12-02); the lines are still drawn by the clients |
| Project search and compilation lists | **Stay** text with decorations | their results are meant to stay editable (PLAN); `project_search.rs` and the compile buffer are text, marked with faces |
| List of all diagnostics (`C-c !`) | **Moved** | `formatting.scm`: `diagnostics-list`, a `ui-table` with toggles |
| Start screen, package list | **Moved** | `start.scm`, `packages.scm` |
| Agent panel, picker, sessions (M10) | **Moved** | `agent.scm` components |
| Git branches, worktrees, key help (M9) | **Moved** | `vc.scm`: `vc-branches`, `vc-worktrees`, `vc-keys` |
| Git status, log, diff, review and other Git/JJ views (M9) | **Stay** text with decorations | read, searched, copied and acted on at the cursor; several are edited |
| Bookmark list, Evil's location list and command window | **Stay** text | a surface has no search or copy; the command window is edited |
| Gutter marks from language servers | **Stay** in Rust | `view.rs::signs`, per keystroke; a plugin's marks already go through `decorate.rs` and are merged there |
| Git change marks (M27) | **Stay** in Rust | `view.rs::changes` is recomputed from the typed-in text off the interactive path (decision 0028); a Scheme round trip per keystroke would be slower |
| Terminal tab chrome (M22) | **Stays**, open | the screen is a `TextWindow::terminal` painted by `draw.rs::terminal`; no chrome is drawn beside it to move yet, and the emulator is another session's |

What the framework still lacks for these: a surface popup sized to its content, a detail column in lists, and a prompt-like field (editing, history).
