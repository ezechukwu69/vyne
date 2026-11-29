# Help

Press `C-h` and pause to see [the help keys](which-key.md).

| Press | To |
|---|---|
| `C-h f` | Describe a function or command: how to call it, what it does, an example |
| `C-h x` | Describe a command: what it does, its keys, an example |
| `C-h k` | Describe what a key does: press the key after this |
| `C-h .` | Describe the name at the cursor, such as a function in your Scheme |
| `C-h a` | Find commands and functions whose name or description mentions a word |
| `C-h m` | Describe the buffer's [modes](modes.md) |
| `C-h b` | List the keys in effect |
| `C-h v` | Show a [setting](configuration.md)'s value and how to change it |
| `C-h e` | Show the messages so far |

In `C-h f` and `C-h x`, type part of a name and choose from the list, with `RET` or by
clicking it in the [window](gui.md). The list shows each name with a line about it; the
whole of what there is to say, with the example, opens once you choose.

`C-h C-h` opens a [menu](menus.md) of these, where `- c` limits a search to commands.

## The help buffer

Answers open in the `*help*` buffer, in place of what the window showed.

| Press | To |
|---|---|
| `RET` | Describe the name the cursor is on |
| `s` | Show the source of the name the cursor is on |
| `l` | Go back to the page before |
| `r` | Go forward again |
| `q` | Leave help, closing the window if a [display rule](display-rules.md) made it |

You can move, search and copy in help but not change it. Names that lead to their own help
are underlined as links.

`s` shows where a command or function is defined, and the definition: of Vyne's own Scheme,
of the Rust behind a function, or of what your init file and evaluated code define.

## At the cursor

While you type a call in a Scheme buffer, the message area shows how the function around
the cursor is called and the first sentence about it:

```text
(replace! cx start end text): Replace the text between two positions.
```

`C-c C-d` opens its help. A message, an unfinished key sequence or a search takes the
line's place. To turn it off:

```scheme
(set-setting! "documentation-at-cursor" #f)
```

Documented functions of yours are shown too. Other kinds of buffer can have lines of their
own, given by [mode](modes.md):

```scheme
(documentation-source! "text-mode"
  (list (list "TODO" "TODO: something left to be done")))
```

The name looked for is the first word of a list in brackets, as in Scheme.

## Your own commands and functions

A command made with `define-command` is described like a built-in one. To describe a
function of yours, make it with `define-documented`, which takes, after the name and
arguments, a category, a description and an example, then the body:

```scheme
(define-documented (greeting name)
  "user" "Return a greeting." "(greeting \"Ada\")"
  (string-append "Hello, " name))
```

All three are required. Defining the function again changes what calls it, as with
`define`. The form is understood at the top level of your init file and of code you
evaluate, not inside other forms except `begin`, nor in files those load.

A function made with `define` alone has no description, and `C-h .` on its name says so.
The lists of `C-h f` and `C-h x` offer only what has one.

`C-h v` says what a setting is and what it holds. Give your own settings a description:

```scheme
(define-setting "gutter-columns" 4)
(document-setting! "gutter-columns" "How many columns the gutter takes.")
```

## Showing text from your code

`(show-documentation! cx text)` shows a text as a help page. `(message! cx text)` shows a
line in the message area.

## Limits

- A source is shown as a help page, not by opening its file. For a command written in Rust
  it shows only the Scheme that declares it. Code of yours inside another form, or in files
  your code loads, has no source to show, and the page does not say which file yours is in.
- Links cannot be clicked, and are not underlined during a search. Names in the middle of a
  description are not marked, though `RET` works on them.
- Documentation at the cursor is for lists in brackets only, looks 4,096 bytes back at
  most, and a source is a fixed table: it cannot work a line out when asked. It does not
  mark which argument you are at, and shows only documented functions, not commands.
- One `*help*` buffer and its pages are shared by every window of the server.
