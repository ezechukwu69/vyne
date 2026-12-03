# Terminal window: design (M22)

Written 2026-12-01 for the owner to see **before** the interface is polished. The design
scheme has no terminal screen, so this follows its principles: text first, keyboard first,
one interface for asking (no dialogs), faces not colours, one model for both clients.
Decisions made here are marked **(chosen)** and can be changed; nothing is drawn in a real
window yet.

## 1. A terminal is a window like any other

```
┌────────────────────────────────────────────────────────────────────┐
│ ❬1 vyne❭  2 notes                                                  │
├──────────────────────────────────┬─────────────────────────────────┤
│ main.rs ●   ❯ zsh                │ ❯ cargo watch        ⟳ running  │
│ fn main() {                      │ [Running 'cargo check']         │
│     run();                       │    Compiling vyne-core v0.1.0   │
│ }                                │                                 │
│ NORMAL  src/main.rs ●            │ TERM  ~/vyne          28×14  ⟲  │
├──────────────────────────────────┴─────────────────────────────────┤
│ ~/vyne $ ls                                                        │
└────────────────────────────────────────────────────────────────────┘
```

- It sits in **any window, tab or panel** (it is a buffer kind), so split, close, panels
  (`panel-bottom`), tabs and workspaces work unchanged. **(chosen)**
- The tab shows `❯ ` and the program's title (set by the program, sanitised), or its name.
- Status line (`TERM` replaces the editing state): directory if the shell reports it,
  size `columns×rows`, and a segment for what is going on: `⟳ running`, `✓ 0`, `✖ 1`
  after it ends, `⏸ copy` in copy mode, `⇧ N` lines of scrollback when scrolled back.
- When the program ends the window stays, shows its last screen and a line
  `Process exited with code 0 — q closes, r runs it again` in `muted` **(chosen)**; the
  close is never automatic.

## 2. Keys: all to the program, one way out

| Key | Does |
|---|---|
| anything | goes to the program at once, without waiting for Scheme **(chosen)** |
| `C-]` | the *escape key*: the next key is an editor key. `C-] o` other window, `C-] b` switch buffer, `M-x` as usual. |
| `C-] C-]` | sends `C-]` itself to the program |
| `C-] [` | **copy mode** (below) |
| `C-] C-y` | paste the kill ring / clipboard into the program, as bracketed paste when it asked |
| `C-] k` | end the process (asks first if it is still running) |

The escape key is a setting (`terminal-escape-key`). `C-]` is the classic "back to the
local side"; terminals give it no meaning. The editor's usual keys (`M-x`, window keys)
are **not** taken from a program that wants them: they need the escape key first. (The
other choice, vterm's `C-c` prefix, would steal `C-c` from every shell.)

**Copy mode** treats the screen and scrollback as a read-only buffer: all movement keys,
search, region, `w` copies and leaves; `q` or the escape key returns to the program. New
output still arrives and the screen follows it unless the cursor is above the screen.

## 3. Colours: from theme faces

The 16 palette colours are faces, so a theme restyles a running terminal. Defaults map to
faces the theme already has, so every theme works unchanged:

| Index | Face | Default |
|---|---|---|
| 0 / 8 | `term-black`, `term-bright-black` | `surface`, `subtle` |
| 1 / 9 | `term-red`, `term-bright-red` | `error` |
| 2 / 10 | `term-green`, `term-bright-green` | `success` |
| 3 / 11 | `term-yellow`, `term-bright-yellow` | `warning` |
| 4 / 12 | `term-blue`, `term-bright-blue` | `info` |
| 5 / 13 | `term-magenta`, `term-bright-magenta` | `keyword` |
| 6 / 14 | `term-cyan`, `term-bright-cyan` | `type` |
| 7 / 15 | `term-white`, `term-bright-white` | `muted`, `text` |
| default | `term-foreground`, `term-background` | `text`, `bg` |
| cursor | `term-cursor` | `cursor` |

Palette indices 16–255 and 24-bit colours are drawn as given (the terminal client takes
the nearest it has). Bold, faint, italic, underline, strike, inverse and hidden are
drawn; blink is not **(chosen**: motion is off by default in the design**)**. Colour is
never the only signal: inverse text keeps its swapped colours.

## 4. Cursor, mouse, links

- Cursor shape as the program asks (block, bar, underline; blinking ignored); an unfocused
  terminal shows a hollow block. The GUI cursor is `term-cursor`.
- Mouse: sent to the program only when it asked for it (modes 1000/1002/1003/1006) and
  only for clicks inside the window; **Shift** gives the editor the mouse (select text,
  copy) as other terminals do. The wheel scrolls the scrollback unless the program asked
  for the mouse or is on the alternate screen, where it is sent as arrow keys only if it
  asked.
- Links: `http(s)://` and `file:` text, and OSC 8 links (to web addresses only), are underlined on hover and open
  with `Cmd`/`Ctrl`+click or `C-] RET` over them, in the embedded browser (M12) or the
  external one by the usual setting. A link opens only by that user action.

## 5. Asking (the port prompt and anything else)

Never a dialog, and never a key stolen from the program. When a program starts listening
on a port the **command menu** opens at the bottom (the one place the design asks things)
but with the terminal keeping its own keys: it is a *non-capturing* prompt:

```
│ ❯ cargo run                                                         │
│   Listening on http://localhost:3000                                │
├─────────────────────────────────────────────────────────────────────┤
│ localhost:3000 opened in this terminal.   C-] 1 embedded browser    │
│                                           C-] 2 external browser    │
│                                           C-] 3 not at all (asked once for 3000)
```

The question is shown as a hint line above the message area; answering takes the escape
key plus a digit (`C-] 1`, `2`, `3`), so a program's own typing is never taken. It is
asked once per port per terminal **(chosen)**; `Esc`-free: ignoring it leaves it
unanswered and it fades after 30 s, counted as "not at all".

## 6. Scrollback, size, reattach

- Scrollback: 10,000 rows by default (`terminal-scrollback`), kept on the server; a client
  that reattaches is sent the screen and the rows it shows, not the whole of it.
- Resize: the window's cells become the terminal's size (`SIGWINCH`), sent when the client
  reports them; with two clients of different size the **focused client's size wins**.
- Heavy output: the server reads at its own pace and shows the screen at most 60 times a
  second; typing is never behind output **(chosen)** (see decision 0030).

## 7. The terminal client (M13)

Same cells drawn with the same faces: 24-bit colour where the host terminal has it, the
nearest 256 otherwise; cursor shapes via the host's escapes; no mouse unless the host
reports it. Rows are drawn straight into the window's rectangle.

## 8. What is not decided

- Whether `C-]` clashes with a user's keymap (a setting changes it).
- Images (Kitty graphics) in the terminal: left to the M12 image work.
- Whether the status segment shows the program's current directory (needs shell
  integration, an OSC the user's shell must send; read only for display, never run).

## Built as (2026-12-02), where it differs from the above

Chosen without the owner, to be changed if the screens say so:

- **Escape key.** `C-]` followed by `C-]` sends it; `[` starts copy mode; `1`, `2`, `3`
  answer a port's question; `k` hangs the program up; any other key is an ordinary editor
  key (`C-] M-x`). The question about a port is a message that names these keys, not a
  separate hint line, and it stays until answered (no 30 second fade).
- **Copy mode** is a row cursor and a mark over the screen and scrollback, not a buffer:
  it moves by rows and pages and copies whole rows (`w`). `C-] C-y` (paste) and `C-] RET`
  (open the link under the cursor) are not built; a click opens a link.
- **Ended.** The last screen moves up one row and the line is drawn in the last row in the
  muted face: `<how it ended> — q closes`; `r` (run again) is not built.
- **Tab** is `❯ ` and the program's title, else the buffer's name. The status line has no
  `TERM` segment: the `⏸ copy` and `⇧ N` marks are drawn at the top right of the terminal.
- **Mouse.** A click goes to a program that asked for the mouse (SGR form, or the old form
  within 223 cells); a drag, release and motion are not sent. The wheel is sent to such a
  program as buttons 64 and 65; else it scrolls. Shift is left to the terminal client's own
  selection; the window has no selection of a terminal's text but copy mode.
- **Links** are `http(s)` text found in the rows on view, underlined; a click asks where to
  open it (Vyne's browser or the system's), as `open-link` does.
