<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: windows

## `balance-windows!`

```scheme
(balance-windows! cx)
```

After the command ends, give every window the share of room its split was made with: a half, unless a display rule said otherwise. Panels and popups keep their size.

Example:

```scheme
(balance-windows! cx)
```

## `current-window`

```scheme
(current-window cx)
```

Return the number of the window that had the keyboard when the command began.

Example:

```scheme
(current-window cx)
```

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

Declare where buffers are shown, in place of the rule of the same name, or before every other rule if there is none; the first rule that matches a buffer counts. The match is (list "any"), (list "name" name), (list "pattern" regular-expression), (list "mode" mode) or a procedure given a command's context and the buffer's name, which only display-buffer asks. The places are tried in order until one can be done: "this-window", "reuse-window" (one already showing the buffer), "other-window", "split-below" and "split-right"; the last three use a window already showing the buffer if there is one. Besides those, one place may be "workspace:NAME": the buffer is then shown in the workspace of that name, which is made if there is none, and you are taken to it; a buffer nobody asked for just then is only added to that workspace. The size says how much room a new window gets: a number is a percent of the room it divides, (list 'lines n) that many lines of text for one above or below the others, (list 'columns n) that many columns of text for one beside them, (list 'lines n 'columns m) whichever of the two fits where it is put, both for a floating popup, whose percent is of the lines, and #f the usual share. A size counted the other way from where the window is put, or in columns before a client has said how wide it is, leaves the usual share. With focus true the keyboard goes to the window.

Example:

```scheme
(display-rule! 'help-below (list 'name "*help*") (list 'split-below) 30 #f)
```

## `dock-popup!`

```scheme
(dock-popup! cx)
```

After the command ends, make the popup that is up what it was before popup-window!: a panel at its edge, or a window where it was among the others. One that was always a popup becomes a panel at its edge, or at the bottom if it floats. It is a popup no longer.

Example:

```scheme
(dock-popup! cx)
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

## `maximize-window!`

```scheme
(maximize-window! cx side)
```

After the command ends, give the window all the room it can have at the cost of every part beside it: "below" in height, "right" in width, or "both". Each other window keeps some room, and a floating popup takes the whole width.

Example:

```scheme
(begin (split-window! cx "below") (maximize-window! cx "below"))
```

## `minimize-window!`

```scheme
(minimize-window! cx side)
```

After the command ends, leave the window the least room, giving the rest to the part beside it: "below" in height, "right" in width, or "both". A floating popup is left a fifth of the width at least.

Example:

```scheme
(begin (split-window! cx "below") (minimize-window! cx "below"))
```

## `move-popup!`

```scheme
(move-popup! cx place)
```

After the command ends, have the popup that is up come up in another place, "left", "right", "top", "bottom" or "float". It stays a popup, and comes up there from then on.

Example:

```scheme
(move-popup! cx "right")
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

## `popup-window!`

```scheme
(popup-window! cx)
```

After the command ends, make the window a floating popup, taking it out of its place: a panel or an ordinary window, with what it shows and where it is in it. A popup at an edge is made to float. The only window that is not a panel leaves a window beside it showing what it showed before, as previous-buffer would; with nothing before, it stays, with a message. A client that cannot draw a floating popup has it at the bottom.

Example:

```scheme
(popup-window! cx)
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
(remove-display-rule! 'help-below)
```

## `resize-window!`

```scheme
(resize-window! cx side amount)
```

Make the window larger after the command ends, or smaller if the amount is negative, at the cost of the part beside it: "below" counts lines of height, and "right" percent of the width the two share. Each part keeps some room. In a floating popup "right" counts percent of the width of the whole room, of which it keeps a fifth at least.

Example:

```scheme
(begin (split-window! cx "below") (resize-window! cx "below" 3))
```

## `select-window!`

```scheme
(select-window! cx window)
```

Give the keyboard to the window of a number after the command ends. If there is no such window by then, there is a message.

Example:

```scheme
(select-window! cx (car (window-ids cx)))
```

## `select-window-beside!`

```scheme
(select-window-beside! cx side)
```

Give the keyboard, after the command ends, to the window on a side of the one that has it: "left", "right", "above" or "below". With none there, nothing happens.

Example:

```scheme
(select-window-beside! cx "left")
```

## `set-window-width!`

```scheme
(set-window-width! cx columns)
```

After the command ends, move the division beside the window so that it shows that many columns of text. Each part keeps some room, side by side a twentieth of it at least. The client has to say how wide windows are, which the window on screen does.

Example:

```scheme
(begin (split-window! cx "right") (set-window-width! cx 40))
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

## `toggle-bottom-panel!`

```scheme
(toggle-bottom-panel! cx names)
```

After the command ends, put the panel at the bottom away if it shows a buffer of one of these names; else show one of them there, the keyboard staying where it is: the one the panel showed when it was last closed, if among them, else the first there is. It comes at the size the panel was closed with.

Example:

```scheme
(toggle-bottom-panel! cx (list "*messages*"))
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

## `window-buffer`

```scheme
(window-buffer cx window)
```

Return the name of the buffer a window showed when the command began, or #f if there is no window of that number.

Example:

```scheme
(window-buffer cx (current-window cx))
```

## `window-first-line`

```scheme
(window-first-line cx window)
```

Return the first line a window showed when the command began, counted from zero, or #f if there is no window of that number.

Example:

```scheme
(window-first-line cx (current-window cx))
```

## `window-height`

```scheme
(window-height cx window)
```

Return the lines of text a window showed when the command began, or #f if there is no window of that number.

Example:

```scheme
(window-height cx (current-window cx))
```

## `window-ids`

```scheme
(window-ids cx)
```

Return the numbers of the windows as the command began, left to right and top to bottom, then a floating popup.

Example:

```scheme
(length (window-ids cx))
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

## `window-width`

```scheme
(window-width cx window)
```

Return the columns of text a window had room for when the command began, or #f if there is no window of that number or its client has not said.

Example:

```scheme
(window-width cx (current-window cx))
```
