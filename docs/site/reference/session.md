<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: session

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

End the connection of the client that ran the command. A server left with no client then quits, unless the setting keep-server-running is on.

Example:

```scheme
(disconnect! cx)
```
