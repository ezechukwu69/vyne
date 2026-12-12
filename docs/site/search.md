# Searching

Searching can be tried in the [window](gui.md), which highlights what a search
finds, or through the [command-line client](running.md), which prints what it has come to
and where in the lines shown it finds.

Press `C-s` and type. The cursor moves to the next match as you go.

| Press | To |
|---|---|
| `C-s` | Search forward; again, go to the next match |
| `C-r` | Search backward; again, go to the match before |
| `C-M-s`, `C-M-r` | The same with a regular expression |
| `DEL` | Take back your latest change to the search |
| `RET` | Stop here, marking where you began |
| `C-g` | Go back to where you began |
| `M-p`, `M-n` | Bring back an earlier or later search string |
| `M-r` | Switch between plain text and regular expression |
| `M-c` | Switch whether capitals have to match |

Pressing `C-s` or `C-r` before typing anything brings back your last search string at the
second press. Any other key ends the search where it is and then does what it normally
does.

## Failing and wrapping

When nothing further matches, the search says it is **failing** and the cursor stays at the
last match. Press `C-s` (or `C-r`) again to go on from the other end of the buffer; it then
says it has **wrapped**. While it is failing, `C-g` takes you back to the last match instead
of ending the search.

## Capitals

A search string without capitals matches either case: `two` finds `Two`. Type a capital and
only the same case matches. `M-c` switches this by hand.

## Selections

If you are selecting (after `C-SPC`), the search extends the selection. With several
cursors, searching keeps the main one; `C-g` brings the others back.

## Lines that match

`M-s o` (`occur`) asks for a regular expression and lists the lines of the buffer it
matches, with their numbers, in another window. With text selected it is there to begin
with. In the list:

| Press | To |
|---|---|
| `RET` | Go to the line in its buffer |
| `o` | The same, in another window |
| `n` `p` | Move down or up the list |
| `g` | List the lines again, as the buffer is now |
| `q` | Leave the list |

Lines are gone to by the number they had when they were listed, so press `g` after a
change that moves them. At most 10,000 are listed. To look through a whole project, see
[searching a project](project-search.md).

## What is not there yet

Matches cannot span lines. There is no word search or `C-w` to take words from the buffer. A complicated regular expression can take a few
seconds; `C-g` gives up at once, though your next search may wait for the old one to
finish.
