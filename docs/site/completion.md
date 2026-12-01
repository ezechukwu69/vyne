# Completion

As you type, Vyne offers ways to finish the word in a small list at the cursor. They come
from, in this order:

- the [language servers](language-servers.md) of the file, if any serve it;
- in Scheme, [the names Vyne knows](#names-in-vynes-scheme) where a call takes one;
- [sources you add](#your-own-sources) in Scheme;
- the words of your open buffers, the nearest to the cursor first.

Where what you type is a path beginning with `./`, `../`, `~/` or `/`, the names in that
directory are offered. A path that begins with `/` is taken for one once it has a second
`/`, or when you ask.

The list opens once a word has two characters, and straight after a character the server
asks to be asked after, such as `.`. It narrows as you go on.

| Keys | While the list is open |
|---|---|
| `C-n`, `<down>` | `completion-next`: choose the next one |
| `C-p`, `<up>` | `completion-previous`: choose the one before |
| `TAB` | `completion-accept`: take the chosen one |
| `RET` | `completion-accept-chosen`: take the chosen one, the first until you move; if that is just what you typed, start a new line as usual |
| `C-g` | `completion-close`: close the list |

Any other key does what it always does. Moving the cursor off the word closes the list.
To start a new line while a longer word is offered, press `C-g` and then `RET`.

| Keys | Do |
|---|---|
| `C-M-i` | `complete`: offer completions here, even of one character or none |

To open the list only when you ask, turn the setting off:

```scheme
(set-setting! 'completion #f)
```

It can differ by mode or buffer:

```scheme
(set-setting-for! (list 'mode 'markdown-mode) 'completion #f)
```

## Documentation

With `completion-documentation` on, what a language server says of the chosen candidate
is shown under the list, formatted, in up to six rows:

`(set-setting! 'completion-documentation #t)`

It follows your choice as you move. A server that says this only when asked is asked
about one candidate at a time. The words of buffers, files and names that scripts offer
have none.

## Symbols

Before each completion is a symbol for what it is, where that is known:

| Symbol | What |
|---|---|
| `ƒ` | A function, method or constructor |
| `▫` | A variable or value |
| `◦` | A field or property |
| `π` | A constant or a member of an enumeration |
| `◆` | A class, structure or enumeration |
| `◇` | An interface or type parameter |
| `▤` | A module or folder |
| `▯` | A file |
| `§` | A keyword or operator |
| `…` | A snippet |
| `→` | A reference |
| `↯` | An event |
| `●` | A colour or face |
| `≡` | A word of text |

Each is drawn in the face of its kind of syntax. `(set-setting! 'completion-icons #f)`
shows none.

## What a word is

A word is letters, digits and the characters in the setting `completion-characters`, `_`
unless a mode says otherwise: Scheme words may hold `-`, `?` and the like.

```scheme
(set-setting-for! (list 'mode 'yaml-mode) 'completion-characters "_-")
```

Words are taken from the text around the cursor and from your other buffers, but not from
Vyne's own, such as `*messages*`. Typing a capital makes matching mind case.

## Names in Vyne's Scheme

In a `scheme-mode` buffer, such as `*scratch*` or your init file, Vyne offers the names
there are where a call is being given one, with no language server:

| In a call of | Offered |
|---|---|
| `set-setting!`, `setting`, `set-setting-for!` and the like | settings |
| `set-face!`, and the face of `font-lock!` | faces |
| the command of `bind-key`, `bind-key-in` and `run-command!` | commands |
| `(list 'mode` …, `set-major-mode!`, `file-mode!` and the like | modes |
| `add-hook!`, `remove-hook!` and `run-hooks!` | hooks |

Type two characters of the name, quoted or in a string, or press `C-M-i` to see them all.

## Your own sources

A source is a procedure that is given the word being typed and returns candidates, each a
string, or a string with a note to show beside it:

```scheme
(define-completion-source! 'greetings
  (lambda (word) (list "hello" (list "howdy" "informal"))))
```

Vyne asks each source once for a word, as a [task](tasks.md) beside your typing, and
offers those that begin with what you have typed. Defining a source of the same name
replaces it.

## Your own snippets

A snippet source needs no language server. Its procedure is given the word being typed
and the buffer's major mode, and returns snippets, each a list of the word that offers
it, its body and perhaps a note:

```scheme
(define-snippet-source! 'rust
  (lambda (word mode)
    (if (equal? mode "rust-mode")
        (list (list "fnn" "fn ${1:name}(${2:value}: ${3:i32}) {\n\t$0\n}" "function")
              (list "test" "#[test]\nfn ${1:name}() {\n\t$0\n}"))
        (list))))
```

In a body, `${1:name}` is a place to fill in that holds `name` to begin with, `$2` an
empty one, and `$0` where to end up; `\n` breaks the line and `\t` is one step of the
buffer's indentation. Write `\\$` for a dollar. Snippets are offered where their word
begins with what you have typed, marked `…`, and gone through
[as any snippet](#snippets). Put the definition in your
[init file](configuration.md#the-init-file).

## Imports

A server may add more than the word, such as an import at the top of the file. It is
made as you take the candidate. Some servers say this only when asked, so Vyne asks
about each candidate as it is chosen.

## Snippets

Some candidates, a server's or [your own](#your-own-snippets), are snippets: text with
places for you to fill in, such as
the arguments of a call. When you take one, what the first place holds is selected, so
that typing replaces it. A snippet with no such place leaves the cursor where it says,
inside the brackets of a call with no arguments, say. Its further lines are indented as
far as the line you took it on.

A place that the snippet writes more than once is selected everywhere at once, so
what you type goes into each.

Where a snippet has places to go to after the first, `TAB` selects the next and `M-TAB`
the one before. At the last place, which is where the snippet says to end up or else
the end of its text, the snippet is done with and `TAB` does what it did before. Moving
the cursor out of the snippet leaves it too. While candidates are offered, `TAB` takes
the chosen one; a candidate with places of its own then takes over.

The keys are in a keymap called `snippet`:

```scheme
(bind-key-in "snippet" "C-j" "snippet-next-place")
```

## What does not work yet

- A place named before the snippet says what it holds starts out empty there, and
  fills as you type.
- A place within another that is repeated is edited only where it is written first.
- A snippet taken within another takes its place: the places of the outer one are not
  returned to.
- Documentation is not shown beside the list, only under it.
- A candidate taken the instant it is chosen, before its server has said what else it
  adds, goes in without that, such as an import.
- There is no completion at several cursors.
- The list cannot be clicked.
