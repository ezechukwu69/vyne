<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: session

## `board-dock!`

```scheme
(board-dock! cx panel)
```

Ask the window process to dock a panel of the Board in the editor window it has open, below the text, or to take it away again if that panel is the one shown: panel is "board", "needs-you", "knowledge", "deliverables" or "settings". With no window process connected there is a message saying so.

Example:

```scheme
(board-dock! cx "needs-you")
```

## `board-open!`

```scheme
(board-open! cx project)
```

Ask for a Vyne Board window, on the project whose id is given or, with "", on none in particular, when the command returns. A window process opens it, the same as \`vyne board\` does, so it is the graphical window; with none connected there is a message saying so.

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
