<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: workspaces

## `close-workspace!`

```scheme
(close-workspace! cx)
```

After the command ends, do away with your workspace and go to a neighbour, as does anyone else who is on it. Its buffers stay open. The only workspace stays, and there is a message.

Example:

```scheme
(close-workspace! cx)
```

## `move-buffer-to-workspace!`

```scheme
(move-buffer-to-workspace! cx name)
```

After the command ends, move the buffer the window shows from your workspace to the one of a name, which is made if there is none. Your windows that showed it show what they showed before. The scratch buffer belongs everywhere and is not moved. A blank name is an error.

Example:

```scheme
(move-buffer-to-workspace! cx "notes")
```

## `move-workspace!`

```scheme
(move-workspace! cx by)
```

After the command ends, move your workspace this many places along the bar, left if negative, as far as the ends.

Example:

```scheme
(move-workspace! cx -1)
```

## `new-workspace!`

```scheme
(new-workspace! cx name directory)
```

After the command ends, make a workspace after yours and go to it. It begins with what the window shows. An empty name stands for the last part of the directory, or without one a number; a name that is taken gets \<2> and so on. An empty directory gives it none. What the command opens is opened there.

Example:

```scheme
(new-workspace! cx "notes" "")
```

## `rename-workspace!`

```scheme
(rename-workspace! cx name)
```

After the command ends, give your workspace this name, with \<2> and so on if it is taken. A blank name is refused with a message.

Example:

```scheme
(rename-workspace! cx "scratchpad")
```

## `step-workspace!`

```scheme
(step-workspace! cx by)
```

After the command ends, go to the workspace this many after yours in the bar, or before it if negative, going round at the ends.

Example:

```scheme
(step-workspace! cx 1)
```

## `switch-workspace!`

```scheme
(switch-workspace! cx name)
```

After the command ends, go to the workspace of a name: your windows become as it was last left, and panels stay. If there is none, there is a message. What the command shows or opens is shown there.

Example:

```scheme
(switch-workspace! cx "main")
```

## `workspace-buffers`

```scheme
(workspace-buffers cx name)
```

Return the names of the open buffers of the workspace of a name, in the order they came to it: those a window has shown there and that have not been moved out. A workspace that is not there has none.

Example:

```scheme
(workspace-buffers cx (workspace-name cx))
```

## `workspace-directory`

```scheme
(workspace-directory cx name)
```

Return the directory of the workspace of a name, where file names are asked in from a buffer of no file, or #f if it has none or there is no such workspace.

Example:

```scheme
(workspace-directory cx (workspace-name cx))
```

## `workspace-name`

```scheme
(workspace-name cx)
```

Return the name of the workspace your windows are of.

Example:

```scheme
(message! cx (workspace-name cx))
```

## `workspace-names`

```scheme
(workspace-names cx)
```

Return the names of the workspaces, in the order of the bar.

Example:

```scheme
(message! cx (car (workspace-names cx)))
```
