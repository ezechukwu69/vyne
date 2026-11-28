<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: commands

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

Define a command, or replace the one of its name, built-in commands included. The procedure is called with the command's context. A missing name, category, description or example is an error.

Example:

```scheme
(define-command "shout" "editing" "Add an exclamation mark." "(shout cx)"
  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) "!")))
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
