<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: selections

## `mark`

```scheme
(mark cx)
```

Return the positions marked in the buffer, one for each cursor that set them, or #f if none are.

Example:

```scheme
(mark cx)
```

## `mark-active?`

```scheme
(mark-active? cx)
```

Return whether moving selects from the mark.

Example:

```scheme
(mark-active? cx)
```

## `marker-position`

```scheme
(marker-position cx name)
```

Return the position kept in the buffer by a name, as it was when the command began, or #f.

Example:

```scheme
(marker-position cx "here")
```

## `pop-mark!`

```scheme
(pop-mark! cx)
```

After the command's edits, move to the marks and make the ones kept before them the marks. It says so if there are none.

Example:

```scheme
(pop-mark! cx)
```

## `primary-selection`

```scheme
(primary-selection cx)
```

Return the index, in the list of selections, of the primary one.

Example:

```scheme
(list-ref (selections cx) (primary-selection cx))
```

## `push-mark!`

```scheme
(push-mark! cx positions)
```

Mark positions as set-mark! does, keeping the marks they replace to go back to. Sixteen are kept for each window and buffer.

Example:

```scheme
(push-mark! cx (list 0))
```

## `select!`

```scheme
(select! cx selections primary)
```

Set the selections the window has after the command, as a list of lists of an anchor and a head, with the index of the primary one. Positions are in the text as the command's edits leave it.

Example:

```scheme
(select! cx (list (list 0 (buffer-size cx))) 0)
```

## `selections`

```scheme
(selections cx)
```

Return the selections as a list of lists, each an anchor and a head. A cursor has both at one position.

Example:

```scheme
(map (lambda (range) (car (cdr range))) (selections cx))
```

## `set-mark!`

```scheme
(set-mark! cx positions)
```

Mark positions in the buffer, given in the text as it is after the command's edits.

Example:

```scheme
(set-mark! cx (list 0))
```

## `set-mark-active!`

```scheme
(set-mark-active! cx active)
```

Say whether moving is to select from the mark. A command that changes the text ends it unless it says otherwise.

Example:

```scheme
(set-mark-active! cx #t)
```

## `set-marker!`

```scheme
(set-marker! cx name position)
```

Keep a position of the buffer by a name, given in the text as it is after the command's edits. It moves as the text before it changes, until the buffer is closed or the name is given another. A buffer keeps at most 1024.

Example:

```scheme
(set-marker! cx "here" 0)
```
