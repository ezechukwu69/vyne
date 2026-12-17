# Windows

A window shows one buffer. The [window on screen](gui.md) can be split into several, so
that two buffers, or two places in one, are in sight at once.

| Keys | Does |
|---|---|
| `C-x 2` | Splits the window in two, one above the other |
| `C-x 3` | Splits it side by side |
| `C-x o` | Moves the keyboard to the next window, left to right and top to bottom |
| `C-x O` | Moves the keyboard to the window before this one (in Evil, `C-w W`) |
| `C-x 0` | Closes this window, giving its room to its neighbour |
| `C-x 1` | Closes every other window |
| `C-x ^` | Makes this window a line taller |
| `C-x }`, `C-x {` | Makes this window wider, or narrower, by a percent of the width it shares |
| `C-x +` | Gives every window the room its split was made with again |
| `C-x b` | Shows another [buffer](buffers.md) in this window |
| `C-x 4 b` | Shows a buffer in another window and moves there |
| `C-x 4 C-f`, `C-x 4 f` | Opens a file in another window and moves there |
| `C-x 4 q` | Closes a window that a [rule](display-rules.md) made, or shows what this one showed before |
| `C-x w p` | Puts the [popup](display-rules.md#popups) away, or brings it back |
| `C-x w n` | Brings up the next popup |

With an [argument](editing.md), `C-x o` moves that many windows on, and back if it is
negative. `C-x ^`, `C-x }` and `C-x {` resize by that many lines or percent, and the
other way if it is negative. The keys that open something in another window split this
one if there is only one. A [display rule](display-rules.md) can say which other window
it is.

`C-x w u` pops a panel or window out as a floating popup, and `C-x w d`
[docks it back](display-rules.md#popping-out-and-docking).

[Panels and popups](display-rules.md) are resized with the same commands while the
keyboard is in them. In a floating popup `C-x }` counts percent of the width of the
room, from a fifth of it to all of it, and in the graphical app you can drag any of its
edges, which moves the opposite one too. A popup keeps the size it
was given when it is put away and brought back; a panel that is closed is made again at
its rule's size.

Most of these have no Emacs keys; run them with `M-x`. Horizontally is width and
vertically is height. [Evil](evil.md) has Vim's keys for some.

| Command | Does |
|---|---|
| `maximize-window` | Gives this window all the room it can have, both ways |
| `maximize-window-horizontally`, `maximize-window-vertically` | As wide, or as tall, as it can be |
| `minimize-window` | Leaves this window the least room, both ways |
| `minimize-window-horizontally`, `minimize-window-vertically` | As narrow, or as short, as it can be |
| `balance-windows` (`C-x +`) | Gives every window, panel and popup the share it was made with: a half for a split, unless a [display rule](display-rules.md) said otherwise |

Maximizing takes room from every window beside this one that way, and each keeps a
little. Minimizing gives the room to the nearest one. No window is closed, so
`balance-windows` undoes either.

Clicking in a window gives it the keyboard, and the mouse wheel scrolls the window under
the pointer.

## A width in columns

`M-x set-window-width` asks how many columns of text this window is to show, or takes
the number from an [argument](editing.md), such as `C-u 80`. It moves the division beside
the window, of a [panel or popup](display-rules.md) too. Each part
keeps some room: neither side of a division is given less than a twentieth of it. It
works in the [window on screen](gui.md), which says how wide windows are; the
command-line client does not.

In [Scheme](scheme.md), `window-width` gives a window's columns and `set-window-width!`
sets them, so a command can widen a window by ten:

```scheme
(define-command 'widen-by-ten 'windows
  "Make this window ten columns wider."
  "M-x w i d e n - b y - t e n RET"
  (lambda (cx)
    (define wide (window-width cx (current-window cx)))
    (when wide (set-window-width! cx (+ wide 10)))))
```

A [display rule](display-rules.md#sizes) can ask for a window of so many columns or
lines.

## Resizing with the mouse

In the [window on screen](gui.md), drag a division to move it:

- Between windows one above the other, drag the status line between them. It moves by
  whole lines. Where status lines are [hidden](status-line.md), drag the line left in
  its place.
- Between windows side by side, drag the line between them.

This resizes [panels and popups](display-rules.md) at an edge too. Each part keeps some
room, and `balance-windows` (`C-x +`) takes the division back. A floating popup cannot
be dragged.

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
`delete-other-windows!`, `other-window!`, `use-other-window!`, `select-window!`,
`resize-window!`, `set-window-width!`, `maximize-window!`, `minimize-window!`,
`balance-windows!` and `quit-window!`, and look at them with `window-ids`,
`current-window`, `window-buffer`, `window-height` and `window-width`
([reference](reference/windows.md)). For example, in your [init
file](configuration.md#the-init-file), a command that opens the messages beside what you
are reading:

```scheme
(define-command 'messages-beside 'windows
  "Show the messages in another window."
  "M-x m e s s a g e s - b e s i d e RET"
  (lambda (cx)
    (use-other-window! cx)
    (display-buffer cx "*messages*")))
```

## Limits

- Windows you split start as halves; a [display rule](display-rules.md) can give a new
  one another share.
- Balancing goes back to the shares splits were made with. It does not even out several
  windows in a row: three made by splitting twice are a half and two quarters.
- A window needs five lines to be split one above the other. There can be 16 at most.
- [Help](help.md) and other lists replace the buffer in the window you are in, unless a
  [display rule](display-rules.md) says otherwise.
- A prompt or list at the bottom covers the lowest lines of text, which may hide a small
  window.
- The [command-line client](running.md) shows only the window that has the keyboard.
- A session's windows end with it; [workspaces](workspaces.md) keep how they were for
  the next.
