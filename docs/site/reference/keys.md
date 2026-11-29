<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: keys

## `bind-key`

```scheme
(bind-key keys command)
```

Bind a key sequence, written as in Emacs, to a command, replacing what the same sequence ran. The command is given as itself or as its name in quotes. Each of Vyne's own commands is a value under its name, such as undo, except newline, which is Scheme's procedure: write "newline". For a command of your own, give what define-command returned, or the name. A name may be of a command not yet defined. The key runs whichever command has that name when it is pressed, so defining the command again changes what the key does. A sequence that cannot be read, or a command that is neither of these, is an error; a sequence that overlaps a longer or shorter binding is reported by the core.

Example:

```scheme
(bind-key "C-c u" undo)
```

## `bind-key-in`

```scheme
(bind-key-in keymap keys command)
```

Bind a key sequence in a keymap other than the global one, to a command given as bind-key takes it. The keys of the "minibuffer" keymap apply while a prompt is open, before the global ones.

Example:

```scheme
(bind-key-in "minibuffer" "C-j" minibuffer-accept)
```

## `read-key-sequence!`

```scheme
(read-key-sequence! cx command)
```

Give the next key sequence the user types to the command of a name instead of running what it is bound to. The command's command-data is then a list of the keys and the command they would have run, or an empty string. C-g gives up.

Example:

```scheme
(read-key-sequence! cx "describe-key")
```
