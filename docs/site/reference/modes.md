<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: modes

## `add-hook!`

```scheme
(add-hook! hook name procedure)
```

Run a procedure, given a command's context, each time a hook runs, in place of one added to it under the same name before. The hook \<mode>-hook runs when a window first shows a buffer in which the mode has been turned on, file-opened-hook when a window first shows a file just opened, and before-save-hook before the buffer you are in is saved by a command such as save-buffer, with its edits saved too, and file-saved-hook once a buffer has been written to its file, if a window shows it, or else when one next does; a save that hooks ask for runs neither. What a procedure does is done as a command's is; if one fails, none of that run's edits happen.

Example:

```scheme
(add-hook! "scheme-mode-hook" "greet"
  (lambda (cx) (message! cx "Scheme")))
```

## `define-major-mode`

```scheme
(define-major-mode name title description files)
```

Define a major mode, or replace the one of its name, with the command of its name that edits a buffer in it, which is returned. A buffer has one major mode. The title is what the status line shows. The files are patterns: a file's whole name, \* and an ending, or \* for whatever nothing else matches; buffers that match get the mode. Keys bound in the keymap of the mode's name apply in its buffers.

Example:

```scheme
(define-major-mode "toml-mode" "TOML" "Edit this buffer as TOML." (list "*.toml"))
```

## `define-minor-mode`

```scheme
(define-minor-mode name title description)
```

Define a minor mode, or replace the one of its name, with the command of its name that turns it on and off in a buffer, which is returned. Any number can be on in a buffer. The title is what the status line shows. Keys bound in the keymap of the mode's name apply where it is on, before those of modes turned on earlier and of the major mode.

Example:

```scheme
(define-minor-mode "focus-mode" "Focus" "Keep to the task.")
```

## `file-mode!`

```scheme
(file-mode! pattern mode)
```

Edit files that match a pattern in the major mode of a name, in place of any mode given for the same pattern before. A pattern is a file's whole name, \* and an ending, or \*.

Example:

```scheme
(file-mode! "*.conf" "text-mode")
```

## `major-mode`

```scheme
(major-mode cx)
```

Return the name of the buffer's major mode, or #f if it has none.

Example:

```scheme
(or (major-mode cx) "no mode")
```

## `minor-modes`

```scheme
(minor-modes cx)
```

Return the names of the minor modes on in the buffer, the latest turned on first.

Example:

```scheme
(length (minor-modes cx))
```

## `remove-hook!`

```scheme
(remove-hook! hook name)
```

Stop running what was added to a hook under a name. If there is nothing of that name, nothing happens.

Example:

```scheme
(remove-hook! "scheme-mode-hook" "greet")
```

## `run-hooks!`

```scheme
(run-hooks! cx hook)
```

Run what has been added to a hook, in the order added. Vyne runs its own hooks by itself; this is for hooks of yours.

Example:

```scheme
(run-hooks! cx "my-hook")
```

## `set-major-mode!`

```scheme
(set-major-mode! cx name)
```

Edit the buffer in the major mode of a name from when the command returns, and run that mode's hook. The buffer keeps the mode whatever its file is called. A name that is no major mode is told of in the message area.

Example:

```scheme
(set-major-mode! cx "text-mode")
```

## `set-minor-mode!`

```scheme
(set-minor-mode! cx name on)
```

Turn the minor mode of a name on, or with #f off, in the buffer from when the command returns. Turning one on runs its hook. A name that is no minor mode is told of in the message area.

Example:

```scheme
(begin
  (define-minor-mode "focus-mode" "Focus" "Keep to the task.")
  (set-minor-mode! cx "focus-mode" #t))
```

## `toggle-minor-mode!`

```scheme
(toggle-minor-mode! cx name)
```

Turn the minor mode of a name on in the buffer if it is off, and off if it is on, as set-minor-mode! does.

Example:

```scheme
(begin
  (define-minor-mode "focus-mode" "Focus" "Keep to the task.")
  (toggle-minor-mode! cx "focus-mode"))
```
