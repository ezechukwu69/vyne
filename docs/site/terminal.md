# The terminal

`vyne tui` shows Vyne in a terminal. It is a **basic** client, like [the window](gui.md):
it draws the same panes, status lines, prompts and menus from the same server, and takes
keys, the mouse and paste. Keep copies of anything you edit with it.

```sh
cargo build --release -p vyne-cli
target/release/vyne tui notes.txt
```

It starts a server if none is running, as the window does, and prints the session's number
on leaving. `C-x C-c` leaves. Over SSH to the server's machine it uses the same local
socket. A window and a terminal can be attached to one server, each in its own session;
a second client on the *same* session replaces the first.

| Option | Does |
|---|---|
| `--socket PATH`, `--session N` | As for the window |
| `--colours auto\|24bit\|256\|16\|none` | The colour depth; `auto` reads `COLORTERM` and `TERM`, and `NO_COLOR` turns colours off |
| `--appearance light\|dark` | Which of the theme's looks; `COLORFGBG` says by default, else dark |
| `--theme-background` | Paint the theme's background; by default the terminal's own shows |

## Keys

A terminal cannot report every key. Without the
[kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/) (kitty,
Ghostty, WezTerm, foot, Alacritty and recent iTerm2 speak it; Terminal.app does not;
tmux only if set up to pass it on), these pairs send the same bytes and Vyne sees the first:

| Sent as | Also | What to do |
|---|---|---|
| `TAB` | `C-i` | Evil's `C-i` (jump forward) needs the kitty protocol or another key |
| `RET` | `C-m` | |
| `ESC` | `C-[` | Evil binds both |
| `C-SPC` | `C-@`, `C-2` | Some terminals send nothing for it: bind another key |
| `C-_` | `C-/`, `C-7` | Undo works with either |
| `C-<digit>`, most `C-<punctuation>` | | Often nothing is sent: rebind |

- **Meta.** Terminal.app: Settings, Profiles, Keyboard, "Use Option as Meta key". iTerm2:
  Profiles, Keys, "Esc+" for Left Option. tmux needs `extended-keys on` for more than the basics.
- **Escape.** Where the kitty protocol is not spoken, a lone `Esc` is told from Meta+key by what
  arrives with it. `Esc` followed at once by a key is read as that key with Meta, so
  `Esc x` is `M-x`. Over a slow link the two bytes can be split: with Emacs keys that gives
  `Esc` then `x`; with Evil it leaves insert state and then runs `x`, as Vim does.
- **Not available.** Function keys, Insert, Shift+Tab and keypad keys have no name in Vyne's
  keys, in the window either.

## Copy mode in a terminal window

In a terminal window (`terminal`), `C-] [` starts copy mode. A block cursor, drawn in the
theme's cursor face, starts where the program's cursor is, and the program gets no keys until
you leave. It works by keyboard alone, in the window and in `vyne tui`.

| Keys | Do |
|---|---|
| `h` `j` `k` `l`, arrows, `C-p` `C-n` | Move by a cell or a row |
| `w` `b` `e`, `W` `B` `E` | By word, and by WORD (only blanks end one) |
| `0` `^` `$` | To the start, the first non-blank and the end of the row |
| `gg` `G` | To the oldest row of the scrollback and to the last row |
| `H` `M` `L` | To the top, the middle and the bottom of the view |
| `C-u` `C-d`, `C-b` `C-f` | By half a page and by a page; the view goes with the cursor |
| a number before a key | Do it that many times: `5j` |
| `v` `V`, `SPC` | Select characters or rows from here to the cursor (`SPC` is `v`); the same key again takes it off |
| `y`, `RET`, `M-w` | Copy the selection (or the row the cursor is on) to the clipboard and leave |
| `/` `?`, then text and `RET` | Search forward or back through the scrollback and the screen; it is not case sensitive unless the text has a capital |
| `n` `N` | The next match in the same direction, or the other |
| `ESC` | Takes the selection off; with none, leaves |
| `q`, `C-g`, `C-]` | Leave |

Moving past the top or the bottom of the view scrolls it into the scrollback, and the
window says how far back it is (`⏸ copy ⇧ 12`). Copy mode reads the text as it was on
entering it; what the program prints meanwhile is seen after leaving.

## Jumping between prompts

A shell can mark where each prompt begins by printing `ESC ] 133 ; A` followed by `BEL` (or
`ESC \`), the semantic prompt mark of OSC 133. The terminal records the row each one is on,
and the marks follow their rows into the scrollback (the last 5000 are kept; none are
recorded on the alternate screen, where a full-screen program runs).

| Keys | Do |
|---|---|
| `C-] p`, `terminal-previous-prompt` | Scroll the view so the previous prompt is at its top |
| `C-] n`, `terminal-next-prompt` | The same for the next prompt; past the last, back to the live screen |
| `[[` and `]]` in copy mode | Move the copy cursor to the previous and the next prompt's row |

The keys `C-c C-p` and `C-c C-n` are not used: in a live terminal every key but `C-]`
goes to the program, which may read them.

Which shells print the marks:

- **fish** 4.0 and later print them by themselves.
- **bash**: put the mark at the start of the prompt, in `~/.bashrc`:
  `PS1='\[\e]133;A\a\]'"$PS1"`.
- **zsh**: in `~/.zshrc`, `precmd() { print -Pn '\e]133;A\a' }`.
- The shell integration scripts of kitty, WezTerm and Ghostty print them too, where the shell
  loads one.

With none of these there are no marks, and the keys leave the view where it is.

## When the program ends

When the shell or program of a terminal ends, a line is drawn at the bottom of its window, not
written into its scrollback: `Process exited 0 — q closes, r runs it again`, `Process exited 2 …`,
or `Process ended by signal 9 …`. It is green for a success and red for anything else. The status
line shows the same as a chip in place of the mode (`exited 0` in the success face, `exited 2` in
the error one).

## Mouse and paste

Clicks focus a window, choose a prompt candidate, switch tabs (the `×` closes) and workspaces, and
run what is offered beside a line, a diff's heading or a place that compiling names. The wheel
scrolls the window under it, and dragging the line between two windows moves it. Shift with
the mouse is left to the terminal, for its own selection. A click in the text puts the cursor there (the `Click` request), in the window too. In a
read-only buffer, a click on a web address asks where to open it, as Enter there does. A
right click opens the context menu (`context-menu`) at the place clicked.

Paste is bracketed, so a paste is text and not keys.

## The clipboard

Killing text writes it to the terminal's clipboard with OSC 52, which also reaches your own
clipboard over SSH. Most terminals allow it; some need it turned on (iTerm2: "Applications in
terminal may access clipboard"), and tmux needs `set-clipboard on`. Reading is never done, so
the system clipboard is not pasted from by `C-y`: use the terminal's paste.

## Settings

Every setting has one of three outcomes in the terminal. A terminal chooses its own font,
its own cell size and its own window, so what is about those is ignored.

| Settings | In the terminal |
|---|---|
| `font-family`, `font-size`, `font-weight`, `font-style`, `font-features`, `font-fallbacks`, `ligatures`, `line-height`, `text-scale`, `text-rendering`, `interface-font-family`, `interface-font-size` | Ignored: the terminal's own font applies. A face's weight and italics are asked of the terminal as bold and italic |
| `window-width`, `window-height`, `window-opacity`, `window-blur`, `window-padding`, `title-bar` | Ignored: the terminal's window is the terminal's |
| `spacing`, `border-width`, `popup-radius`, `menu-row-height`, `status-line-height`, `message-area-height`, `scrollbar`, `prompt-position` | Ignored: they size things in pixels; a row is one cell high and the prompt is below the windows |
| `cursor-shape`, `cursorline`, `cursorline-unfocused`, `line-numbers`, `margin-width`, `show-whitespace`, `workspace-label` | Used |
| `status-line`, `tab-line`, `workspace-line`, `which-key`, `git-indicators`, `diagnostic-*-sign` | Used, decided by the server |
| `smooth-scrolling` | Not drawn: the terminal scrolls by whole lines |
| `cursor-blink`, `indent-guides` | Not drawn: the terminal's cursor blinks as it is set to, and guides are not drawn |
| Colours (the theme's) | Reduced to the terminal's depth: 24-bit, the nearest of 256, or the nearest of the 16 |
| Background | The terminal's own, unless `--theme-background` |
| All the others (editing, completion, language servers, Evil, saving, projects and so on) | The same as in the window: the server holds them |

## Programs in a Vyne terminal

A program that runs in one of Vyne's own terminals (`project-shell`, an agent's terminal) may
ask for the [kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/):
`CSI > flags u` pushes flags, `CSI < n u` pops them, `CSI = flags ; mode u` sets them and
`CSI ? u` asks what is in force. The main and the alternate screen keep their own, a reset
clears them, and each terminal has its own, so switching buffers changes nothing in another.

| Flag | What Vyne sends |
|---|---|
| 1 disambiguate | Esc, Control and Alt chords, and Enter, Tab and Backspace with a modifier, as `CSI code ; modifiers u`; modified arrows, Home, End, Delete and Page keys as `CSI 1 ; modifiers A` and the like |
| 2 event types | `:2` for a repeat and `:3` for a release, of keys sent as escape codes (Enter, Tab and Backspace release only with flag 8) |
| 4 alternate keys | the shifted key beside the key, as `97:65` |
| 8 all keys | every key as an escape code, plain typing too |
| 16 text | with 8, the character typed |

Shift is part of the report, so `C-i` is not Tab, `C-S-a` is not `C-a` and `S-RET` is not Enter;
the editor's own bindings are unchanged by it.

Not sent: modifier keys pressed alone, Super and the lock keys, the base layout key, and the
keys Vyne has no name for (F-keys, Insert, keypad). Shifted punctuation is read as on a US
keyboard. Text from an input method or a paste stays text. In a terminal client:

- what the outer terminal cannot tell apart cannot be passed on: Shift with Control, repeats
  and releases need it to speak the protocol itself;
- plain typing has no releases.

OSC 8 links to web addresses are clickable under both emulators; the question shows the
link's target, not its text.

## Limits

- Terminal windows (M22) are drawn in cells, as the program makes them; the browser (M12)
  is not there yet, and is to show a box saying it cannot be shown. [Pictures](images.md) are drawn where the
  terminal speaks the Kitty graphics protocol (PNG only), and described elsewhere.
- Characters take the width the terminal's table gives, while the server wraps wide ones by
  Unicode block, so a line of wide characters may be cut short.
- A paste that never ends (a terminal that does not send the closing mark) is waited for.
- The tab line is two rows high, as the protocol has it.
- Tested here against a server and on a pseudo-terminal; use in Ghostty, iTerm2, Terminal.app,
  tmux and over SSH has not been checked.
