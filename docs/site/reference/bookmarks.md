<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: bookmarks

## `bookmarks`

```scheme
(bookmarks . list)
```

Return the bookmarks kept, the one set last first, each a list of strings: its name, its file's path, the line counted from one and the bytes into that line. Another list than your own is named by letters, digits and -; Evil keeps its capital marks in "evil-marks".

Example:

```scheme
(bookmarks)
```

## `delete-bookmark!`

```scheme
(delete-bookmark! name . list)
```

Take away the bookmark of a name. Return #f if there was none.

Example:

```scheme
(lambda () (delete-bookmark! "notes"))
```

## `find-bookmark`

```scheme
(find-bookmark name . list)
```

Return the bookmark of a name, as bookmarks gives it, or #f.

Example:

```scheme
(find-bookmark "notes")
```

## `jump-to-bookmark!`

```scheme
(jump-to-bookmark! cx name . list)
```

Show the file of the bookmark of a name, with the cursor at its place. Return #f, doing nothing, if there is no such bookmark or its file is gone.

Example:

```scheme
(lambda (cx) (jump-to-bookmark! cx "notes"))
```

## `set-bookmark!`

```scheme
(set-bookmark! cx name . list position)
```

Keep a place in the buffer's file under a name, at once, in the place of any of that name: the cursor's, or the position given after a list's name. Return #f, keeping nothing, if the buffer has no file. The line and column are kept, which edits made later do not move.

Example:

```scheme
(lambda (cx) (set-bookmark! cx "notes"))
```
