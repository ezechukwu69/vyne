# Windows

A window shows one buffer. The [window on screen](gui.md) can be split into several, so
that two buffers, or two places in one, are in sight at once.

| Keys | Does |
|---|---|
| `C-x 2` | Splits the window in two, one above the other |
| `C-x 3` | Splits it side by side |
| `C-x o` | Moves the keyboard to the next window, left to right and top to bottom |
| `C-x 0` | Closes this window, giving its room to its neighbour |
| `C-x 1` | Closes every other window |
| `C-x b` | Shows another [buffer](buffers.md) in this window |
| `C-x 4 b` | Shows a buffer in another window and moves there |
| `C-x 4 C-f`, `C-x 4 f` | Opens a file in another window and moves there |
| `C-x 4 q` | Closes a window that a [rule](display-rules.md) made, or shows what this one showed before |
| `C-x w p` | Puts the [popup](display-rules.md#popups) away, or brings it back |
| `C-x w n` | Brings up the next popup |

With an [argument](editing.md), `C-x o` moves that many windows on, and back if it is
negative. The keys that open something in another window split this one if there is only one. A
[display rule](display-rules.md) can say which other window it is.

Clicking in a window gives it the keyboard, and the mouse wheel scrolls the window under
the pointer.

## Each window's own

- Every window has its own cursor, selection, marks and scroll position, even when two
  show the same buffer. A new window starts where the one it was split from is.
- Text typed in one shows at once in every window on that buffer.
- Each remembers the buffers it has shown. When you [kill a buffer](buffers.md), every
  window that showed it goes back to its own earlier one.
- Each has a status line. The one with the keyboard has a solid cursor, the line it is on
  marked, and its buffer's name in full colour; the others show a hollow cursor.

## From Scheme

A [command](scheme.md) can arrange windows with `split-window!`, `delete-window!`,
`delete-other-windows!`, `other-window!`, `use-other-window!` and `quit-window!`
([reference](reference/windows.md)). For example, in your [init
file](configuration.md#the-init-file), a command that opens the messages beside what you
are reading:

```scheme
(define-command "messages-beside" "windows"
  "Show the messages in another window."
  "M-x m e s s a g e s - b e s i d e RET"
  (lambda (cx)
    (use-other-window! cx)
    (display-buffer cx "*messages*")))
```

## Limits

- Windows cannot be resized once made. Those you split are halves; a
  [display rule](display-rules.md) can give a new one another share.
- A window needs five lines to be split one above the other. There can be 16 at most.
- Scheme cannot list the windows or choose one except by moving on from this one.
- [Help](help.md) and other lists replace the buffer in the window you are in, unless a
  [display rule](display-rules.md) says otherwise.
- A prompt or list at the bottom covers the lowest lines of text, which may hide a small
  window.
- The [command-line client](running.md) shows only the window that has the keyboard.
- Windows last as long as their session.
