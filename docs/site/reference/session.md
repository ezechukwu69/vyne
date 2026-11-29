<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: session

## `disconnect!`

```scheme
(disconnect! cx)
```

End the connection of the client that ran the command. A server left with no client then quits, unless the setting keep-server-running is on.

Example:

```scheme
(disconnect! cx)
```
