# M20 — Plugin user interface: implementation plan

Written 2026-12-01 for the owner. Not built. This is a planning document; nothing in it is
decided until the owner says so. It adds no dependency.

Read with: [PLAN.md M20](../PLAN.md#m20--plugin-user-interface), [PLAN section 1.8](../PLAN.md#18-plugin-user-interface--proposed),
[M28](../PLAN.md#m28--built-in-interface-on-the-ui-framework), [M30](../PLAN.md#m30--process-monitor),
[the protocol](features/protocol.md), [the client](features/client.md),
[hooks](decisions/0013-hooks.md), [tasks](decisions/0011-tasks.md),
[the M13 plan](m13-terminal-ui-plan.md).

## 1. Summary

- A plugin declares a **component**: a procedure from a state to a tree of elements, and
  handlers that turn events into a new state. Opening a component in a place makes a
  **surface**: one instance with its own state, held by the server, dropped when it closes.
- **A surface lives in a window.** It is the content of a new kind of buffer, so panels,
  display rules, tabs, workspaces, `Focus`, `Divide` and quitting all work unchanged. This
  is the decision the rest hangs on (section 4.1).
- Elements are sized in **cells (columns and rows)**, the units a terminal has and that
  `vyne-client/src/frame.rs` already lays out in. **Layout is done once, in `vyne-client`**,
  and both renderers paint the same boxes, so the GUI and the terminal agree by construction.
- **No Scheme runs to draw or to move around.** Render procedures run beside typing, as the
  status line's segments do (`vyne-core/src/editor/beside.rs`): at most one run going and
  one owed per surface, stopped after 2 s, switched off after three failures. The result is
  checked against limits and kept in Rust. Cursor moves in lists, opening tree nodes and
  typing in a field are Rust helpers bound in a keymap.
- **Large data stays in Rust.** Lists, trees and tables read rows from a **model** held in
  Rust and filled from Scheme in bulk; the server sends only the rows in sight, as a
  `TextWindow` sends only its lines.
- **Wire:** surfaces are sent as messages of their own, by id and revision, and a view names
  which are shown (section 6). That keeps each surface within its own nesting budget (the
  deepest view uses 57 of 63 levels today) and means a key press does not resend panels
  that did not change.
- Text decorations, popups and clickable lines already exist on the wire (`signs`,
  `changes`, `notes`, `highlights`, `Popup`, `Lens`). M20 gives them a public Scheme API
  with an owner; the wire gains only two small flags.
- **Everything a plugin makes has an owner.** Unloading a package, three failed renders or
  a rebuilt Scheme engine removes or stops what that owner made (section 10).
- **First slice (section 12.3):** a surface in a side panel with text, rows, columns, a
  list and a tree, keyboard focus, events to commands and owner cleanup, in both clients;
  then the table and a timer. Those two slices are all M30 uses and what M28 needs for the
  explorer, which come straight after M20 in the build order. M9 is part of M26, built last.

## 2. What exists

| Part | File | What M20 uses |
|---|---|---|
| Elements on the wire | `crates/vyne-protocol/src/message.rs` | `Element::{Window, Node}`, `Node { kind, version, attributes, children }`, `Value::{Bool, Integer, Text, List}`; `Capabilities::versions` already negotiates a kind's version |
| Cutting a tree to a client | `crates/vyne-server/src/view.rs::fit`, `sendable`, `prune` | Undeclared kinds are left out; the focused window is always kept. `MAX_ELEMENT_DEPTH` 24, `MAX_VALUE_DEPTH` 8 |
| Limits of a view | `view.rs` (`LINE_BYTES`, `SELECTIONS`, `LINES`, `PAGE_MOST`, `HINTS`) | The pattern for surface limits |
| Decoder limits | `crates/vyne-protocol/src/frame.rs` | `MAX_FRAME` 16 MiB, depth 64; `docs/features/protocol.md`: the deepest view uses 57 of 63 |
| Decorations already sent | `TextWindow::{signs, changes, notes, highlights, popup}`, `Note::{below, within}`, `Request::Lens` | Gutter marks, inline and end-of-line text, clickable lines above code, hover content |
| Status, tab and workspace segments | `crates/vyne-script/src/status.scm` (`define-status-segment!`, `define-tab-segment!`, `define-workspace-segment!`), `Segment` on the wire | Status items; they "cannot be clicked, which waits for M20" (PLAN M18) |
| Running Scheme beside typing | `crates/vyne-core/src/editor/beside.rs`, [decision 0013](decisions/0013-hooks.md#hooks-that-follow-typing) | One run going and one owed; 2 s stop; off after 3 failures; runs on the three task threads |
| Tasks and cancellation | `crates/vyne-script/src/tasks.scm`, `tasks.rs`, [decision 0011](decisions/0011-tasks.md) | Loading data for a surface off the interactive path; cancelling by number |
| Panels and display rules | `crates/vyne-core/src/editor/windows.rs`, `docs/features/display-rules.md` | One panel per edge, `panel-left` and so on, popups that dock |
| The explorer | `crates/vyne-script/src/explorer.scm`, [decision 0015](decisions/0015-directory-explorer.md) | A tree drawn as lines of a read-only buffer in a panel; "moves to the interface framework with M28". The first real user |
| Faces | `define-face`, `set-face!`, themes in `Style` | Elements name faces only |
| Package load and unload | `crates/vyne-script/src/loading.rs`, `docs/features/packages.md` | `<name>-unload-hook`; `loading::apply` knows which package is loading |
| Engine rebuilt after a panic | `docs/features/scheme-runtime.md` | Commands defined since start are gone, user code is not run again |
| Client layout | `crates/vyne-client/src/frame.rs`, `layout.rs`, `status.rs`, `menu.rs` | Cells, `Space`, `Frame`; where surface layout goes |
| GUI drawing | `crates/vyne-gui/src/app/panels.rs` (1,277 lines), `app/text.rs` | Panels with borders, lists, the prompt |
| Terminal drawing | `crates/vyne-tui/src/draw.rs` (`Painter`, `panel`, `popup`, `candidates`), `mouse.rs` (`Rect`, `Action` hit regions), `grid.rs` | Merged into `main` at d3bd368; M20 adds a `surface` method beside `popup` |
| API stability | `crates/vyne-script/api/1.txt`, `tests/stability.rs`, [decision 0012](decisions/0012-api-stability.md) | Every new Scheme name is listed and held |

Facts that shape the plan:

- **Views are whole.** "Only whole views are sent. Each key press sends the visible lines
  again" (`protocol.md`, Limits). The outbox drops views that a later one replaces.
- **A node has no identity and no request names one**, so nothing can be clicked except
  windows, tabs, workspaces, candidates, lenses and (since M13) places in text.
- **Focus is on a `TextWindow`.** `Element::focused_window` and `fit` assume it.
- **The key model has no Shift and no BackTab** (`vyne-core/src/key.rs`), so "previous
  element" needs another key.
- **There is no timer.** Nothing but `idle-hook` runs Scheme on its own, and M30 must read
  figures every second or so while its view is open.
- **Commands hold their session's keys.** An event handler run as an ordinary command would
  make typing wait while it runs; nothing times a command out.
- **Scheme pauses are shared.** One engine serves every Scheme thread, so a collection pauses
  all of them; decision 0013 measured rare half-second waits when hooks made cyclic garbage.
- `Request::Click { window, line, column }` exists on `main` (from M13), and `Lens` runs what
  a note offers.

## 3. The model

```
plugin code                 server (Rust)                         client
─────────────               ──────────────────────────           ───────────────────
define-component  ───────▶  component table (name, owner)
ui-open!          ───────▶  surface: state, tree, models,
                            focus, cursors, revision
                                  │ render owed
                                  ▼
render (state → tree) ◀──── beside-typing run (task thread)
                      ────▶ checked, limited, stored ───────▶ Surface message ─▶ layout (vyne-client)
                                                                                   └▶ paint (gui / tui)
handler (state, event) ◀─── event, beside typing or a command ◀── Request::Ui ◀──── key / click
ui-model-set!     ───────▶  model rows (Rust)  ── rows in sight only ──▶
```

1. **State is data.** A surface's state is a Scheme value made of strings, numbers,
   booleans, symbols, lists and hash tables. It is converted to a Rust value (`UiData`) when
   set and back when a procedure is called. Rust keeps no Scheme value (decision 0011's
   rule), state survives clients coming and going, and an engine rebuild does not lose it.
   It is capped (section 7.3).
2. **Render is pure.** `(render state)` returns a tree; it may not edit, ask or show. It runs
   beside typing whenever the state changed since the last tree.
3. **Events change state.** An element names what an event does: either a **handler**
   `(lambda (state event) new-state)`, run beside typing like a render, which may not ask
   or edit; or a **command**, run in order with the session's keys, which may prompt, open
   files and edit, and sets state with `(ui-set-state! cx surface value)`. PLAN section 1.8's
   "events back as commands" is the second; the first keeps a slow plugin away from typing.
4. **Navigation is Rust.** Moving between focusable elements, moving a list's cursor,
   scrolling, opening a tree node whose children are loaded, and editing a field's text are
   helpers bound in the `surface-mode` keymap. A plugin can rebind keys in its own mode,
   which derives from `surface-mode`.
5. **Models hold the bulk.** A list, tree or table names a model. Scheme fills it with
   `ui-model-set!`, `ui-model-insert!`, `ui-model-update!` and `ui-model-remove!` by key, in
   batches, typically from a task's result. Sorting and filtering are done in Rust
   (section 5.4). The server sends the rows in sight.

A sketch of the API (final spelling settled in U3 against what Steel reads well; Vyne's
existing functions pass options as lists, as `display-rule!` does):

```scheme
(define-component "processes"
  (lambda (state)                                   ; render
    (column
      (text (list (list "Processes" 'ui-heading)))
      (table 'procs (list 'model "procs" 'label "Processes"
                          'columns (list (list "Name" 'fill) (list "CPU" 6) (list "Memory" 9))
                          'sort (hash-ref state 'sort)
                          'on-activate 'process-monitor-stop))     ; a command
      (row (button 'refresh "Refresh" (list 'on 'refresh)))))     ; a handler event
  (lambda (state event)                             ; handler
    (case (ui-event-name event)
      ((refresh) (ui-task! (ui-event-surface event) read-processes 'processes-read) state)
      ((sort) (hash-set state 'sort (ui-event-value event)))
      (else state)))
  (hash 'sort "CPU"))                               ; first state

(define surface (ui-open! "processes" (list 'panel-bottom)))
(ui-model-set! surface "procs" rows)                 ; rows: lists of key and cells
(ui-every! surface 1 'refresh)
```

## 4. Places

### 4.1 Surfaces in windows: panels and buffers made of elements

A new buffer kind, **element buffer**, holds a surface instead of text (it has empty text,
so commands that read text see nothing rather than failing). `ui-open!` makes one and shows
it through display rules, so `(list 'panel-left)`, `'panel-bottom`, a popup, a tab, or a
named workspace all work as for any buffer. Closing the buffer closes the surface.

On the wire the window stays a `TextWindow`, with no lines and a new field `surface`
naming the surface it shows (section 6). Consequences:

- `fit`, `Focus`, `Divide`, `Float`, tabs and the focused-window rule need no change: the
  focused element is still a window, and a surface's id space is apart from windows'.
- The status line under it works; a component can set segments for it.
- A client that does not declare surfaces is sent, as the window's text, one line of the
  surface's `label` and "needs a newer client", so it says so instead of failing.

### 4.2 Status, tab and workspace line items

Segments stay what they are, with two additions: a segment may name a **command** run when
it is clicked or chosen from the keyboard, and a short **label** for accessibility. On the
wire `Segment` gains `action: bool` and `label`. A click sends `Request::Ui` with a segment
target (section 6). From the keyboard: a command `status-items` lists the clickable items of
the focused window in the completion interface (PLAN section 1.4), so nothing needs the mouse.

### 4.3 Popups anchored to text

`Popup` already draws rows at the cursor. Two levels:

- **Rows** (as today): `ui-show-at-cursor!` with rows of text with faces and icons, for
  hover-like content. No new wire.
- **A surface** at the cursor: `Popup` gains `surface: Option<u64>`. It never takes focus
  unasked (section 8); a key (`C-c C-o`, proposed) moves the focus into it, `C-g` closes it.

The terminal draws both in `draw.rs::popup`'s box; the surface case lays out inside it.

### 4.4 Context menu entries

`(define-context-entry! where title command)`, where `where` is a mode, a buffer, an element
kind of a surface, or `'text`. A right click, or `C-c C-SPC` (proposed) from the keyboard,
lists the entries that apply **in the completion interface** at the bottom, as PLAN section 1.4
asks ("no modal dialogs"; choosing goes through it). The command reads the place with
`(ui-event cx)`. On the wire `Request::Click` gains `context: bool`, and `Request::Ui` has a
`context` event for elements.

### 4.5 Text decorations

All exist on the wire. M20 adds one Scheme API that writes them, with an owner and a key:

| Function | Draws as | Field |
|---|---|---|
| `(decorate-line! buffer key line 'gutter text face)` | Gutter mark | `signs` (one per line today; owners share it by priority, the highest shown) |
| `(decorate-range! buffer key start end face)` | Highlight | `font_lock` layer, under selections |
| `(decorate-line! … 'end text face)` / `'within column text face` | End-of-line or inline text | `notes` (`within`) |
| `(decorate-line! … 'above text face command)` | Clickable line above code | `notes` with a new `above` flag (serde default); a click or `Lens` runs `command` |
| `(decorate-hover! buffer key start end procedure)` | Hover content | `popup` rows, asked for after the hover delay, beside typing |
| `(undecorate! buffer [key])` | — | Removes the caller's own |

The owner is taken from the loading context (section 10), never passed. Decorations are kept
in Rust by buffer, owner and key and move with edits as selections do (PLAN section 1.3, rule 7).
They are data, so building a view runs no script, as segments do.

## 5. Elements

### 5.1 Units and layout

- Sizes are cells: `n` columns or rows, `(fill weight)`, or `fit` (as wide as the content).
  The GUI turns a column into its font's advance and a row into its line height, as `Space`
  does today; nothing is in pixels.
- Layout is in `vyne-client/src/surface.rs`: `layout(tree, columns, rows) -> Vec<Placed>`,
  each a box in cells with what to paint and its hit target. Both renderers call it. A
  renderer with finer measures may draw borders thinner, but never moves a box.
- Text never wraps unless the element asks (`wrap`); it is cut with `…` at the box edge.
  Wide characters count as two cells, by the same width table as the terminal grid.

### 5.2 Primitives and layouts

| Element | Attributes | Events | Terminal behaviour |
|---|---|---|---|
| `text` | spans of text and face, `icon`, `wrap` | `activate` if it names one (a link) | Cells in the faces; icon from `icons.rs`, an ASCII fallback; links underlined |
| `box` | `title`, `border` (`none`, `line`, `rounded`), `padding` | — | Box-drawing characters (`┌─┐`, `╭╮` for rounded, `+-+` with an ASCII setting); the title set in the top edge |
| `spacer` | size | — | Blank cells |
| `row`, `column` | children, `gap`, `align` | — | The same layout as the GUI |
| `grid` | columns as sizes, children in order | — | Same |
| `stack` | children, `shown` (index) | — | Only the shown child is drawn: a switcher, not layers, which cells cannot show well |
| `scroll` | one child, `rows` | `scroll` | Content cut to the box; a one-column bar of `│`/`┃` |
| `split` | two children, `divide`, `share` | `divide` | A `│` or `─` rule; dragged with the mouse, or `C-c <`/`>` |
| `separator` | — | — | `─` across |

### 5.3 Inputs

| Element | Attributes | Events | Terminal behaviour |
|---|---|---|---|
| `button` | `text`, `label` | `activate` (RET, SPC, click) | `[ Stop ]`, reversed when focused |
| `toggle` | `text`, `on`, `label` | `toggle` | `[x] Text` / `[ ] Text` |
| `field` | `text`, `placeholder`, `label`, `secret` | `input` (coalesced), `submit` | One row; the terminal cursor sits in it; `secret` shows `•` |
| `choice` | `options`, `chosen`, `label` | `choose` | The chosen option and `▾`; RET offers the options **in the completion interface**, not a drop-down (PLAN section 1.4) |
| `selection` | a list model, `multiple` | `choose`, `mark` | A list, with `[x]` marks when `multiple` |
| `progress` | `done` (0–1000) or `#f` for unknown, `text` | — | `████░░░░ 40%`; unknown: a moving `░▒▓` stretch, redrawn only while shown |

Fields edit with the same helpers as the prompt's input (moving, killing, yanking), held in
Rust; an input method's text arrives by `Text`.

### 5.4 Lists, trees and tables (virtualised)

| Element | Model rows | Events | Terminal behaviour |
|---|---|---|---|
| `list` | `key`, spans, `icon` | `activate`, `select` (coalesced), `mark` | Rows; the cursor row in `ui-selected`; a `▏` scroll mark |
| `tree` | `key`, `parent`, spans, `icon`, `has-children` | `activate`, `expand`, `collapse`, `select` | `▸`/`▾` and two cells of indent, `>`/`v` in ASCII |
| `table` | `key`, a cell per column (text, or a number with its text), a face per cell | `activate`, `select`, `sort` | A header row in `ui-heading`, columns cut to width, sort shown by `▲▼`; a column with no room is left out, the lowest priority first, as segments are |

- `expand` on a node whose children are not loaded calls the handler, which loads them (in a
  task if slow) and inserts them; until then the node shows `…`.
- The server keeps each container's cursor (by key, so it survives reordering), first row
  and open nodes, and sends the rows in sight plus a page either side, with the total.
- A `filter` attribute narrows rows in Rust, by the completion interface's matching; `sort`
  orders by a column, numbers by value. Neither calls Scheme.

### 5.5 Images

`image` (a path or bytes and a required `label`) arrives with M12's support. Until then, and
in a terminal: a box with the label and "image: cannot be shown here". Kitty graphics or
sixel are a later option, as in the M13 plan.

## 6. Protocol additions

All under [decision 0004](decisions/0004-wire-protocol.md)'s rules. `docs/features/protocol.md`
says version 1 "still changes freely" because nothing is released; this plan relies on that
for the `Welcome` change.

| Addition | Shape | Why |
|---|---|---|
| Capability | `versions["surface"] = 1`, and each element kind with its version (`"ui.list" = 1`, …) | A client declares what it can draw; an undeclared element is sent as its text fallback, never silently dropped |
| `ServerMessage::Surface(Box<Surface>)` | `Surface { id, revision, root: Node, focus: Option<u64>, pages: Vec<ModelPage> }` | A surface's tree, sent when its revision changes, to clients that declared `surface`; its own nesting budget |
| `ServerMessage::Dropped { surface }` | — | A surface ended; the client forgets it |
| `TextWindow::surface: Option<u64>` | serde default | The window shows that surface |
| `Popup::surface: Option<u64>` | serde default | A surface at the cursor |
| `Segment::action: bool`, `Segment::label: String` | serde default | Clickable items, accessible names |
| `Note::above: bool` | serde default | Clickable lines above code |
| `Request::Ui { window, target, event, value }` | `window`: where it came from; `target`: `Element { surface, element }` or `Segment { name }`; `event`: a name (`activate`, `toggle`, `input`, `scroll`, `expand`, `sort`, `context`, …); `value: Option<Value>` | The one event request. Events are names, not an enum, so new ones need no new variant |
| `Request::Click::context: bool` | serde default | A right click, for context entries |
| `Welcome::accepts: Vec<String>` | serde default | Requests the server takes beyond the first set, so a client sends `Ui` only to a server that has it |

- **Element ids** are the attribute `id` (an integer) on a `Node`; Scheme gives symbols or
  strings, which the server numbers per surface. No change to `Node`.
- **Nesting:** a surface's root starts about four levels into its own message, and each
  element costs two levels (its map and its children), so about 28 elements fit under the
  decoder's 63. Scheme trees are capped at **16 levels** (`MAX_SURFACE_DEPTH`), checked when
  a tree is stored and tested in `tests/wire.rs`.
- **Ordering and loss:** a view names surface ids through windows and popups. The outbox
  keeps `Surface` messages apart from the queue of other messages, which drops its oldest past
  `WAITING` (1,000): the latest of each id waits and none is dropped, so a flood of updates
  costs one message and a panel is never left stale. Every surface a view names is sent
  before that view, and all of them on attach (including after `Replaced`), so a client that
  missed messages loses nothing, as the protocol promises for views.
- **Model pages** carry `first`, `total` and the rows in sight plus a page either side, at
  most 500 rows. The server does not lay out, so it does not know a container's height: the
  client reports each container's rows and columns after layout, as it reports `Columns` for
  windows (`Ui` event `measured`), and until it has, pages are bounded by the window's
  `rows`. Scrolling past a page sends `Ui` `scroll` with the new first row.
- **Several windows on one surface** (two sessions share one explorer, decision 0015): the
  surface's state and models are shared; focus, container cursors, first rows, open tree
  nodes and field cursors are per window, as a buffer's point is. Every `Ui` event carries
  the window it came from, and a handler reads it with `(ui-event-window event)`.
- A patch protocol inside a surface (sending only changed nodes) is left out until whole
  surfaces are measured to be too slow; trees stay small because the bulk is in models.

## 7. State, updates, limits and cancellation

### 7.1 When a surface renders

A render is owed when its state changes (a handler, `ui-set-state!`, `ui-update!` from a task
or timer), when its component is defined again, and when it is first shown. A model changing
does not re-render: the server only sends new rows. A surface in no window of any session (in
a workspace not shown, say) is not rendered until it is shown again.

### 7.2 Rate

- One run going and one owed per surface, as `beside.rs` does for hooks, so a burst of events
  is one render of the last state.
- Updates that do not come from the user (`ui-update!`, model changes from tasks, timers) are
  sent at most every `ui-update-interval` (proposed default 100 ms) per surface.
- A render is stopped after 2 s, as a hook is.

### 7.3 Limits (checked in Rust when a tree or model is stored)

| What | Limit | Past it |
|---|---|---|
| Elements in a surface's tree, outside models | 5,000 | The tree is refused, the last one kept, one message naming the plugin |
| Nesting | 16 | Same |
| Text in a tree | 256 KiB | Same |
| State | 1 MiB as converted | `ui-set-state!` fails with an error |
| Rows of a model | 1,000,000, and 64 MiB | The batch is refused |
| One model batch | 50,000 rows | Refused; a helper splits larger ones |
| Surfaces per owner | 64 | `ui-open!` fails |
| Field text | 64 KiB | Further input is ignored, as in the prompt |

All are constants beside `view.rs`'s, with tests at and over each.

### 7.4 Cancellation

- Closing a surface (its buffer killed, `ui-close!`, its owner unloaded) cancels its owed
  render, interrupts a running one, cancels the tasks it started with `ui-task!` (a
  `start-task!` that records the surface), stops its timers and drops its models.
- A task's result for a surface that has gone is dropped without calling the plugin.
- `C-g` in a surface interrupts the command an event started, as anywhere.

### 7.5 Timers

`(ui-every! surface seconds event)` sends an event on a schedule while the surface is shown
in some session, and not otherwise, and ends with the surface. This is what M30's "read
while the view is open and not otherwise" needs. A timer in the core feeds the same owed-run
machinery, so a slow handler never overlaps itself. General timers outside surfaces are not
part of M20.

## 8. Focus, keyboard and accessibility

- **Never unasked.** `ui-open!` shows without focus unless the command that called it was
  run by the user and asks for focus. Tasks, timers and agents cannot focus a surface; they
  can only announce it in the message area, as prompts from the background do (PLAN section 1.4).
- **Between elements:** focusable elements are buttons, toggles, fields, choices and
  containers. `TAB` goes to the next in reading order. The key model has no Shift or
  BackTab, so the previous is proposed as `C-c TAB` until it gains one (open question 7).
- **In a container:** `C-n`/`C-p` and arrows move the cursor, `C-v`/`M-v` page, `M-<`/`M->`
  go to the ends, `RET` activates, `SPC` marks or toggles, `C-f`/`C-b` and right/left open
  and close tree nodes, `/` filters. Evil gets `j`/`k`/`gg`/`G`/`o`/`za` through
  `surface-mode`'s Evil map. All are Rust helpers: no Scheme per key.
- **A field** takes typed text while focused; `RET` submits, `C-g` leaves it.
- **Leaving:** `C-x o` and the window commands work as in any window; `q` closes a surface
  in a panel or popup unless the plugin binds it.
- **Mouse:** every clickable element is also reached by keys; the done-when checks it.
- **Accessible names:** every focusable element must have a `label`; a tree without them is
  refused when stored. Both clients show the focused element's label and kind in the
  message area when focus moves within a surface ("Stop process, button"), and the terminal
  puts its own cursor on the focused element, which screen magnifiers and terminal screen
  readers follow. Whether GPUI gives screen readers an accessibility tree was not checked;
  native screen-reader support is an open question, not promised here.

## 9. Theming

- Elements name faces only; colours, weights and borders come from the theme, as everywhere
  ([PLAN section 1.10](../PLAN.md#110-look-and-feel--decided)).
- New faces in Vyne's themes, in the [design scheme](design/design-scheme.md)'s colours:
  `ui-text`, `ui-muted`, `ui-heading`, `ui-border`, `ui-focus`, `ui-selected`, `ui-button`,
  `ui-button-focused`, `ui-field`, `ui-toggle-on`, `ui-progress`, `ui-progress-track`,
  `ui-link`, `ui-error`. They join `api/1.txt` as faces of Vyne's themes, and the design
  scheme gains a section for them, shown to the owner.
- A plugin defines its own faces with `define-face`, starting from these, so themes and users
  restyle it. A face no theme defines falls back to `ui-text`; the server says so once.
- The terminal reduces colours as it does for text (`vyne-tui/src/colour.rs`). `ui-focus` and
  `ui-selected` must show without colour, so they are also reversed or bold, which
  `NO_COLOR` keeps.

## 10. Owners and cleanup

- **The owner** of everything a plugin makes (components, surfaces, decorations, segments,
  context entries, timers, models, faces it defined) is the package being loaded when it was
  declared, as `loading::apply` knows; `user` for the init file and evaluation; `vyne` for
  built-in code. Rust records it; Scheme cannot name another.
- **Unload** (when `<name>-unload-hook` runs, before the package's code goes): Rust closes
  every surface of the owner (its buffers killed, windows given other buffers as when any
  buffer is killed) and drops its decorations, segments, context entries, timers and models.
  A test unloads a package that made one of each and checks the view holds nothing of it.
- **Errors:** a render or handler that fails three times in a row stops the surface: its tree
  is replaced by a box saying "*name*: stopped after errors" with the last error, events are
  ignored, and the buffer can still be closed. A tree over a limit is an error too. One
  message, not one per failure.
- **Engine rebuilt after a panic:** every procedure is gone and user code is not run again.
  Rust stops every surface not owned by `vyne` (state kept, so it resumes if the plugin is
  loaded again), and drops non-`vyne` decorations, segments, context entries and timers.
  Vyne's own are declared again by the rebuilt setup, as built-in commands are.
- **Defining again:** `define-component` with a name in use re-renders its open surfaces with
  the new procedures and keeps their state, which makes developing a plugin quick.

## 11. Crate and module layout

| Crate | File | Holds |
|---|---|---|
| `vyne-protocol` | `message.rs` | Section 6 |
| `vyne-core` | `src/ui.rs`, `src/ui/{surface,model,data,limits,owner,decorate,timer}.rs` | Surfaces, state (`UiData`), models with sorting and filtering, checks and limits, owners, decorations by owner, timers |
| `vyne-core` | `src/editor/surfaces.rs` | Owed runs (sharing `beside.rs`'s scheduler, made generic over what it runs), events, focus, navigation helpers, element buffers |
| `vyne-server` | `view.rs`, new `surfaces.rs`, `outbox.rs` | `TextWindow::surface`, `Surface` messages, model pages, text fallback; the outbox keeps the latest message per surface |
| `vyne-script` | `src/ui.scm`, `src/ui.rs` | `define-component`, element constructors, `ui-open!` and the rest; conversion of state to `UiData`; the `surface-mode` keymap |
| `vyne-client` | `src/surface.rs` | Surfaces by id, layout into placed boxes, hit targets, the `Ui` event; `frame.rs` puts a surface's boxes in its window's `Pane` |
| `vyne-gui` | `src/app/surface.rs` | Paints placed boxes with the panels' existing pieces |
| `vyne-tui` | `src/draw.rs` (a `surface` method on `Painter`), `mouse.rs` (`Action::Ui`) | Paints in cells; hit regions |
| docs | `docs/features/ui.md`, `docs/site/plugin-ui.md`, the function reference, `examples/plugins/` | Item M of section 12.1 |

Rust does the drawing, checking, layout, models and navigation; Scheme declares and decides
(PLAN section 1.9). No new dependency.

## 12. Items, approach, order and size

Sizes are relative: S a day or less, M a few days, L a week or more.

### 12.1 M20's own items

| # | Item | Approach | Size |
|---|---|---|---|
| A | Scheme API to declare, update and handle events; versioned schema; compatibility policy | Sections 3 and 6. `(ui-schema-version)` returns 1. Names are held by `api/1.txt`; a kind's attributes change only with a new kind version; adding an attribute or event is not a change; a client that lacks a kind's version gets its text fallback | L |
| B | Places: panels, element buffers, status and tab items, popups at text, context menus | Section 4 | L |
| C | Elements: text with faces and icons, rows and columns, lists, trees, tables (virtualised), buttons, toggles, fields, selection lists, progress | Section 5 | L |
| D | Text decorations | Section 4.5: an API with owners over existing fields | M |
| E | Images through M12 | Section 5.5; a placeholder now | S now, M with M12 |
| F | Primitives and layouts, from which components are composed; Vyne's own as examples | Section 5.2; `ui.scm` ships `labelled`, `toolbar`, `key-hints`, `empty-state`, `sparkline`, composed from primitives | M |
| G | Used for Vyne's own packages that need layout and for M26 | Later packages use it; review holds to it | — |
| H | State per view, redrawn on change, lasting across clients, dropped with the view | Sections 3 and 7.1 | M |
| I | Incremental updates, limits on size and rate, cancellation | Sections 6 and 7 | M |
| J | Keyboard navigation and focus, accessible names, named faces | Sections 8 and 9 | M |
| K | No elements left after an error or unload | Section 10 | M |
| L | Terminal behaviour for every element | The tables of section 5; a terminal snapshot of each element | M |
| M | Examples, user documentation, function reference | The done-when's sample plugin; `docs/site/plugin-ui.md`; the reference generated as for other functions | M |
| N | Timers for surfaces (not in M20's list; M30 needs it) | Section 7.5 | S |

### 12.2 Build order

Each step ends with something runnable and updates PLAN.md in the same change.

| Step | Work | Size | Ends with |
|---|---|---|---|
| U0 | The owner answers section 17 | — | — |
| U1 | Protocol additions (section 6), with round-trip and depth tests; `Welcome::accepts` | S | Old and new peers still talk |
| U2 | Core: surfaces, `UiData`, limits, owners, element buffers; the owed-run scheduler taken out of `beside.rs` (hooks unchanged) | M | A surface opened from a test with a fixed tree |
| U3 | Scheme: `define-component`, `ui-open!`, `ui-close!`, `ui-set-state!`, `ui-update!`; `text`, `box`, `spacer`, `row`, `column`, `separator` | M | A panel with text from an init file |
| U4 | Client layout in `vyne-client/src/surface.rs`, painted in the GUI and the terminal | M | The same panel in both, by snapshot |
| U5 | Models with `list` and `tree`; model pages; Rust navigation in `surface-mode`; focus; `activate`, `expand`, `select` to handlers and commands | L | The explorer's tree as a surface on a branch, as a proof |
| U6 | Owner cleanup on unload, errors and engine rebuild | M | **Slice 1 done** |
| U7 | `table` with sort and filter in Rust, `progress`, `ui-every!`, `ui-task!` | M | **Slice 2 done**: a toy process table refreshed each second, sortable, in both clients |
| U8 | Clickable segments, decorations with owners, popups with rows and surfaces, context entries | M | **The done-when sample**: a tree panel with actions, a status item, gutter marks |
| U9 | `button`, `toggle`, `field`, `choice`, `selection`, `grid`, `stack`, `scroll`, `split` | L | A settings-like form worked by keys alone |
| U10 | Stall and flood tests (section 14); accessibility checks; faces in the design scheme, shown to the owner | M | The done-when's "does not delay typing" |
| U11 | Documentation, reference, examples; images once M12 lands | M | M20 done |

### 12.3 The first slice, and what it unblocks

By the milestone table, M28 and then M30 follow M20; M9 is a part of M26, which comes last.
So the first slices are the ones M28's first move and M30 need:

- **Slice 1 (U1–U6):** surfaces in panels and element buffers; text, rows, columns, boxes;
  lists and trees on models; focus and keys; events to handlers and commands; cleanup.
  Enough for the explorer to move (M28) and for any plugin panel.
- **Slice 2 (U7):** tables with sort and filter, progress, timers, tasks tied to a surface.
  With slice 1 this is all M30 draws: totals with a short history (text, progress bars and
  a sparkline written as `▁▂▃▅▇`), and a sortable, filterable table worked by keys and mouse.

PLAN.md says M30 starts once M20 "is complete". If the owner agrees, M30 can start after
slice 2 while U8–U11 go on (open question 3). M9 needs slice 1 and the decorations of U8
for hunk marks; its status buffer stays a text buffer with decorations, by section 13's rule.

### 12.4 What the milestones that wait on M20 use

| Milestone | Places and elements | Gaps it shows |
|---|---|---|
| M30 process monitor | A surface in a panel or buffer: text and progress for totals, a `sparkline` composed of text, a `table` with sort and `filter`, `ui-every!`, a `button` or command to stop with a question through the completion interface | None beyond slices 1–2; the confirmation is a prompt, not a dialog (PLAN section 1.4) |
| M9 Git and JJ | Status buffer, log and diffs stay **text with decorations** (headings clickable as `Lens`, word-level differences as `highlights`); actions through transient menus (M2); the merge editor is window splits of editable text buffers with decorations and clickable lines above each conflict ("take ours / theirs / both") | Several decorations on one line (signs shared by priority, 4.5). Its screens are checked against the design scheme (`design-scheme.md` line 23) |
| M21 forges | Topic lists as `list`/`table` with `filter`; a topic as a text buffer; checks as a `tree`; status items for notifications | **Review threads on diff lines** need a block of several rows under a line that folds and is clickable (reply, resolve). `Note` is one row today: M20 adds a `block` decoration (rows of text with faces and actions, folded by a key) or M21 does. Comments are written in a buffer, not a one-row `field`. Forge text is untrusted: element text reaches the terminal only through `vyne-tui`'s one sanitising write path, and links in it open only on the user's click |
| M16 debugging | Variables, call stack and watches as `tree`s (children loaded on `expand`) and `table`s in panels; breakpoints as gutter decorations; the debug console as a text buffer; a status item for the session | Trees whose children load on expand, in slice 1 |
| M11 Org | Stays text with decorations; links as clickable text; the agenda a text buffer; tables stay text | Nothing beyond decorations; folding is M4's |
| M28 | Section 13 | Each feature that moves may add to the framework, not beside it |

## 13. How built-in screens move (M28)

Rule: **what people edit, search or copy as text stays text,** and gains decorations and
clickable lines; **a structure people navigate becomes a surface.** Each move keeps its
commands, keys, Scheme names, settings and faces ([stability](site/stability.md)), and its
tests pass before and after.

| Feature | Moves to | Note |
|---|---|---|
| Explorer (M3) | A `tree` in a side panel | The first move, and slice 1's proof; filtering by `/` replaces `read-key-sequence!`; editing names stays in the directory editor |
| Directory editor listing | Stays text | Editing names as text is its point |
| Status, tab and workspace lines (M18) | Stay segments; gain clickable items (U8) | Already data; drawing them as general surfaces would cost every frame |
| Transient menus, which-key, prompts, command menu (M2) | Stay fields of the view | PLAN section 1.4 makes them the one choosing interface. Their drawing is shared with surfaces through the same `vyne-client` pieces (boxes, list rows), so each part is drawn in one place |
| Completion popup, signature, hover (M5) | `Popup` rows; structured hover becomes a surface popup | |
| Help (M2) | Stays text; links already clickable | Searchable and copyable |
| Diagnostics, compilation and project search lists (M5, M7, M17) | Stay text buffers with decorations | M28 requires they stay editable |
| Git change marks (M27) | The decorations API, owner `vyne` | Same drawing |
| Process monitor (M30) | Built on slices 1 and 2 | |

Each move removes the drawing it replaces, in the server and the clients (M28's item), such
as the explorer's line formatting in `explorer.scm`.

## 14. Testing

- **Protocol:** round trips of every new field and message; a surface at the depth cap;
  older greetings and views still read (`tests/wire.rs`).
- **Core:** each limit at and over; owners on unload, error and rebuild leave nothing; focus
  never moves unasked; owed runs coalesce.
- **Layout:** unit tests in `vyne-client` for every element at narrow and wide sizes, with
  wide characters; both clients get the same boxes.
- **Snapshots** of each element in the terminal (as `vyne-tui/tests/screen.rs`) and drawn
  images in the GUI (`app/capture.rs`), shown to the owner as PLAN section 1.10 asks.
- **Stall and flood:** a render that loops, a handler that sleeps 5 s, a task that sets state
  10,000 times a second, a model of a million rows; keys typed meanwhile are timed against
  PLAN section 2's budget, as decision 0009's latency test does.
- **Keyboard only:** the done-when sample driven by keys from a test client.
- Quick tests while building; long soaks only after asking the owner.

## 15. Risks

| Risk | Response |
|---|---|
| A vocabulary too small or too large (PLAN's risk) | Grow from users: slice 1 for the explorer, slice 2 for M30, U9 for forms; each kind versioned; more only with the owner's review |
| A collection pauses every Scheme thread, so a busy plugin can still delay commands | Renders are small (models hold the bulk) and state conversion makes little garbage; measured in U10 |
| Renders share the three task threads with hooks and tasks, so a stuck plugin delays them | The 2 s stop and three-failure rule; a pool of their own if U10 shows the need |
| Resending a whole surface on each change is too slow | Models keep trees small; measured in U10; patches only if needed |
| GPUI and the terminal lay out differently | One layout in `vyne-client`; GPUI only paints |
| Event commands hold the session's keys | Handlers beside typing are the default; commands only for what must prompt; a time limit is open question 2 |
| Accessibility beyond labels depends on GPUI | An open question, not promised |
| Files other milestones touch | Section 16 |

## 16. What depends on unbuilt work, and conflicts

| Depends on | For |
|---|---|
| M12 | `image` |
| The owner's answers (section 17) | The choices above |
| M13 | Done: `vyne-tui` is on `main` |

| File | Also touched by | Mitigation |
|---|---|---|
| `crates/vyne-protocol/src/message.rs` | M12 (image and browser kinds), M22 | Additive fields only; land U1 alone |
| `crates/vyne-server/src/view.rs` | Every milestone that sends more in a view | Surfaces in a new `surfaces.rs`; small calls from `view.rs` |
| `crates/vyne-core/src/editor/beside.rs` | Hooks | U2 makes its scheduler general without changing behaviour; hook tests pass unchanged |
| `crates/vyne-client/src/frame.rs`, `vyne-gui/src/app/panels.rs`, `vyne-tui/src/draw.rs` | M12, M22, M28 | Surface drawing in new files; one call from each |
| `crates/vyne-script/api/1.txt` | Every milestone that adds names | Ordinary merges |
| `crates/vyne-script/src/explorer.scm` | M28 | U5's proof stays on a branch; the move is M28's |

## 17. Open questions for the owner

1. **Surfaces in windows:** a surface is the content of a new kind of buffer, so panels,
   tabs, workspaces and display rules apply unchanged (recommended), or a separate kind of
   place?
2. **Events:** handlers beside typing by default and commands for what must prompt
   (recommended), or every event a command, as PLAN section 1.8 now reads? Should an event's
   command have a time limit?
3. **M30 early:** may M30 start after slice 2 rather than after all of M20?
4. **Large data in Rust models** filled from Scheme, with sorting and filtering in Rust
   (recommended), or rows rendered by Scheme a page at a time?
5. **Layout in the client** (`vyne-client`, shared by both renderers; recommended), or in the
   server with clients only painting?
6. **Context menus** in the completion interface at the bottom (recommended, as PLAN section 1.4
   says), or a list at the pointer?
7. **Previous element:** `C-c TAB` until the key model gains Shift, or add BackTab to the key
   model now (a core change)?
8. **Accessibility:** labels required and announced through the message area and the
   terminal cursor; is native screen-reader support (if GPUI allows it) in M20 or later?
9. **M28's rule:** text people edit stays text with decorations; only navigable structures
   move (section 13). Agreed?
10. **Limits** in section 7.3: acceptable as defaults? Should any be settings?
11. **Engine rebuilt:** stop every non-Vyne surface and keep its state (recommended), or close
    them?
12. **Review threads (M21):** a several-row, foldable, clickable decoration under a line; in
    M20 (as `block`) or left to M21?
13. **Proposed keys:** `C-c C-o` into a popup surface, `C-c C-SPC` for context entries, `q`
    to close a panel surface.
