# Scheme

**Vyne cannot be used yet, so there is nowhere to put your own code.** This page shows
how commands are written in the part that exists.

Vyne is to be written largely in Scheme: commands, modes, key bindings and the layout of
the interface, on a core written in Rust. You will be able to read and replace them. The
core handles text, drawing and the work Scheme asks it to do.

## A command

```scheme
(define-command "shout" "editing" "Add an exclamation mark." "(shout cx)"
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
(bind-key "C-c s" "shout")
```

Keys are written as in [Emacs](keys.md). Binding a sequence again replaces it. A
sequence cannot also be the start of a longer one. `bind-key-in` binds keys that apply only
somewhere: `"minibuffer"` is the keys of a prompt.

## Asking

A command that needs an answer asks, and is run again with it:

```scheme
(define-command "greet" "editing" "Greet somebody chosen from a list." "(greet cx)"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (message! cx (string-append "Hello, " chosen))
        (prompt! cx "Greet: " "greet" (list "Ada" (list "Grace" "an admiral"))))))
```

`prompt-file!` asks for a file instead. See [prompts](reference/prompts.md).

## Killing

A command that removes text can keep it, to be yanked with `C-y`:

```scheme
(kill! cx (list (buffer-substring cx from to)) "new")
```

The list has a string for each cursor. See [killing](reference/killing.md) and, for the
mark, [selections](reference/selections.md).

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

## Themes

Colours, fonts and sizes are [themes and settings](themes.md), defined in Scheme.

## Key presses

Pressing keys is kept fast on a best-effort basis: common editing keys can run directly
in the core. A key that runs Scheme may now and then be delayed while Scheme frees
memory.

## Functions

The [Scheme function reference](reference/index.md) lists what a command can call, with
an example of each. Scheme's own functions are also available.
