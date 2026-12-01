# M13 — Terminal UI: implementation plan

Written 2026-12-01 for the owner. Not built. This is a planning document; nothing in it is
decided until the owner says so. It adds no dependency: the libraries below need the
owner's approval first.

Read with: [PLAN.md M13](../PLAN.md#m13--terminal-ui), [the client](features/client.md),
[the protocol](features/protocol.md), [the clipboard](features/clipboard.md),
[windows](features/windows.md).

## 1. Summary

- Build `crates/vyne-tui`, a second renderer on `vyne-client`, as `docs/features/client.md`
  ("Adding a renderer") already describes: implement `Renderer`, feed `Event`s to `drive`,
  draw the `Frame` into a grid of terminal cells.
- **Recommended library: crossterm 0.29**, with our own diffed cell grid. ratatui is an
  option for the owner to weigh (section 3).
- `vyne-client` needs three small changes before the terminal client works (section 4):
  capabilities passed in, a clipboard hook in `drive`, and one shared sanitising function.
  Two more (key names, `Columns`/`Width` reporting) can stay inside `vyne-tui`.
- Two protocol additions are worth asking about (section 9): placing the cursor by click,
  and a tab line of one row.
- Escape with Evil is exact on terminals that speak the kitty keyboard protocol. Elsewhere
  the plan recommends crossterm's behaviour, with `ESC x` read as `M-x`, over a timer of
  our own (section 6.2).
- One session has one client at a time (a second attach replaces the first), so "a GUI
  and a terminal stay consistent" means two sessions on one server sharing buffers.

## 2. What exists

| Part | File | What the terminal client uses |
|---|---|---|
| `Renderer` trait, `drive` loop | `crates/vyne-client/src/render.rs` | `drive` already fits a renderer that draws to a screen itself (`Drawn = ()`) |
| `Event`, `Frontend` | `crates/vyne-client/src/frontend.rs` | `Key`, `Text`, `Paste`, `Scroll`, `Focus`, `Lens`, `Choose`, `Tab`, `Workspace`, `Resize`, `Columns`, `Width`, `Divide`, `Float`, `Clipboard` |
| `Frame`, `Space`, `Panes` | `crates/vyne-client/src/frame.rs` | Already laid out in columns and rows ("which are all a terminal has") |
| Rows of text, faces, cursors | `crates/vyne-client/src/layout.rs` | `rows`, `segments`, `Row::filled`; tabs and control characters are already spelled out |
| Colours, settings | `crates/vyne-client/src/look.rs` | `Palette::look` gives RGB `u32`s; `Metrics` gives cursor shape, line numbers, which-key delay |
| Key names | `crates/vyne-client/src/keys.rs` | Written for GPUI's names (`enter`, `escape`, `pageup`) |
| Connection, capabilities | `crates/vyne-client/src/connection.rs` | `capabilities()` is hard-coded to the window's: split, float, tab-line, style, clipboard |
| A complete toy renderer | `crates/vyne-client/tests/render.rs` | `Characters` draws frames as text through `drive` against a real server: the model for the terminal client and its tests |
| Command-line client | `crates/vyne-cli/src/attach.rs` | Line-at-a-time; `printable` strips control characters. Stays as it is (scripted use, tests) |
| GUI renderer | `crates/vyne-gui/src/app.rs`, `app/panels.rs`, `app/text.rs` | What the terminal must match: sideways shift to keep the cursor in sight (`text.rs::prepare`), clicks on lenses, headings and places (`Event::Lens`), tabs, workspace bar, dragging divisions |
| Server start | `vyne_server::connect_or_start(socket, current_exe)` | Re-runs the calling program as `PROGRAM server --socket PATH` in its own process group; `vyne-server/src/launch.rs` nulls stdin and stdout and sends stderr to a log, so the server will not write over the terminal |
| One client per session | `vyne-server/src/server.rs::Core::greet` | Attaching to a session that has a client closes that client with `Replaced` |

Facts that shape the plan:

- The core key model (`crates/vyne-core/src/key.rs`) has Control and Meta only, no Shift,
  no function keys and no Insert. Some terminal limits are therefore protocol limits.
- The server drops element kinds a client did not declare (`vyne-server/src/view.rs::sendable`),
  and `Frontend::panes` falls back to the first window of an unknown node. Today nothing
  *says* a view is unsupported.
- `TAB_ROWS` is a protocol constant of 2 (`vyne-protocol/src/message.rs`).
- Core wrapping counts wide characters by Unicode block (`vyne-core/src/wrap.rs`, marked as a
  shortcut). A terminal's own width table may disagree.
- There is no request to place the cursor at a clicked column, in the GUI either.
- Nothing in the keymap reads `ESC x` as `M-x`.

## 3. Terminal libraries

Checked on public pages on 2026-12-01 (crates.io API, docs.rs, GitHub). Transitive licences
were not checked, as no cargo command was run.

| Crate | Version (date) | Licence | Maintenance | Has | Lacks |
|---|---|---|---|---|---|
| **crossterm** | 0.29.0 (2025-04-05) | MIT | Repo active (issues opened Nov 2026), but no release for 20 months | Raw mode, alternate screen, kitty keyboard protocol (`PushKeyboardEnhancementFlags`, `supports_keyboard_enhancement`), bracketed paste, focus events, mouse, resize; Unix and Windows | Open issues: incomplete kitty progressive enhancement (#968), paste hangs if the end marker never comes (#1060); escape parsing depends on `read()` sizes (#993) |
| ratatui | 0.30.2 (2026-06-19) | MIT | Active, frequent releases | Widgets, a diffing buffer, `TestBackend`; backends crossterm, termion, termwiz, termina | Its widgets duplicate what `vyne-client` already lays out |
| termwiz | 0.23.3 (2025-03-20) | MIT | Part of WezTerm; README warns of "fairly wild sweeping changes" | Input parser, capability probing, surface diffing | Kitty keyboard not documented; slow release pace |
| termion | 4.0.6 (2025-11-21) | MIT | Redox project | Small, no C | Unix only ("Redox, Mac OS X, and Linux"); no kitty keyboard; no bracketed paste in terminput's matrix |
| terminput | 0.5.16 (2026-10-28) | MIT OR Apache-2.0 | Active, small (20 stars) | One input type over several backends; encodes the kitty protocol | Kitty *parsing* not stated; MSRV 1.95 |
| unicode-width | 0.2.3 (already in `Cargo.lock`, transitively) | MIT OR Apache-2.0 | Rust project | Cell width of a character | — (becoming a direct dependency still needs approval) |

All are AGPL-3.0-or-later compatible.

**Recommendation: crossterm 0.29 plus `unicode-width`, with our own cell grid.**

- crossterm is the only one with every input feature M13 asks for, and the de facto
  standard (ratatui's default backend). Its slow release pace is the main concern; pin it,
  and keep its use to two modules so that a switch to termwiz or termina stays small.
- Our own grid: `Frame` is already laid out in rows and columns, so a widget library adds
  little. A grid of cells (character, width, foreground, background, attributes) diffed
  against the last one written is about 200 lines, and is what keeps a 16 ms budget over
  SSH.
- **ratatui instead** buys the diffing buffer and `TestBackend` ready-made, at the cost of a
  larger dependency and translating `Frame` into its widgets. A fair choice if the owner
  prefers less code of our own; it changes steps T2–T3 only.

## 4. Crate layout and changes to `vyne-client`

### 4.1 New crate `crates/vyne-tui`

| File | Holds |
|---|---|
| `Cargo.toml` | `vyne-client`, `vyne-protocol`, `vyne-server`, and the approved terminal crates. All crossterm types stay in this crate, as GPUI's stay in `vyne-gui` |
| `src/main.rs` | Arguments as `vyne-gui/src/args.rs` has them (`--socket`, `--session`, `FILE`), plus `server --socket PATH` so that `connect_or_start` can re-run this program as the server (`vyne-gui` does the same with `Asked::Server`) |
| `src/terminal.rs` | Raw mode, alternate screen, modes pushed and popped (kitty flags, bracketed paste, mouse, focus); restored on exit, on panic (a panic hook) and on `SIGTERM`/`SIGHUP` |
| `src/input.rs` | A thread that reads crossterm events and sends `vyne_client::Event`s on the `drive` channel; the Escape timer if chosen (6.2) |
| `src/grid.rs` | The cell grid, wide characters, diffing, and the one write path, which sanitises |
| `src/colour.rs` | Colour depth detection and the RGB → 256 → 16 fallback (section 7) |
| `src/draw.rs` | `impl Renderer`: panes, splits, status lines, tab lines, prompt, menu, hints, message area, popup, float |
| `src/mouse.rs` | Hit regions recorded while drawing (as GPUI's handlers do), turned into `Focus`, `Lens`, `Choose`, `Tab`, `Workspace`, `Scroll`, `Divide` |

Whether `vyne-tui` is its own binary or `vyne tui` inside `vyne-cli` is an open question
(section 13). PLAN section 1.1 names a crate; the binary can be either.

### 4.2 Changes to `vyne-client` (each S, each its own small change, landed first)

1, 2 and 5 are needed; 3 and 4 can be done inside `vyne-tui` with no change here.

1. **Capabilities passed in.** `connection.rs::capabilities()` and `Connection::open` serve
   only the window's set. Make `open` take a `Capabilities`, keeping the current function as
   the window's. The terminal declares split, float and tab-line, and clipboard only if
   OSC 52 is chosen (6.5). *This is the change most likely to collide with M12*, which will
   add image and browser kinds in the same place; land it before either.
2. **Clipboard in `drive`.** `render.rs::drive` never calls `Frontend::take_clipboard`, so a
   `drive` renderer that declares clipboard leaves every yank waiting a second for an answer.
   Add a renderer hook (for example `Renderer::clipboard(&mut self, Vec<Clipboard>) ->
   Vec<Event>`) called after events are handled, whose answers go back to `handle`.
3. **`Columns` and `Width` from a `drive` renderer.** The GUI sends them from its text areas.
   The terminal knows them while drawing; the simplest route is for the renderer to hold a
   clone of the `drive` channel's sender and send them to itself, which needs no change to
   `drive`. Otherwise add a `Renderer::measured` hook. Without these, lines are not wrapped
   and widths in columns cannot be given.
4. **Key names.** `keys.rs::NAMED` is GPUI's naming. Either the terminal maps crossterm's
   codes onto those names (no change here), or the table becomes the protocol's own names
   and each renderer maps to them. The first is smaller; recommended. Plain characters can
   go through `Event::Text`, which `Frontend::enter` already turns into keys.
5. **One sanitising path.** `layout.rs` spells control characters in buffer text, but buffer
   names, messages, candidates, notes, segments and tab labels reach a renderer as they came.
   A terminal executes escape sequences, so this is a trust boundary: `vyne-tui`'s `grid.rs`
   writes only through a function that replaces control characters, as
   `attach.rs::printable` does. Moving `printable` into `vyne-client` (beside
   `status.rs::one_line`) lets both clients share it.

`docs/features/client.md` (Limits) is updated with these.

## 5. Items, approach, order and size

Sizes are relative: S a day or less, M a few days, L a week or more.

### 5.1 M13's own items

| # | Item | Approach | Size |
|---|---|---|---|
| A | `vyne-tui` client: text view, cursor, splits, mode line, minibuffer | Steps T1–T6 below | L |
| B | Keyboard, mouse, paste, resize | Section 6; steps T7–T10 | M |
| C | Colour depth detection and theme fallbacks | Section 7; step T3 | S |
| D | Text or clear fallbacks for diffs, images, the browser | Diffs already come as text with faces (`diff-added`, `diff-removed`, `diff-heading` fill rows). Images and browser: section 8 | S now, M with M12 |
| E | Documented key alternatives | `docs/site/terminal.md`: the table of 6.1, settings for each terminal, the `ESC x` note | S |
| F | Emacs and Evil keys both work | Escape handling (6.2), `ESC x` read as `M-x` (6.3) | M |

### 5.2 Items deferred to M13 by other milestones

| From | Item | Approach | Size |
|---|---|---|---|
| M2 | Command menu lists commands "in the GUI and (from M13) the terminal" | Falls out of drawing the prompt; a test lists a command defined at runtime | S |
| M2 | Transient menus from the keyboard in the terminal client | Already true of the line client; draw `Frame::menu` | S |
| M7 | Clicking a compile place in a terminal client | Place marks carry the face `compile-place`; a click sends `Event::Lens`, as the GUI does | S |
| M14 | A documented terminal behaviour for each setting | Table in `docs/site/terminal.md`: fonts, sizes, opacity, blur, title bar ignored and said so once through `notices`; cursor shape by DECSCUSR; line numbers, margin, whitespace marks, which-key honoured; indent guides drawn as `│` or not at all (open question) | M |
| M14 | A font lock rule from an init file highlights in the terminal | Font lock arrives as faces; covered by drawing faces. A test with a rule from an init file | S |
| M14 | "Each client applies what it supports and says what it ignores" | The renderer's `notices` (already a hook) name ignored settings | S |
| M18 | Tabs, workspace bar and their segments; switching workspaces restores layout in both clients | Draw `TabLine` and `Frame::workspaces`; clicks send `Event::Tab`, `Event::Workspace`. Tab line height: 9.2 | M |
| M27 | Change marks beside line numbers in the terminal | `TextArea::change` gives the kind; draw `▎` in the face's foreground, `▔`/`▁` for removed lines | S |
| M22 | The terminal client shows terminal windows | Waits for M22; M13 leaves room by drawing undeclared kinds as placeholders (8) | — |
| M16, M17, M20, M28, M30 | Terminal behaviour of their elements | Stay with their milestones. M13 provides the drawing primitives they will use: boxes, lists, faces, hit regions | — |

### 5.3 Build order

Each step is small, ends with something runnable, and updates `PLAN.md` in the same change.

| Step | Work | Size | Ends with |
|---|---|---|---|
| T0 | Owner answers section 13; approves the dependencies | — | — |
| T1 | `vyne-client` changes 4.2.1–4.2.5, each with a test | S each | The window unchanged; `tests/render.rs` still passes |
| T2 | Crate skeleton: raw mode, alternate screen, restore on exit and panic, `drive` against a server, one window drawn in plain text | M | `vyne-tui FILE` shows a file and leaves cleanly |
| T3 | Grid with diffing and wide characters; faces through `Palette::look`; colour depth fallback; synchronized output (mode 2026) where supported, so frames do not tear | M | Syntax colours, selections, cursor line, search matches |
| T4 | Cursor: the terminal's cursor placed at the primary cursor, its shape by DECSCUSR; secondary cursors drawn as reversed cells; sideways shift to keep the cursor in sight (as `text.rs::prepare`) | S | Editing a long line |
| T5 | Splits, status lines, float, popup beside the cursor; `Columns`/`Width` sent | M | `C-x 2`, `C-x 3`, wrapping |
| T6 | Prompt with candidates and preview, menu, which-key hints, message area, workspace bar and tab lines | M | `M-x`, `C-x b`, transient menus |
| T7 | Keys: mapping, kitty flags when supported, Escape (6.2), `ESC x` as `M-x` (6.3) | M | Emacs and Evil keys in Ghostty, iTerm2, Terminal.app, tmux |
| T8 | Bracketed paste, with a guard against a missing end marker | S | Pasting 1 MB |
| T9 | Resize | S | Resizing mid-prompt |
| T10 | Mouse: focus, scroll over a window, click candidates, tabs, workspaces, lenses and places; drag divisions | M | Mouse use as in the GUI, less what 9.1 needs |
| T11 | Clipboard by OSC 52, if chosen (6.5) | S | Kill and yank to the system clipboard over SSH |
| T12 | Placeholders for undeclared views (8); `docs/site/terminal.md`; doc updates (10) | S | M13's done-when |

## 6. Input

### 6.1 Key reporting limits

Without the kitty keyboard protocol, a terminal sends the same bytes for each pair below,
and Vyne sees the first of each:

| Sent as | Also | Alternative to document |
|---|---|---|
| `TAB` | `C-i` | Evil's `C-i` (jump forward) needs kitty or another key |
| `RET` | `C-m` | — |
| `ESC` | `C-[` | Evil already binds both |
| `DEL` | `C-h`, only on terminals set to send `^H` for Backspace (most send 0x7f, so `C-h` stays apart) | Documented as a terminal setting |
| `C-SPC` (NUL) | `C-@`, `C-2` | Mostly fine; some terminals send nothing |
| `C-_` | `C-/`, `C-7` | Undo works either way |
| `C-<digit>`, most `C-<punctuation>` | often nothing | Rebinding |
| Meta | Option on macOS needs "Use Option as Meta key" (Terminal.app) or "Esc+" (iTerm2); tmux needs `extended-keys` for anything beyond | Documented per terminal |

Protocol limits, not terminal ones: Shift is never written (it is part of the character);
there is no `KeyCode` for function keys, Insert or keypad keys, so they are dropped in both
clients. Adding them is a core change outside M13.

How crossterm reports the control bytes 0x00 and 0x1C–0x1F (for example 0x1F as Control
with `7` or with `_`) was not checked; T7's mapping must turn each into the key Vyne binds
(`C-_` for undo), with a unit test for each.

With kitty's `DISAMBIGUATE_ESCAPE_CODES`, the pairs above are told apart (kitty, Ghostty,
WezTerm, foot, Alacritty and recent iTerm2 support it; Terminal.app does not; tmux passes it
on only when configured). This list is from general knowledge and is to be confirmed by the
manual checks in section 11.

### 6.2 Escape with Evil

A terminal sends Meta+x as `ESC x`; a lone `ESC` is only told apart by time.

1. When `supports_keyboard_enhancement()` says yes, push `DISAMBIGUATE_ESCAPE_CODES`. Escape
   then arrives as its own code, at once. Query **before** starting the input thread: its
   docs say it blocks, and may time out, while `read` or `poll` is being called.
2. Otherwise crossterm decides by what one `read()` returns (#993): `ESC x` read together is
   Alt+x; `ESC` alone is Escape. Locally that is right nearly always, with no delay. Over SSH
   or tmux the two bytes can be split, turning Meta+x into `ESC`, `x`.
3. PLAN's proposal ("Escape … is taken alone after a short wait") is therefore not what
   crossterm gives. Choices for the owner:
   - **Accept crossterm's behaviour** (no delay, rare splits over slow links). Recommended,
     together with 6.3, which makes a split harmless with Emacs keys. With Evil, a split
     `ESC x` leaves insert state and then runs `x`, which is what Vim does too.
   - **Our own timer**: read raw bytes, hold a lone `ESC` for a setting such as
     `terminal-escape-delay` (Neovim users often set `ttimeoutlen` near 10–50 ms) and treat
     what follows within it as Meta. Needs our own input parser, or terminput's.

### 6.3 `ESC x` as `M-x`

Emacs reads `ESC` followed by a key as Meta plus that key. Vyne's keymap does not. With Emacs
keys, an `ESC` prefix that means Meta makes split sequences work and serves users without a
Meta key. Evil binds `ESC` itself, so this is for Emacs keys only. It is a keymap change in
`vyne-core` or Scheme, not the terminal's; size S. Owner to agree.

### 6.4 Mouse, paste, resize, focus

- **Mouse**: SGR mouse reporting (`EnableMouseCapture`). Clicks become the same events as the
  GUI's, through hit regions recorded while drawing. Shift with the mouse is left to the
  terminal for its own selection. Dragging a division sends `Divide` in whole cells. Placing
  the cursor by click needs a request that does not exist (9.1).
- **Paste**: bracketed paste → `Event::Paste`, which `Frontend` already limits to `PASTE`
  bytes and whose line breaks it already normalises. Guard against #1060: if a paste has not
  ended after a timeout, deliver what came.
- **Resize**: a resize event redraws everything; `drive` already sends `Event::Resize(rows)`
  each round. Rows are the terminal's height less the status line, message area and
  workspace bar, as `panels.rs::rows_that_fit` works it out in pixels (the server takes tab
  lines off itself, in `windows.rs::arrange`).
- **Focus**: focus in and out set what the GUI's `Editor::active` sets: the look of the
  window that has the keyboard.

### 6.5 Clipboard

The terminal's own clipboard is reached with OSC 52, locally and over SSH. Writing is widely
supported; reading is often disabled, and is itself a risk. The server gives up a read after
a second and says so, so declaring `clipboard` and leaving reads unanswered puts a message on
every yank. Choices: declare clipboard and answer each read at once with no text (yank then
uses the kill ring), or add a write-only flag to `Capabilities`. Open question.

## 7. Colour depth and themes

- **Detect**: `COLORTERM=truecolor|24bit` → 24-bit; `TERM` ending `-256color` → 256; else 16;
  `NO_COLOR` → no colours, with bold, reverse and underline kept. A setting
  (`terminal-colours`: `auto`, `24bit`, `256`, `16`) overrides, since detection is unreliable
  over SSH and in tmux. Terminal.app has no 24-bit colour.
- **256**: the nearest of the 6×6×6 cube and the grey ramp, by a perceptual distance.
- **16**: themes are to carry terminal colours (M14's built-in themes). Where a theme gives
  its 16 ANSI colours, map each face to the nearest of them; otherwise use the terminal's own
  palette by role (foreground, background, red for errors…), which keeps the user's colours.
- **Light or dark**: `Palette::new` takes `dark`. Ask the terminal's background with OSC 11
  at start, fall back to `COLORFGBG`, then dark; a setting overrides.
- **Background**: by default draw the theme's `bg`; a setting to keep the terminal's own (and
  its transparency) is cheap and often asked for.
- **Attributes**: bold, italic, underline and strikethrough map directly; other weights
  become bold or normal (the protocol already says a client without weights goes by `bold`).

## 8. Views the terminal cannot draw

- Diffs are already text with faces and work as they are.
- Images and the browser (M12), and terminal windows (M22): the terminal client should
  declare these kinds and draw a box with what it is and "cannot be shown in a terminal"
  (with an image's file name). That needs M12 to settle the kinds' names and attributes. The
  alternative is for the server to send a text node to clients that did not declare a kind.
  Either way, today's silent fallback in `Frontend::panes` does not meet "unsupported views
  say so instead of failing", so this is M13's real dependency on M12.
- Images by kitty graphics or sixel are out of M13; a later option once M12's element exists.

## 9. Protocol additions to decide

### 9.1 Placing the cursor by click

No request moves the cursor to a clicked line and column; the GUI cannot do it either. A
`Click { window, line, column }` request, added under decision 0004's rules (an optional new
request), would serve both clients. Size S–M. Without it, M13's mouse covers focus, scroll
and the clickable marks only.

### 9.2 Tab line height

`TAB_ROWS` is 2 in the protocol and the core, because the GUI's tabs are two lines high. In
a terminal two rows per window is costly. Either accept it (a row of tabs and a rule), or let
a client declare a one-row tab line, which the core's `arrange` takes from the connection.
Open question.

## 10. What depends on unbuilt work, and conflicts with M12

| Depends on | For |
|---|---|
| M12's element kinds for images and the browser | Placeholders (8) and the done-when "unsupported views say so" |
| M22 | Terminal windows in the terminal client |
| M14's built-in themes with terminal colours | The 16-colour fallback by theme; until then, the terminal's palette |
| The owner's answers (13) | Library, binary, Escape, clipboard, tab height, click |

Files M12 is likely to touch that M13 also touches:

| File | Why both | Mitigation |
|---|---|---|
| `crates/vyne-client/src/connection.rs` | Capabilities: M12 declares image and browser kinds | Land 4.2.1 first, alone |
| `crates/vyne-client/src/frame.rs` | M12 adds a pane for images | M13 changes nothing here beyond 4.2 |
| `crates/vyne-client/src/render.rs` | 4.2.2 adds a hook | Small; land early |
| `crates/vyne-protocol/src/message.rs` | New element kinds or attributes; 9.1's request | Additive only, per decision 0004 |
| `crates/vyne-server/src/view.rs` | M12 sends image nodes; section 8's substitution if chosen | Decide section 8 together with M12 |
| `PLAN.md`, `docs/features/client.md`, `docs/features/protocol.md`, `Cargo.lock` | Both update them | Ordinary merges |

Docs that speak of the terminal client and change with M13: `docs/features/client.md`
(Limits), `docs/site/diffs.md` (line 74), `docs/site/tabs.md` (line 98),
`docs/site/workspaces.md` (line 117), the module comment of `crates/vyne-cli/src/attach.rs`,
and `PLAN.md`'s M2, M7, M14, M18 and M27 items above.

## 11. Testing

- **Snapshots against a real server**, in the style of `tests/render.rs`, but through
  `vyne-tui`'s own grid with a fake terminal (writes into a buffer, parsed back into cells; or
  ratatui's `TestBackend` if ratatui is chosen). Two windows, a prompt, a menu, a float, a tab
  line, faces at each colour depth.
- **Unit tests**: key mapping (crossterm event → `Event`, with Alt, Control with punctuation
  and kitty codes), colour reduction, wide characters in the grid, sanitising, the paste guard,
  the Escape timer if built.
- **Consistency**: one server, a `vyne-tui` on a fake terminal and a scripted client, each in
  its own session (a second client on one session replaces the first), both showing the same
  file; an edit in one appears in the other. That a second session's `Open` of a path reuses
  the open buffer was not checked; check it first. (The GUI cannot run in CI.)
- **By hand, by the owner**, with a checklist: Rex, Ghostty or kitty, iTerm2, Terminal.app,
  tmux, and over SSH to the same machine; Emacs keys and Evil; editing Vyne's own source.
- Quick tests while building; ask before long runs, as the owner prefers.

## 12. Risks

| Risk | Response |
|---|---|
| crossterm releases rarely and has open parser issues | Pin it; keep it in `terminal.rs` and `input.rs`; a switch stays contained |
| Escape and Meta are ambiguous without kitty | Kitty when present; 6.2's choice; 6.3 |
| Core wraps wide characters by Unicode block, the terminal by its own table | `unicode-width` in the grid; if rows are seen cut, give the core the same table |
| Escape sequences in buffer names or messages command the terminal | One sanitising write path (4.2.5), tested |
| Full redraws over SSH miss the budget | Diffed grid, synchronized output, one write per frame |
| A crash leaves the terminal in raw mode | Panic hook and signal handlers restore it |
| OSC 52 reads can leak the clipboard | Never read unless the owner chooses to |
| M12 changes the same files | Land 4.2.1 first; agree element names with M12 |

## 13. Open questions for the owner

1. Library: crossterm with our own grid (recommended), or crossterm with ratatui?
2. Approve `crossterm` 0.29 and `unicode-width` 0.2 as direct dependencies of `vyne-tui`?
3. Binary: a separate `vyne-tui`, or `vyne tui` in the existing `vyne` command?
4. Escape without kitty: accept crossterm's behaviour (recommended), or build a timer with
   our own input parser?
5. Read `ESC x` as `M-x` with Emacs keys?
6. Clipboard: OSC 52 writes only, with reads answered at once as unavailable; reads too; or
   no clipboard?
7. A protocol request to place the cursor by click, for both clients?
8. Tab lines in the terminal: two rows as now, or let a client ask for one?
9. Unsupported views: the client draws placeholders for declared kinds, or the server sends
   text instead?
10. Indent guides in the terminal: draw them with `│`, or not at all (M14 says "the terminal
    client draws no guides")?
11. Background: the theme's, or the terminal's own by default?
