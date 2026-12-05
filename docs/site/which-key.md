# What can follow a key

Press the start of a key sequence, such as `C-x`, and pause. The
[window](gui.md) shows at the bottom every key that can come next, in a key cap, with the
command it runs in words (`find-file` reads "find file"). A key followed by "more keys…"
starts a longer sequence: press it to see what follows it.

Press one of the keys to run its command, or `C-g` to give up.

The list shows what the keys would do where you are, including keys of your own. Pressed
inside a [prompt](prompts.md) it is not shown. In a small window, the last line says how
many keys there was no room for.

## Settings

```scheme
(set-setting! 'which-key-delay 200)  ; show sooner, in milliseconds
(set-setting! 'which-key #f)         ; never show
```

Put these in your [init file](configuration.md), or try them with `M-:`.

The command-line client does not show this list: it shows only the keys pressed so far.
