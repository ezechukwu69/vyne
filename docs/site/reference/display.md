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

## `forget-folds!`

```scheme
(forget-folds! cx folds)
```

Forget folds made by hand in the window, given as made-folds returns them, and show their lines. Any that is not one is left alone if open, and opened if closed.

Example:

```scheme
(forget-folds! cx (made-folds cx))
```

## `made-folds`

```scheme
(made-folds cx)
```

Return the folds made by hand in the window, open or closed, in order, each a list of a line and the last of the lines that fold under it. Lines count from zero.

Example:

```scheme
(made-folds cx)
```

## `make-folds!`

```scheme
(make-folds! cx folds)
```

Fold lines away in the window beside what is folded already, after the command's edits, and remember each fold as made by hand: opened, it can be closed again, until its text is deleted or forget-folds! is called. They are given as to set-folds!, and may lie within or across one another.

Example:

```scheme
(make-folds! cx (list (list 0 1)))
```

## `set-folds!`

```scheme
(set-folds! cx folds)
```

Fold lines away in the window, in place of what was folded, after the command's edits: a list of folds, each a list of a line and the last of the lines to fold under it. An empty list shows every line. A cursor in what is folded goes to the end of the line it is under, and moving one into a fold opens it. A fold that would hide nothing is left out. Those made by hand that are not in the list are open, and still remembered: see make-folds!.

Example:

```scheme
(set-folds! cx (list))
```
