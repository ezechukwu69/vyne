# Help

Press `C-h` and pause to see [the help keys](which-key.md).

| Press | To |
|---|---|
| `C-h f` | Describe a function or command: how to call it, what it does, an example |
| `C-h x` | Describe a command: what it does, its keys, an example |
| `C-h k` | Describe what a key does: press the key after this |
| `C-h .` | Describe the name at the cursor, such as a function in your Scheme; in a file a [language server](language-servers.md) serves, what the server says |
| `C-h p` | Show the same [beside the cursor](#beside-the-cursor), leaving your windows as they are |
| `C-h a` | Find commands and functions whose name or description mentions a word |
| `C-h m` | Describe the buffer's [modes](modes.md) and list [their keys](#a-modes-keys) |
| `C-h b` | List the keys in effect |
| `C-h v` | Show a [setting](configuration.md)'s value and how to change it |
| `C-h e` | Show the messages so far |

In `C-h f` and `C-h x`, type part of a name and choose from the list, with `RET` or by
clicking it in the [window](gui.md). The list shows each name with a line about it; the
whole of what there is to say, with the example, opens once you choose.

`C-h C-h` opens a [menu](menus.md) of these, where `- c` limits a search to commands.

## Beside the cursor

`C-h p` (`describe-at-cursor`) shows what is at the cursor in a box just below it: in a
file a [language server](language-servers.md) serves, what the server says, formatted;
elsewhere, what help says of the name. The box takes up to half the window's lines and
goes with your next key, which does what it always does. `C-g` only puts it away. Where
there is more than fits, the last line ends in `…`: `C-h .` or `C-h f` show all of it.

Your own commands can show such a box with `show-markdown-at-cursor!`.

## A mode's keys

`C-h m` describes each mode on in the buffer, the major one and then the minor ones, and
under each the keys its keymap binds with the command each runs. `RET` on a command
describes it. Press `C-u C-h m` to choose any mode by name, on or not.

A mode's list holds only the keys of that mode. Keys that apply everywhere are not in
it: `C-h b` lists every key in effect.

## The help buffer

Answers open in the `*help*` buffer, in a popup at the bottom, which takes the
keyboard; `q` or `C-g` puts it away. See
[where Vyne's buffers go](display-rules.md#where-vynes-buffers-go) to have it elsewhere.

| Press | To |
|---|---|
| `RET` | Describe the name the cursor is on |
| `s` | Show the source of the name the cursor is on |
| `l` | Go back to the page before |
| `r` | Go forward again |
| `o` | Open the file where the name the cursor is on is [defined](#where-something-is-defined) |
| `q` | Leave help: put the popup away, or close a window a [display rule](display-rules.md) made for it |

You can move, search and copy in help but not change it. Names that lead to their own help
are underlined as links, and a click on one follows it as `RET` does, in the window
and in the terminal client.

## Where something is defined

`s` shows where a command or function is defined, and the definition: of Vyne's own Scheme,
of the Rust behind a function or a command, or of what your init file and evaluated code
define.

`o` opens the file there, with the cursor on the first line of the definition:

- **Yours:** the init file, or a file whose whole buffer you evaluated with `C-c C-b`.
- **Vyne's own:** a copy of the file Vyne was built from, which cannot be changed. For a
  command that Vyne's Rust runs, this is the Rust.

Code evaluated any other way is in no file that Vyne knows, so only `s` shows it.

## At the cursor

While you type a call in a Scheme buffer, the message area shows how the function around
the cursor is called and the first sentence about it:

```text
(replace! cx start end text): Replace the text between two positions.
```

`C-c C-d` opens its help. A message, an unfinished key sequence or a search takes the
line's place. To turn it off:

```scheme
(set-setting! 'documentation-at-cursor #f)
```

In a buffer a language server serves, [the server says](language-servers.md#what-is-at-the-cursor)
what is shown. Documented functions of yours are shown too. Other kinds of buffer can have lines of their
own, given by [mode](modes.md):

```scheme
(documentation-source! 'text-mode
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
(define-setting 'gutter-columns 4)
(document-setting! 'gutter-columns "How many columns the gutter takes.")
```

## Showing text from your code

`(show-documentation! cx text)` shows a text as a help page. `(message! cx text)` shows a
line in the message area.

`set-linked-text!` writes such a buffer with [links](plugin-ui.md#links-within-text) in
it, which is how help's own pages are drawn.

Markdown can be shown formatted: `(set-markdown-text! cx name markdown)` writes a buffer
as `set-buffer-text!` does, without the marks and with [faces](themes.md#markdown), and
`(markdown-line cx markdown)` gives the one line that says what it is about.

```scheme
(define-command "show-note" "user" "Show a note." ""
  (lambda (cx)
    (set-markdown-text! cx "*note*" "# Today\n\n- read `PLAN.md`")
    (display-buffer cx "*note*")))
```

It understands what language servers write: headings, lists, rules, blocks of code, code,
emphasis and links within a line, and backslashes. Anything else, such as a table, stays
as written. A link shows its text only.

## Limits

- Code of yours inside another form, or in files your code loads, has no source to show.
  A file's lines are those it had when evaluated: edit it, and `o` may land elsewhere
  until it is evaluated again.
- Links are not underlined during a search. Names in the middle of a
  description are not marked, though `RET` works on them.
- Documentation at the cursor is for lists in brackets only, looks 4,096 bytes back at
  most, and a source is a fixed table: it cannot work a line out when asked. It does not
  mark which argument you are at, and shows only documented functions, not commands.
- One `*help*` buffer and its pages are shared by every window of the server.
