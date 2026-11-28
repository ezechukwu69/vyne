<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: selections

## `primary-selection`

```scheme
(primary-selection cx)
```

Return the index, in the list of selections, of the primary one.

Example:

```scheme
(list-ref (selections cx) (primary-selection cx))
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
