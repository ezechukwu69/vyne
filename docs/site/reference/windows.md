<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: windows

## `delete-other-windows!`

```scheme
(delete-other-windows! cx)
```

Close every other window after the command ends.

Example:

```scheme
(delete-other-windows! cx)
```

## `delete-window!`

```scheme
(delete-window! cx)
```

Close the window after the command ends, giving its room to its neighbour. The only window stays, with a message.

Example:

```scheme
(begin (split-window! cx "below") (delete-window! cx))
```

## `display-rule!`

```scheme
(display-rule! name match places size focus)
```

Declare where buffers are shown, in place of the rule of the same name, or before every other rule if there is none; the first rule that matches a buffer counts. The match is (list "any"), (list "name" name), (list "pattern" regular-expression), (list "mode" mode) or a procedure given a command's context and the buffer's name, which only display-buffer asks. The places are tried in order until one can be done: "this-window", "reuse-window" (one already showing the buffer), "other-window", "split-below" and "split-right"; the last three use a window already showing the buffer if there is one. The size is the percent of the room that a new window gets, or #f for half. With focus true the keyboard goes to the window.

Example:

```scheme
(display-rule! "help-below" (list "name" "*help*") (list "split-below") 30 #f)
```

## `last-command-recentered`

```scheme
(last-command-recentered cx)
```

Return the step the command before this one said it had scrolled around the cursor to, or #f.

Example:

```scheme
(last-command-recentered cx)
```

## `next-popup!`

```scheme
(next-popup! cx)
```

Bring up the popup after the one up, in the order they first came up and around from the last, and give it the keyboard. With none up, bring up the one up last.

Example:

```scheme
(next-popup! cx)
```

## `other-window!`

```scheme
(other-window! cx count)
```

Move the keyboard that many windows on after the command ends, left to right and top to bottom, around from the last to the first. A negative count goes back.

Example:

```scheme
(other-window! cx 1)
```

## `quit-window!`

```scheme
(quit-window! cx)
```

Put away what the window shows after the command ends. A window that a display rule made for the buffer is closed, and the keyboard goes back to where it was; any other shows what it showed before.

Example:

```scheme
(quit-window! cx)
```

## `recentered!`

```scheme
(recentered! cx step)
```

Say that the command scrolled around the cursor, to this step of its round, for the next command to ask about.

Example:

```scheme
(recentered! cx 0)
```

## `remove-display-rule!`

```scheme
(remove-display-rule! name)
```

Remove the display rule of a name. If there is none, nothing happens.

Example:

```scheme
(remove-display-rule! "help-below")
```

## `show-cursor-at!`

```scheme
(show-cursor-at! cx line)
```

After the command's edits, scroll so that the cursor's line is so many lines below the top of the window, which is zero, as far as the window and the text allow. If a command asks twice, the last one counts.

Example:

```scheme
(show-cursor-at! cx 0)
```

## `split-window!`

```scheme
(split-window! cx side)
```

Split the window in two after the command ends, "below" or to the "right". Both show the buffer at the same place, and the one split keeps the keyboard. A window too short to split below is left, with a message.

Example:

```scheme
(split-window! cx "right")
```

## `toggle-popup!`

```scheme
(toggle-popup! cx)
```

Put the popup up or away after the command ends, keeping its buffer. One brought up is the one up last, and takes the keyboard. Buffers become popups by display rules: see display-rule!. With none there is a message.

Example:

```scheme
(toggle-popup! cx)
```

## `use-other-window!`

```scheme
(use-other-window! cx)
```

Move the keyboard to the next window after the command ends, splitting the only one first. display-buffer and open-file! in the same command then show what they show there.

Example:

```scheme
(begin (use-other-window! cx) (display-buffer cx "*messages*"))
```

## `window-lines`

```scheme
(window-lines cx)
```

Return how many lines of text the window shows.

Example:

```scheme
(window-lines cx)
```
