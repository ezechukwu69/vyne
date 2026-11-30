<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: display

## `folds`

```scheme
(folds cx)
```

Return what the window folds away of the buffer, in order, each a list of a line and the last of the lines folded under it. Lines count from zero.

Example:

```scheme
(folds cx)
```

## `set-folds!`

```scheme
(set-folds! cx folds)
```

Fold lines away in the window, in place of what was folded, after the command's edits: a list of folds, each a list of a line and the last of the lines to fold under it. An empty list shows every line. A cursor in what is folded goes to the end of the line it is under, and moving one into a fold opens it. A fold that would hide nothing is left out.

Example:

```scheme
(set-folds! cx (list))
```
