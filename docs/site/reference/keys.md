<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: keys

## `bind-key`

```scheme
(bind-key keys command)
```

Bind a key sequence, written as in Emacs, to a command, replacing what the same sequence ran. The command is given as itself or as its name in quotes. Each of Vyne's own commands is a value under its name, such as undo, except newline, which is Scheme's procedure: write "newline". For a command of your own, give what define-command returned, or the name. A name may be of a command not yet defined. The key runs whichever command has that name when it is pressed, so defining the command again changes what the key does. A sequence that cannot be read, or a command that is neither of these, is an error; a sequence that overlaps a longer or shorter binding is reported by the core. A name beginning with +, such as "+project", runs nothing: it names the prefix the keys are, which the key hints then show, and bind-key-in names those of a keymap.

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
(bind-key-in 'minibuffer "C-j" minibuffer-accept)
```

## `define-kbd-macro!`

```scheme
(define-kbd-macro! name keys)
```

Make a command of a name that plays keys, written as bind-key reads them, as many times as its argument says. In your init file it keeps a macro for good; name-last-kbd-macro shows the line to put there.

Example:

```scheme
(define-kbd-macro! "comment-out" "C-a / / SPC C-n")
```

## `define-repeat-map!`

```scheme
(define-repeat-map! name keys)
```

Declare a repeat map, which is the keymap named repeat: and its name: after a command bound in it has run, whether by its own keys or by the ones that enter the map, each of keys runs its command alone, until any other key is pressed, which then does what it always does. Each of keys is a list of a key as typed and a command, given as bind-key takes it.  A map of a name already declared gains the keys; take one back with unbind-key-in on "repeat:" and the name. Maps do not work in Evil's states, in prompts and searches, or while the setting repeat-mode is off.

Example:

```scheme
(define-repeat-map! "scroll" (list (list "n" "next-line") (list "p" "previous-line")))
```

## `evil-leader-bind`

```scheme
(evil-leader-bind keys command)
```

Bind keys after Vim's leader key, which the evil-leader setting names as this is called, in normal, visual and motion state, to a command given as bind-key takes it. Any of Evil's own leader keys that these overlap is taken away, and if the setting names another leader than before, the rest move to it.

Example:

```scheme
(evil-leader-bind "f f" "find-file")
```

## `evil-local-leader-bind`

```scheme
(evil-local-leader-bind mode keys command)
```

Bind keys after Vim's local leader key, which the evil-local-leader setting names as this is called, in the buffers of a mode, to a command given as bind-key takes it. If Evil has a use of its own for that key, it loses it in every buffer.

Example:

```scheme
(evil-local-leader-bind "rust-mode" "r" "compile")
```

## `feed-keys!`

```scheme
(feed-keys! cx keys)
```

Take keys, written as bind-key reads them, after the command as if the user typed them. Scripts that feed more than ten thousand between two keys of the user's are stopped.

Example:

```scheme
(feed-keys! cx "C-a C-k")
```

## `key-count`

```scheme
(key-count cx)
```

Return how many keys the user had typed when the command was run, its own among them. Keys fed by feed-keys! are not counted.

Example:

```scheme
(key-count cx)
```

## `keys-since`

```scheme
(keys-since cx count)
```

Return the keys the user typed after the first so many, written as bind-key reads them, or #f if so many are no longer kept. A session keeps about its last two thousand.

Example:

```scheme
(keys-since cx (key-count cx))
```

## `offer-key!`

```scheme
(offer-key! cx key command)
```

Have the next key typed run the command of a name if it is this key; any other does what it always does, and the offer is over.

Example:

```scheme
(offer-key! cx "e" "call-last-kbd-macro")
```

## `read-key!`

```scheme
(read-key! cx command)
```

Give the next key the user types to the command of a name, as read-key-sequence! gives a sequence, but one key alone, even where keys bound would go on after it. The command's command-data is then a list of the key and an empty string. C-g gives up.

Example:

```scheme
(read-key! cx "evil-take-key")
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

## `recent-keys`

```scheme
(recent-keys cx)
```

Return the last three hundred keys the user pressed, as the commands they ran: a line each, with the keys as bind-key reads them and the command's name, the latest last. Keys typed into a password prompt are left out, and so are keys fed by feed-keys!.

Example:

```scheme
(recent-keys cx)
```

## `replaying-keys?`

```scheme
(replaying-keys? cx)
```

Return whether the key that led to this command was one fed by feed-keys!, not typed.

Example:

```scheme
(replaying-keys? cx)
```

## `run-after-keys!`

```scheme
(run-after-keys! cx command)
```

Run the command of a name once the keys this command feeds with feed-keys! have been taken, and all they led to.

Example:

```scheme
(begin (feed-keys! cx "C-a C-k") (run-after-keys! cx "undo"))
```
