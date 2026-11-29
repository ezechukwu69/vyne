# Scheme

Put your code in your [init file](configuration.md#the-init-file), or [run it while Vyne
runs](live.md). The interface it uses is [version 1, which stays the
same](stability.md). This page shows how commands are written.

Vyne is to be written largely in Scheme: commands, modes, key bindings and the layout of
the interface, on a core written in Rust. You will be able to read and replace them. The
core handles text, drawing and the work Scheme asks it to do.

## Names and symbols

What Vyne knows by name — settings, faces, themes, commands, modes, hooks, menus and
rules — can be given as a symbol, `'line-numbers`, or as a string, `"line-numbers"`.
Symbols are what these pages use.

```scheme
(set-setting! 'line-numbers 'relative)
(bind-key "C-c u" 'undo)
(set-face! 'current-line 'background "#202830")
```

A setting that holds one of a few words, such as `cursor-shape`, `line-numbers`,
`matching-style` or `theme-dark`, is read back as a symbol, so compare it with one:
`(equal? (setting 'line-numbers) 'relative)`. A setting of your own does the same if you
define it with a symbol. Other text, such as `font-family`, stays a string, and so do keys,
patterns, colours and messages. Functions that return a name, such as `major-mode`, return
a string.

## A command

```scheme
(define-command 'shout 'editing "Add an exclamation mark." "(shout cx)"
  (lambda (cx)
    (replace! cx (buffer-size cx) (buffer-size cx) "!")
    (message! cx (string-append "Shouted in " (buffer-name cx)))))
```

`define-command` takes a name, a category, a description, an example of use and the
procedure to run. All of them are required, so that help can show them. Defining a name
again replaces the command, including a built-in one.

The procedure is given the command's context, `cx`, which every helper needs:

- Positions count bytes from the start of the text. All of a command's reading and
  editing uses the text as it was when the command started.
- Edits happen together when the command returns, and one undo reverses them. If an
  error stops the command, none of them happen.
- If someone else changed the same text while the command ran, it does nothing and says
  so.
- Keep `cx` only while the command runs; it stops working afterwards.

While your command runs, your later keys wait for it. `C-g` gives up on it and drops
the keys that were waiting. Other people keep typing, though their Scheme commands wait
for yours to end.

## Keys

```scheme
(bind-key "C-c u" undo)
(bind-key "C-c s" 'shout)
```

Keys are written as in [Emacs](keys.md). Binding a sequence again replaces it. A
sequence cannot also be the start of a longer one. `bind-key-in` binds keys that apply only
somewhere: `"minibuffer"` is the keys of a prompt.

A command is given as itself or as its name in quotes. Each of [Vyne's own
commands](keys.md) is a value under its name, so `undo` above is the undo command. The
exception is `newline`, which Scheme already uses for its own procedure: write
`"newline"`. For a command of yours, keep what `define-command` returns:

```scheme
(define greet-all
  (define-command 'greet-all 'editing "Greet everybody." "(greet-all cx)"
    (lambda (cx) (message! cx "Hello, all"))))

(bind-key "C-c g" greet-all)
```

A name works even before the command is defined. Either way the key runs whichever
command has that name when you press it, so defining the command again changes what the
key does. A command's value only names it and cannot be called: to run a command from
another, use `(run-command! cx 'undo)`. A procedure that you gave `define-command` is not
the command, so `bind-key` refuses it.

Functions whose names begin with `%` are Vyne's own parts. They are listed in the
[reference](reference/internal.md) and may change.

## Asking

A command that needs an answer asks, and is run again with it:

```scheme
(define-command 'greet 'editing "Greet somebody chosen from a list." "(greet cx)"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (message! cx (string-append "Hello, " chosen))
        (prompt! cx "Greet: " "greet" (list "Ada" (list "Grace" "an admiral"))))))
```

`prompt-file!` asks for a file instead. See [prompts](reference/prompts.md).

## Commands that ask for their arguments

`define-interactive` takes, after the example, how each argument is read, and a procedure.
Running the command asks for one argument after another, then calls the procedure with a
command's context and the values:

```scheme
(define-interactive 'greet 'user "Greet someone a few times."
  "M-x greet RET Ada RET 2 RET"
  (list (read-text "Name: ")
        (read-number "Times: "))
  (lambda (cx name times)
    (message! cx (string-append "Hello, " name " x" (to-string times)))))
```

| Reader | Asks for | Gives |
|---|---|---|
| `read-text` | Any text | A string |
| `read-number` | A number, again until one is typed | A number |
| `read-choice` | One of a list of strings | A string |
| `read-buffer` | An open buffer | Its name |
| `read-file` | A file, completing paths | Its path |

`C-g` gives up. Only commands, declared this way or with `define-command`, are offered by
`M-x`; a function made with `define` is called from Scheme alone. To have a command follow
later changes of a function, pass `(lambda (cx a) (my-function cx a))` rather than
`my-function`: the command keeps the procedure it was given.

## Killing

A command that removes text can keep it, to be yanked with `C-y`:

```scheme
(kill! cx (list (buffer-substring cx from to)) "new")
```

The list has a string for each cursor. See [killing](reference/killing.md) and, for the
mark, [selections](reference/selections.md).

## Other buffers

A command reads other buffers by their number, as they were when it began:

```scheme
(define id (buffer-id cx "notes.txt"))
(buffer-size-of cx id)                 ; length in bytes
(search-text cx id "TODO" 0)           ; (start end) of the first, or #f
(search-regexp cx id "[0-9]+" 0)       ; the same for a regular expression
(buffer-substring-of cx id 0 10)       ; the text between two positions
```

Each gives `#f` for a number no buffer had. Both searches count capitals and go forward.
A command edits only the buffer it was run in.

## Showing buffers

`(display-buffer cx name)` shows a buffer. Vyne's own commands that show a buffer by name
use it, so replacing its procedure changes where all of them put it:

```scheme
(let ([show (display-buffer-function)])
  (set-display-buffer-function!
    (lambda (cx name)
      (message! cx (string-append "Showing " name))
      (show cx name))))
```

A file you open does not go through it yet, nor does what a window shows once its buffer
is [killed](buffers.md). See [buffers](reference/buffers.md).

## Changing a function

Define a function again, with [`M-:` or from a buffer](configuration.md#trying-code-while-vyne-runs),
and everything that calls it uses the new one, Vyne's own commands included. A definition
that fails leaves the old one.

```scheme
(define (greeting) "Hello")
(define-command 'greet 'user "Say hello." "(greet cx)"
  (lambda (cx) (message! cx (greeting))))
(define (greeting) "Good day")   ; greet now says this
```

This is true of `define` written outside any other form (or inside a top-level `begin`).
It is not true of `struct` or macros, or of a name that is Scheme's own, such as `car`:
defining one gives your later code a new meaning and leaves Vyne's alone. A value you
kept elsewhere, as in `(define old greeting)`, stays what it was.

## Themes

Colours, fonts and sizes are [themes and settings](themes.md), defined in Scheme.

## Key presses

Pressing keys is kept fast on a best-effort basis: common editing keys can run directly
in the core. A key that runs Scheme may now and then be delayed while Scheme frees
memory.

## Functions

The [Scheme function reference](reference/index.md) lists what a command can call, with
an example of each. Scheme's own functions are also available.
