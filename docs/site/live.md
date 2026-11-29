# Changing Vyne while it runs

Vyne's commands are written in Scheme, and you can run more Scheme at any moment. What you
run changes the editor at once, in every window: nothing is restarted.

## Running code

| To run | Press |
|---|---|
| One expression typed in a prompt | `M-:`, the expression, `RET` |
| The selected text | `C-c C-r` |
| The whole buffer | `C-c C-b`, or `C-c C-c` in a Scheme buffer |

A good place to experiment is `*scratch*`: press `C-x b`, type `*scratch*` and press `RET`.
It is a Scheme buffer. Write some code, then press `C-c C-c`.

Try `M-:` with `(+ 1 2)`. The message area shows `3`.

If the code says something and has no value of its own, you see what it said; otherwise you
see the value, or `Evaluated`.

## Working on the buffer: `cx`

In code you run, `cx` stands for what a command is given: the buffer you are in, its
cursors, and the means to change them.

```scheme
(message! cx (buffer-name cx))
(replace! cx 0 0 ";; Written by Scheme\n")
```

The edit is an ordinary one: `C-/` undoes it.

## Changing settings

```scheme
(set-setting! "font-size" 16)
(set-setting! "cursor-shape" "bar")
(setting "font-size")
```

`C-h v` lists every setting with what it is and what it holds. See
[themes and settings](themes.md).

## Binding keys

Any command can be put on a key. `M-x` lists the commands, with the keys they have.

```scheme
(bind-key "C-c s" "save-buffer")
(bind-key-in "scheme-mode" "C-c e" "eval-buffer")
```

The second applies only in Scheme buffers.

## Writing a command

A command has a name, a category, a description, an example and a procedure.

```scheme
(define-command "insert-greeting" "user" "Insert a greeting at the top." "C-c g"
  (lambda (cx) (replace! cx 0 0 "Hello\n")))
(bind-key "C-c g" "insert-greeting")
```

It is now in `M-x`, on `C-c g`, and in [help](help.md). To have a command ask for
arguments, see [commands that ask](scheme.md#commands-that-ask-for-their-arguments).

## Changing what Vyne already does

Define a function again and everything that calls it uses the new one, Vyne's own commands
included.

```scheme
(define (greeting) "Hello")
(define-command "greet" "user" "Say hello." "(greet cx)"
  (lambda (cx) (message! cx (greeting))))
(define (greeting) "Good day")
```

`greet` now says `Good day`. To find the function behind something Vyne does, press `C-h k`
and the key, then follow the links in the help buffer; `s` shows a definition. A definition
that fails leaves the old one. What redefinition does not reach is listed under
[changing a function](scheme.md#changing-a-function).

## Reacting to events

A [hook](modes.md#hooks) runs your code when something happens.

```scheme
(add-hook! "text-mode-hook" "welcome"
  (lambda (cx) (message! cx (string-append "Writing " (buffer-name cx)))))

(remove-hook! "text-mode-hook" "welcome")
```

## Colours

```scheme
(define-theme "midnight" "dark"
  (list (list "bg" "background" "#000000")
        (list "text" "foreground" "#e0e0e0")))
(set-setting! "theme-dark" "midnight")
```

A theme replaces another as a whole, so give it every [face](themes.md) you want coloured.
To go back, `(set-setting! "theme-dark" "vyne-night")`.

## Keeping a change

What you run lasts only while the server runs, and by default the server
[quits when you close the last window](running.md#coming-back). To keep a change, put the
code in your [init file](configuration.md#the-init-file): open
`~/.config/vyne/init.scm` with `C-x C-f`, add the code, save with `C-x C-s`, and press
`C-c C-b` to apply it now.

## When code goes wrong

- An error is shown in the message area, and `C-h e` shows earlier messages again.
- `C-g` stops code that is taking too long.
- To start without an init file that leaves Vyne unusable, see
  [when it goes wrong](configuration.md#when-it-goes-wrong).

## Finding what you can call

| Press | To |
|---|---|
| `C-h f` | Describe a function |
| `C-h v` | Describe a setting |
| `C-h k` | Say what a key does |
| `C-h a` | Search commands and functions by word |

Every function is also in the [function reference](reference/index.md), with an example.
