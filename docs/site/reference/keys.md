<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: keys

## `bind-key`

```scheme
(bind-key keys command)
```

Bind a key sequence, written as in Emacs, to a command, replacing what the same sequence ran. A sequence that cannot be read is an error; one that overlaps a longer or shorter binding is reported by the core.

Example:

```scheme
(bind-key "C-c u" "undo")
```

## `bind-key-in`

```scheme
(bind-key-in keymap keys command)
```

Bind a key sequence in a keymap other than the global one. The keys of the "minibuffer" keymap apply while a prompt is open, before the global ones.

Example:

```scheme
(bind-key-in "minibuffer" "C-j" "minibuffer-accept")
```
