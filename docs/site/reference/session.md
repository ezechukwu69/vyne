<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: session

## `board-dock!`

```scheme
(board-dock! cx panel)
```

The Board's docked panels have been removed with the old Board: panel is "board", "needs-you", "knowledge", "deliverables" or "settings", and the call fails saying the board comes back as buffers in the editor.

Example:

```scheme
(with-handler (lambda (removed) (message! cx (to-string removed)))
  (board-dock! cx "needs-you"))
```

## `board-open!`

```scheme
(board-open! cx project)
```

Show the board's goals, when the command returns, as C-c b t does. The project, whose id is given or "" for none in particular, is kept for a link's sake: every project's goals are shown.

Example:

```scheme
(board-open! cx "")
```

## `disconnect!`

```scheme
(disconnect! cx)
```

End the connection of the client that ran the command. A server left with no client then quits, unless the setting keep-server-running is on. Where it would quit with files unsaved, the user is asked first; saves under way are waited for.

Example:

```scheme
(disconnect! cx)
```

## `disconnect-anyway!`

```scheme
(disconnect-anyway! cx)
```

As disconnect!, without asking about unsaved files. Their recovery copies keep the changes.

Example:

```scheme
(disconnect-anyway! cx)
```

## `disconnect-saved!`

```scheme
(disconnect-saved! cx)
```

As disconnect!, after saving: leave once the saves under way are done, and stay if a file is still unsaved, such as one whose save failed.

Example:

```scheme
(disconnect-saved! cx)
```
