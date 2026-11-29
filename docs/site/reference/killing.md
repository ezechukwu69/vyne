<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: killing

## `command-reads-clipboard!`

```scheme
(command-reads-clipboard! name)
```

Have the command of a name wait for the system's clipboard before it runs, where the client reaches one and the setting clipboard is #t: what the clipboard holds becomes the latest kill, unless it is that already. yank does this.

Example:

```scheme
(command-reads-clipboard! "yank")
```

## `copy!`

```scheme
(copy! cx pieces)
```

Keep a copy of text, a string for each cursor, as a kill that later killing does not add to by itself.

Example:

```scheme
(copy! cx (list "copied"))
```

## `kill!`

```scheme
(kill! cx pieces join)
```

Keep text the command removes, a string for each cursor. The join is "new" for a kill of its own, or "after" or "before" to add to the latest one.

Example:

```scheme
(kill! cx (list "gone") "new")
```

## `kill-ring-length`

```scheme
(kill-ring-length cx)
```

Return how many kills are kept.

Example:

```scheme
(kill-ring-length cx)
```

## `kill-ring-ref`

```scheme
(kill-ring-ref cx back)
```

Return the kill so many before the latest, which is zero, as a string for each of the command's selections, with the buffer's line endings; or #f if there is none. A kill made with another number of cursors gives each the whole of it, a line apiece.

Example:

```scheme
(kill-ring-ref cx 0)
```

## `last-command-killed?`

```scheme
(last-command-killed? cx)
```

Return whether the command before this one killed text.

Example:

```scheme
(last-command-killed? cx)
```

## `last-command-yanked`

```scheme
(last-command-yanked cx)
```

Return which kill the command before this one yanked, counting back from the latest, or #f if it yanked none.

Example:

```scheme
(last-command-yanked cx)
```

## `yanked!`

```scheme
(yanked! cx back)
```

Say that the command yanked the kill so many before the latest.

Example:

```scheme
(yanked! cx 0)
```
