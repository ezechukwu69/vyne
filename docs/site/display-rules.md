# Where buffers open

A file you open replaces what the window you are in shows. What Vyne writes for you to
read, such as help, comes up in a popup over your windows. Display rules say which goes
where, and you can change it for the buffers you choose. Put rules in your
[init file](configuration.md#the-init-file):

```scheme
;; Help in the lower third, leaving the keyboard where it is.
(display-rule! 'help (list 'name "*help*") (list 'split-below) 33 #f)

;; Log files beside what you are reading, with the keyboard.
(display-rule! 'logs (list 'pattern "\\.log$") (list 'other-window) #f #t)
```

To try a rule without restarting, [run it](live.md) as you would any other Scheme.

## Where Vyne's buffers go

| Buffer | Where | The keyboard |
|---|---|---|
| [`*help*`](help.md), `*messages*`, `*language-server-log*`, `*candidates*` | A [popup](#popups) at the bottom | Moves there |
| [`*documentation*`](language-servers.md), `*file changes*` | A popup at the bottom | Stays |
| `*server changes*`, `*zed-theme*` | Right of your window, or below; a popup at the bottom if no window can be taken | Moves there |
| `*markdown preview*` | The same | Stays |
| [`*compilation*`](processes.md) | A popup at the bottom, 30 percent high | Moves there |
| [`*explorer*`](explorer.md) | A panel at the left | Moves there |
| Files, directories, `*scratch*` and all else | The window you are in | Stays with it |

These hold however the buffer is shown, so switching to `*messages*` by name brings up its
popup too.

## How many windows

Showing a buffer comes to two windows at most; panels and popups do not count. Set another
number, from 1 to 16:

```scheme
(set-setting! 'window-limit 3)
```

At that many, a buffer meant for a window of its own takes one there is:

- Never the first window, at the left or the top. It is yours: only what you open or
  switch to in it, or a rule that says `"this-window"`, replaces what it shows.
- One made for a buffer before one you split off, and one without the keyboard before
  yours.
- Not the one you are in, if the rule leaves the keyboard where it is. The rule's next
  place is tried instead.

The limit is not on you: `C-x 2` and `C-x 3` split as often as there is room.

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
| `"other-window"` | One that is neither yours nor the first, split off if there is none |
| `"split-below"` | A new one under this one |
| `"split-right"` | A new one beside this one |
| `"panel-left"`, `"panel-right"`, `"panel-top"`, `"panel-bottom"` | The [panel](#panels) at that edge |
| `"popup-left"`, `"popup-right"`, `"popup-top"`, `"popup-bottom"` | A [popup](#popups) at that edge |
| `"popup-float"` | A popup floating over the other windows |

All but the first two go to a window that shows the buffer already, if there is one.

Besides those, one place may be `"workspace:NAME"`, which shows the buffer in that
[workspace](workspaces.md#sending-buffers-to-a-workspace), made if there is none.

## Panels

A panel is a window kept at one edge, for something you want to stay in view:

```scheme
(display-rule! 'log-panel (list 'pattern "\\.log$") (list 'panel-bottom) 25 #f)
```

There is one panel at each edge, which shows whatever is put there last. The size is the
percent of the room for it, 25 if `#f`. Panels at the top and bottom reach across those
at the sides.

Panels stay where they are while you split and close the other windows: `C-x 1` keeps
them. A panel cannot be split or be the only window. Close one with `C-x 0` in it, or
`q` where `q` quits. `C-x o` reaches panels as it does other windows.

## Popups

A popup is a window for something you look at and put away. Choose which buffers are
popups, and how each comes up, by name, pattern, mode or procedure:

```scheme
;; Help floats over your text and takes the keyboard.
(display-rule! 'help-popup (list 'name "*help*") (list 'popup-float) 60 #t)

;; Messages come up at the bottom and leave the keyboard where it is.
(display-rule! 'messages-popup (list 'name "*messages*") (list 'popup-bottom) #f #f)
```

| Press | To |
|---|---|
| `C-g` | Put the popup away, when there is nothing else to cancel |
| `q` | Put it away from inside, where `q` quits, as in help |
| `C-x w p` | Put the popup away, or bring back the one up last |
| `C-x w n` | Bring up the next popup |

Putting a popup away keeps its buffer. Every buffer that has come up as a popup takes its
turn with `C-x w n`, until the buffer is killed. A popup brought up with these keys takes
the keyboard.

One popup is up at a time; another takes its place. A popup shows only its own buffer:
if you open or switch to another from inside it, the popup is put away and the buffer is
shown in the window you came from. `C-x 0` in a popup and `C-x 1` outside it put it away
too. It cannot be split.

`C-g` first cancels what is under way: a command that is running, a prompt, a search, a
menu, keys of a sequence, an argument, a selection or extra cursors. The next `C-g` puts
the popup away.

The size of a popup at an edge is a percent of the room, 30 if `#f`. A floating popup's
is the percent of the lines it is high, 60 if `#f`; it is four fifths as wide as the
window. Where a client cannot draw a floating popup, it comes up at the bottom.

## Which rule counts

The newest rule is looked at first, and the first that matches decides. Vyne's own are
those of [the table above](#where-vynes-buffers-go): `"help"`, `"server-changes"`,
`"zed-theme"`, `"candidates"`, `"documentation"`, `"markdown-preview"`, `"messages"`,
`"language-server-log"`, `"file-changes"` and `"explorer"`. To have help in your window
again:

```scheme
(display-rule! 'help (list 'name "*help*") (list 'this-window) #f #t)
```

`"default"` matches everything else and keeps to this window. Replace it to change what
happens to every buffer no other rule matches:

```scheme
(display-rule! 'default (list 'any) (list 'other-window) #f #t)
```

`(remove-display-rule! 'help)` takes a rule away.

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
rule that names another place decides which. Since you asked, the first window may be the
one, and the limit does not hold.

## Limits

- A procedure is asked only when a command shows a buffer with `display-buffer`. A file
  being opened, a window being filled after a kill and the buffer `write-file` asks about
  follow the rules that match by name, pattern, mode or `"any"`.
- A [hook](modes.md) due for a buffer shown without the keyboard runs when the keyboard
  first goes to that window.
- A [resized](windows.md) panel is made at its rule's size again once it has been
  closed. A floating popup's width cannot be chosen.
- [`set-display-buffer-function!`](reference/buffers.md) changes what `display-buffer`
  does, not how files being opened are shown.
