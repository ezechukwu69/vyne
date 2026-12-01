<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: commands

## `command-category`

```scheme
(command-category cx name)
```

Return the category of a command offered to users, or #f if there is no such command.

Example:

```scheme
(command-category cx "undo")
```

## `command-keys`

```scheme
(command-keys cx name)
```

Return the key sequences that run a command offered to users, as the global keys were when the command began, in a fixed order. The list is empty if none do, or there is no such command.

Example:

```scheme
(command-keys cx "undo")
```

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

Define a command, or replace the one of its name, built-in commands included, and return the command, which bind-key takes. The procedure is called with the command's context. A command of the category prompts is for use in a prompt, and is not offered to users by name. A missing name, category, description or example is an error.

Example:

```scheme
(define-command 'shout 'editing "Add an exclamation mark." "(shout cx)"
  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) "!")))
```

## `define-documented`

```scheme
(define-documented (name . arguments) category description example body ...)
```

Define a function and document it, for help, in one form. A form without an example is an error. It is understood at the top level of the init file and of code evaluated while Vyne runs, not inside other forms except begin, nor in files they load.

Example:

```scheme
(define-documented (greeting name)
  "user" "Return a greeting." "(greeting \"Ada\")"
  (string-append "Hello, " name))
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

## `define-interactive`

```scheme
(define-interactive name category description example readers procedure)
```

Declare a command that users can run, which asks for each of its arguments and then calls the procedure with a command's context and their values, and return the command, which bind-key takes. Each reader says how one argument is read: read-text, read-number, read-choice, read-buffer or read-file. A function not declared so, or with define-command, can be called from Scheme and is not offered to users.

Example:

```scheme
(define-interactive 'greet 'user "Greet someone a few times."
  "M-x greet RET Ada RET 2 RET"
  (list (read-text "Name: ") (read-number "Times: "))
  (lambda (cx name times)
    (message! cx (string-append "Hello, " name " x" (to-string times)))))
```

## `evaluate!`

```scheme
(evaluate! cx code)
```

Evaluate a string of Scheme after this command, in the same buffer. The code may use cx, which is then the context of the evaluation, to change the buffer. The value of its last expression is shown in the message area, or Evaluated if it has none, and an error is shown there too. The user's keys wait for it, and C-g stops it. If a command asks twice, the last one counts.

Example:

```scheme
(evaluate! cx "(+ 1 2)")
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

## `read-buffer`

```scheme
(read-buffer label)
```

Return a reader that asks for the name of an open buffer after a label, for define-interactive.

Example:

```scheme
(read-buffer "Buffer: ")
```

## `read-choice`

```scheme
(read-choice label choices)
```

Return a reader that asks for one of a list of strings after a label, for define-interactive.

Example:

```scheme
(read-choice "Colour: " (list "red" "blue"))
```

## `read-file`

```scheme
(read-file label)
```

Return a reader that asks for a file after a label, completing paths, for define-interactive. The file need not exist.

Example:

```scheme
(read-file "File: ")
```

## `read-number`

```scheme
(read-number label)
```

Return a reader that asks for a number after a label, until one is typed, for define-interactive.

Example:

```scheme
(read-number "Times: ")
```

## `read-text`

```scheme
(read-text label)
```

Return a reader that asks for any text after a label, for define-interactive.

Example:

```scheme
(read-text "Name: ")
```

## `run-command!`

```scheme
(run-command! cx name)
```

Run a command by name after this one, as if the user had run it. If a command asks twice, the last one counts.

Example:

```scheme
(run-command! cx 'end-of-buffer)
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

## `unbind-key-in`

```scheme
(unbind-key-in keymap keys)
```

Take back what a key sequence runs in a keymap other than the global one, so that it does what the keymaps looked in after it say, and so that longer sequences beginning with it can be bound. A sequence that runs nothing there is left alone.

Example:

```scheme
(unbind-key-in 'minibuffer "C-j")
```

## `vyne-api-version`

```scheme
(vyne-api-version)
```

Return the number of the version of the functions Vyne gives Scheme. It goes up when something version 1 promised is removed or changes what it does, so that code can tell. Version 1 is stable: it keeps the names and arguments of the functions that are not internal, the commands, settings, faces, modes and hooks; names beginning with % may change at any time.

Example:

```scheme
(vyne-api-version)
```
