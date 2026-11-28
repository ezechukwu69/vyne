<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: windows

## `last-command-recentered`

```scheme
(last-command-recentered cx)
```

Return the step the command before this one said it had scrolled around the cursor to, or #f.

Example:

```scheme
(last-command-recentered cx)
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

## `show-cursor-at!`

```scheme
(show-cursor-at! cx line)
```

After the command's edits, scroll so that the cursor's line is so many lines below the top of the window, which is zero, as far as the window and the text allow. If a command asks twice, the last one counts.

Example:

```scheme
(show-cursor-at! cx 0)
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
