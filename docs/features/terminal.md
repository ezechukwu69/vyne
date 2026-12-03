# Embedded terminal

Status: built; the full emulator is the optional `ghostty` feature; see
[decision 0030](../decisions/0030-embedded-terminal.md) and the
[design](../design/terminal.md). A shell or other program runs on a pseudoterminal and
its screen is shown in a window.

## Using it

`M-x terminal` (or `C-x p s` in a project) starts your shell, `$SHELL`, in the directory
file names are asked in, in a buffer of its own: `*terminal*`, `*terminal<2>*` and so on.
The window and the terminal client both draw it; the window uses the editor's font.

| Key | Does |
|---|---|
| anything | goes to the program |
| `C-]` | the escape key: the next key is an editor key (`C-] M-x`, `C-] C-x o`) |
| `C-] C-]` | sends `C-]` to the program |
| `C-] [` | copy mode (below) |
| `C-] 1`, `2`, `3` | answer the oldest question about a port: embedded browser, system browser, no |
| `C-] k` | hang up the program |
| `C-] C-y` | paste the latest kill into the program (taking the system's clipboard first, as `C-y` does) |
| `q` | once it has ended, closes the buffer |
| `r` | once it has ended, runs the same command again in the buffer |

The wheel scrolls back through the scrollback (10,000 rows), unless the program asked
for the mouse, which is then told of the wheel. Typing returns the view to the program.
New output leaves a scrolled view on the text it shows. A click, the release of the
button and a drag that follows it (the `Mouse` request) are sent to a program that asked
for the mouse, as far as it asked (1000 clicks, 1002 drags, 1003 every move; moves with no
button held come from the window only); otherwise a click on a web address (`http` or `https` text, drawn
underlined) asks where to open it. Shift with the mouse is left to the terminal (the
terminal client) or not used (the window).

**Copy mode** keeps its own cursor row: `up`/`down` (`k`/`j`, `C-p`/`C-n`) move it and scroll
at the edges, `PageUp`/`PageDown` a screen, `g`/`G` the ends, `SPC` or `v` mark a row, `w`
(`y`, `M-w`, `RET`) copy the marked rows up to the cursor (or the cursor's row) to the kill
ring and the clipboard and leave, `q` leaves. The view is drawn with a `⏸ copy` label at its
top right and the marked rows highlighted.

When the program ends, the window keeps its last screen, moved up a row, and says under
it why (`... — q closes, r runs it again`). The tab is `❯` and the title the program set, else the buffer's name.

### Sessions of Rex

Where Rex is installed (its `rex` command on the `PATH`, else in `Rex Beta.app` or
`Rex.app` in `/Applications` or `~/Applications`), `M-x rex-sessions` lists its sessions
by label and short ID (`rex ls`). For the one chosen it offers to show it in the Rex app
(`rex do session.select`, which Rex refuses unless its Remote Control setting is on, and
Vyne says what Rex answered) or to copy the screen and scrollback of its focused pane
into a buffer `*rex <label> (<id>)*` (`rex capture`). Rex has no command that attaches a
terminal to a session, so Vyne does not run one inside its own terminals. Without Rex the
command says it is not installed. It is written in Scheme (`rex.scm`).

## Using it from Scheme

```scheme
(start-terminal! cx "*terminal*" (list "/bin/zsh") "/Users/me" "")
(display-buffer cx "*terminal*")
```

The buffer is read-only to everything but Vyne. While the program runs, **every key goes
to it** at once, without waiting for Scheme, except the escape key `C-]`, which starts a
key sequence for the editor's keymaps. `send-to-process!` pastes text,
`signal-process!` and `kill-process!` work as for other processes (a kill hangs up the
terminal and, after a second, kills what is left). The command named as `then` is run
when it ends, as for `start-process!`.

## Where things live

| Part | Where |
|---|---|
| Screen model, built-in emulator, key encoding, bracketed paste, port finder | `vyne-core/src/terminal.rs` |
| Terminal as a process of a buffer; keys, sizes, ports | `vyne-core/src/editor/processes.rs` |
| Ghostty emulator (feature `ghostty`) | `vyne-server/src/ghostty.rs`, `scripts/ghostty.sh` |
| Pseudoterminal, threads, snapshots, the wire form | `vyne-server/src/terminals.rs` |
| Helper that starts the program (`vyne __pty-exec`) | `vyne_server::terminal_helper`, called first in every binary's `main` |
| Wire | `TextWindow::terminal` (`TermScreen`, `TermRun`), sent to clients that declare `terminal` |
| Faces and colours both clients share | `vyne-client/src/term.rs` |
| Drawing | `vyne-tui/src/draw.rs` (`Painter::terminal`), `vyne-gui/src/app/terminal.rs`; pieces, state label and ended line in `vyne-client/src/term.rs` |
| Keys, copy mode, port answers | `vyne-core/src/editor/processes.rs` (`terminal_key`); copy, scroll, click and links in `vyne-server/src/terminals.rs` |
| Tests with a real shell | `crates/vyne-server/tests/terminal.rs` (run it with and without `--features ghostty`) |

## What a program cannot do

Its output only changes the screen, a cleaned title (control and bidirectional characters
removed, 200 characters) and the modes of `Modes`. OSC 52 (clipboard), links, and every
other string are dropped; the only things written back are the cursor position report
and the device attributes, in fixed forms. No Scheme and no editor command is reachable
from output. Pasted text has the end of a bracketed paste removed from it.

## Limits

- The built-in emulator keeps no scrolling regions and no Kitty keyboard protocol and puts
  every character in one cell; full screen programs need the Ghostty emulator:
  `eval "$(scripts/ghostty.sh env)"` after `scripts/ghostty.sh prepare` (once, needs Zig
  0.15.2 and the network), then `cargo build --features ghostty`.
- Copy mode copies whole rows that are on view when `w` is pressed (a mark that has
  scrolled out of view is held to the first or last row). It is not a buffer: search and
  region commands are not there.
- A click needs no modifier key to open a link, as the clients' clicks carry none.
  A wide character takes one cell in the drawing of a link's underline.
- OSC 8 links are links only when their target is an `http` or `https` address of at most
  1000 bytes with no spaces or control characters; others are plain text. Asking where to
  open one shows the target, as the text a program prints can say anything. A screen keeps
  256 of them until it is reset. Ghostty's emulator does not hand them over yet, so there
  only text addresses are links.
- The keyboard protocols a program asks for (Kitty's) are not spoken; the keys sent are
  the classic ones.
- Output is read at most every 16 ms and a program that prints faster waits at its full
  terminal.
