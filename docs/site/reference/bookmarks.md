<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: bookmarks

## `bookmarks`

```scheme
(bookmarks . list)
```

Return the bookmarks kept, the one set last first, each a list of strings: its name, its file's or directory's path, a directory's ending with /, the line counted from one, the bytes into that line, and what the place is found again by, which for a file is the text that was about the line and for a directory the name that was on it. Another list than your own is named by letters, digits and -; Evil keeps its capital marks in "evil-marks".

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

Show the file or directory of the bookmark of a name, with the cursor at its place. Return #f, doing nothing, if there is no such bookmark or what it is in is gone.

Example:

```scheme
(lambda (cx) (jump-to-bookmark! cx "notes"))
```

## `rename-bookmark!`

```scheme
(rename-bookmark! old new . list)
```

Give the bookmark of a name another. Return #f, changing nothing, if there is none of the old name or one of the new.

Example:

```scheme
(lambda () (rename-bookmark! "notes" "journal"))
```

## `set-bookmark!`

```scheme
(set-bookmark! cx name . list position)
```

Keep a place in the buffer's file under a name, at once, in the place of any of that name: the cursor's, or the position given after a list's name. In a directory listing, the file the cursor is on is kept. Return #f, keeping nothing, in a buffer of neither. The text about the line is kept too, so that jump-to-bookmark! finds the line again after others have come or gone above it.

Example:

```scheme
(lambda (cx) (set-bookmark! cx "notes"))
```
