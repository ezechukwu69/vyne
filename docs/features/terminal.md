# Embedded terminal

Status: built; the full emulator is the optional `ghostty` feature; see
[decision 0030](../decisions/0030-embedded-terminal.md) and the
[design](../design/terminal.md). A shell or other program runs on a pseudoterminal and
its screen is shown in a window.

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
| Drawing | `vyne-tui/src/draw.rs` (`Painter::terminal`) |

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
- Scrollback is kept on the server and its length is on the wire, but it is not yet
  shown: copy mode is to show it as a read-only buffer.
- Output is read at most every 16 ms and a program that prints faster waits at its full
  terminal.
