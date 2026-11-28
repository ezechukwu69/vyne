# Searching

**Vyne has no window yet.** Searching can be tried through the
[command-line client](running.md), which prints what a search has come to and where in the
lines shown it finds. No client draws the matches yet.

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

## What is not there yet

Matches cannot span lines. There is no word search, `C-w` to take words from the buffer,
query replace or list of all matches. A complicated regular expression can take a few
seconds; `C-g` gives up at once, though your next search may wait for the old one to
finish.
