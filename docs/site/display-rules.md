# Where buffers open

A buffer you ask for, such as a file you open or a help page, normally replaces what the
window you are in shows. Display rules change that for the buffers you choose. Put them
in your [init file](configuration.md#the-init-file):

```scheme
;; Help in the lower third, leaving the keyboard where it is.
(display-rule! "help" (list "name" "*help*") (list "split-below") 33 #f)

;; Log files beside what you are reading, with the keyboard.
(display-rule! "logs" (list "pattern" "\\.log$") (list "other-window") #f #t)
```

To try a rule without restarting, [run it](live.md) as you would any other Scheme.

## A rule

```
(display-rule! name match places size focus)
```

| Part | Means |
|---|---|
| name | A rule with the name of an earlier one replaces it, in the same position |
| match | Which buffers the rule is about |
| places | Where to show them, tried in order |
| size | The percent of the room a new window gets, from 1 to 99, or `#f` for half |
| focus | `#t` to move the keyboard to the window, `#f` to leave it |

The match is one of:

| Match | Buffers |
|---|---|
| `(list "name" "*help*")` | The one of that name |
| `(list "pattern" "\\.log$")` | Those whose names a regular expression matches somewhere |
| `(list "mode" "help-mode")` | Those with that [mode](modes.md) |
| `(list "any")` | All |
| `(lambda (cx name) ...)` | Those the procedure returns true for |

The places are:

| Place | Window |
|---|---|
| `"this-window"` | The one you are in |
| `"reuse-window"` | One that shows the buffer already |
| `"other-window"` | The next one, split off if there is only one |
| `"split-below"` | A new one under this one |
| `"split-right"` | A new one beside this one |

The last three go to a window that shows the buffer already, if there is one.

## Which rule counts

The newest rule is looked at first, and the first that matches decides. Vyne has one rule
of its own, `"default"`, which matches everything and keeps to this window. Replace it to
change what happens to every buffer no other rule matches:

```scheme
(display-rule! "default" (list "any") (list "other-window") #f #t)
```

`(remove-display-rule! "help")` takes a rule away.

## When a place cannot be had

A window needs five lines to be split one above the other, there can be 16 windows, and
the [command-line client](running.md) shows only one. A place that cannot be had is
passed over for the next, and if none is left the buffer is shown in the window you are
in.

## Closing

`q` in help, and `C-x 4 q` anywhere, close a window that a rule made for the buffer in it,
and put the keyboard back where it was. In any other window they show what it showed
before. Killing the buffer also closes a window made for it. A window that is emptied by
a kill is not given a buffer that a rule never shows in "this-window".

## From a task

What a [task](tasks.md)'s command shows never takes the keyboard, whatever the rule says,
and never replaces what your window shows.

## Other windows

`C-x 4 b` and `C-x 4 f` always use a window other than yours and move there. A matching
rule that names another place decides which.

## Limits

- A procedure is asked only when a command shows a buffer with `display-buffer`. A file
  being opened, a window being filled after a kill and the buffer `write-file` asks about
  follow the rules that match by name, pattern, mode or `"any"`.
- A [hook](modes.md) due for a buffer shown without the keyboard runs when the keyboard
  first goes to that window.
- There is no panel that stays at an edge of the screen.
- [`set-display-buffer-function!`](reference/buffers.md) changes what `display-buffer`
  does, not how files being opened are shown.
