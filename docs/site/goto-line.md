# Going to a line

**Vyne has no window yet.** This can be tried through the
[command-line client](running.md).

Press `M-g g` (or `M-g M-g`), type a line number and press `RET`. Lines count from 1.

| You enter | The cursor goes to |
|---|---|
| A line number | The start of that line |
| 0 or less | The start of the buffer |
| More than there are lines | The end of the buffer |
| Anything else, or nothing | Nowhere: you are told, and asked again |

`C-g` closes the question. If the buffer ends with a line break, the empty line after it
counts as a line.

A number given first (`C-u 12 M-g g`) is the line, and nothing is asked.

The place you left is marked, so `C-x C-x` or `C-u C-SPC` takes you back (see
[killing and yanking](killing.md)). If you were selecting with `C-SPC`, the mark stays where
it is and the selection reaches to the new line. With several cursors, only the primary
one remains.

The window moves only as far as needed to show the line. Unlike Emacs, the line is not
centred, no number near the cursor is offered as the answer, and no `Mark set` message
appears.
