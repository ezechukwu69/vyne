# Repeat maps

After a command that belongs to a repeat map, that map's keys work on their own, with no
prefix, until you press any other key. That key is then taken as it always is. This is
Emacs's `repeat-mode`.

For example, `C-x o` moves to the next window; after it, `o` moves on again and `O` goes
back, so `C-x o o o` goes three windows on. Pressing `x`, or anything else, ends the
map and types or does what `x` always does.

While a map is active the echo area says which keys it takes, such as
`Repeat with O, o`; it goes with the next key.

| Map | Entered by | Keys |
|---|---|---|
| `windows` | `other-window`, `other-window-backward` | `o` next window, `O` the one before |
| `resize` | `enlarge-window`, `shrink-window`, `enlarge-window-horizontally`, `shrink-window-horizontally` | `^` taller, `v` shorter, `}` wider, `{` narrower |
| `undo` | `undo`, `undo-redo` | `u` undo, `r` redo |
| `buffers` | `next-buffer`, `previous-buffer` | `<right>` next, `<left>` previous |

Any command bound in a map enters it when it is run by its keys, such as `C-x o`; run
from `M-x` or a script it does not.

## What it leaves alone

A map does not work in a prompt, a search, a menu, in Evil's states (where the
letters are commands of their own; Evil's Emacs state is as Emacs), or while keys are
read for a command. A live terminal takes its keys first. `C-g` ends a map, as any key
does.

Turn it off with `(set-setting! 'repeat-mode #f)`, or on again with `#t`; it is on by
default.

## Your own

```scheme
(define-repeat-map! "scroll"
  (list (list "n" "next-line") (list "p" "previous-line")))
```

Each key is bound in the keymap `repeat:scroll`, so `bind-key-in` and `unbind-key-in`
change a map too, and any command bound there enters it. See
[`define-repeat-map!`](reference/keys.md).
