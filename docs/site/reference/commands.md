<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: commands

## `command-list`

```scheme
(command-list cx)
```

Return the commands offered to users, each as a list of its name and description.

Example:

```scheme
(message! cx (car (car (command-list cx))))
```

## `command-name`

```scheme
(command-name cx)
```

Return the name the command was run by.

Example:

```scheme
(command-name cx)
```

## `define-command`

```scheme
(define-command name category description example procedure)
```

Define a command, or replace the one of its name, built-in commands included, and return the command, which bind-key takes. The procedure is called with the command's context. A missing name, category, description or example is an error.

Example:

```scheme
(define-command "shout" "editing" "Add an exclamation mark." "(shout cx)"
  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) "!")))
```

## `define-helper-command`

```scheme
(define-helper-command name helper category description example interactive)
```

Declare a command that runs a Rust helper of the core, which does not wait for Scheme, and return the command, which bind-key takes. A missing name, category, description or example is an error; a helper the core does not have is reported by the core.

Example:

```scheme
(define-helper-command "forward-too" "forward-char" "movement"
  "Move every cursor forward one character." "a C-b M-x forward-too" #t)
```

## `plain-prefix-argument?`

```scheme
(plain-prefix-argument? cx)
```

Return whether the command was given C-u with no number or sign.

Example:

```scheme
(plain-prefix-argument? cx)
```

## `prefix-argument`

```scheme
(prefix-argument cx)
```

Return the number the user gave the command with C-u or digit keys, or #f if none. C-u alone gives four.

Example:

```scheme
(prefix-argument cx)
```

## `run-command!`

```scheme
(run-command! cx name)
```

Run a command by name after this one, as if the user had run it. If a command asks twice, the last one counts.

Example:

```scheme
(run-command! cx "end-of-buffer")
```

## `typed-text`

```scheme
(typed-text cx)
```

Return the text typed or pasted that ran the command, or #f if none did. Line breaks are as the buffer keeps them.

Example:

```scheme
(or (typed-text cx) "nothing typed")
```
