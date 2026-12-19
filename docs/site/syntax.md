# Syntax

Vyne parses a buffer's text with a [Tree-sitter](https://tree-sitter.github.io/)
**grammar**, and uses the tree to colour the text, list its symbols, and move over
and select its parts. Parsing is done beside the editor, so typing never waits for it:
on a large file the colours may follow a moment behind.

## Grammars there are

These are built in, each with a [major mode](modes.md) that names it:

| Grammar | Mode | Files |
|---|---|---|
| `bash` | `sh-mode` | `.sh`, `.zshrc` and the like |
| `c` | `c-mode` | `.c` |
| `cpp` | `c++-mode` | `.cpp`, `.h` and the like |
| `css` | `css-mode` | `.css` |
| `dart` | `dart-mode` | `.dart` |
| `diff` | `diff-mode` | `.diff`, `.patch` |
| `env` | `env-mode` | `.env` |
| `gitcommit` | `git-commit-mode` | `COMMIT_EDITMSG` and the like |
| `go` | `go-mode` | `.go` |
| `gomod` | `go-mod-mode` | `go.mod` |
| `gowork` | `go-work-mode` | `go.work` |
| `javascript` | `javascript-mode` | `.js`, `.jsx` |
| `jsdoc` | `jsdoc-mode` | None by name |
| `json` | `json-mode` | `.json` |
| `jsonc` | `jsonc-mode` | `.jsonc`, `tsconfig.json` and the like |
| `markdown` | `markdown-mode` | `.md` |
| `python` | `python-mode` | `.py` |
| `regex` | `regex-mode` | None by name |
| `rust` | `rust-mode` | `.rs` |
| `scheme` | `scheme-mode` | `.scm`, `*scratch*` |
| `toml` | `toml-mode` | `.toml` |
| `tsx` | `tsx-mode` | `.tsx` |
| `typescript` | `typescript-mode` | `.ts` |
| `vue` | `vue-mode` | `.vue` |
| `yaml` | `yaml-mode` | `.yml`, `.yaml` |

Two more are used within others: `markdown-inline` for the text within lines of
Markdown, and [`comment`](#tags-in-comments) for what is within comments.

### Helix's languages

Every other language [Helix](https://helix-editor.com) knows, about 290 of them, has a
major mode too, named after it (`zig-mode`, `elixir-mode`, `dockerfile-mode`), with its
file names, comment form and language servers. Their grammars are not compiled into
Vyne. The first time you open a file of one, Vyne fetches its grammar's source at the
commit Helix names, compiles it with your C compiler, as for
[grammars of your own](#grammars-of-your-own), and colours the file once it is built.
Each is built once and kept. `M-x install-grammar` builds one by name at any time.

A grammar is native code from its repository, which runs with all of your permissions.
To build none by themselves, turn the setting off:

```scheme
(set-setting! 'grammar-fetching #f)
```

Their highlight, injection and text-object queries are Helix's (MPL-2.0), so the
earlier of two patterns for one part counts, as Helix has it. Their capture names are
coloured by the same faces as the built-in grammars'. Helix's indents and symbols are
not used, so these languages are not indented by their syntax and list no symbols.

`vyne health`, and `M-x language-health` in the editor, list every language with its
grammar and whether it is built, and its language servers and debuggers and whether
each is installed: see [which languages are ready](language-servers.md#which-languages-are-ready). Mint and bovex have no
grammar anywhere, so their modes only name their files.

## Choosing a buffer's grammar

The setting `grammar` names it. A mode sets it, and you can set it for the files whose
buffer or file name matches a pattern, whatever their mode:

```scheme
(set-setting-for! (list 'mode 'text-mode) 'grammar "markdown")
(set-setting-for! (list 'pattern "\\.conf$") 'grammar "yaml")
```

For `grammar`, a pattern counts before the mode, so you can give some of a mode's files
a grammar of their own. A rule for the buffer's name counts before both.

## Colours

Parts are drawn in Vyne's faces `keyword`, `function`, `type`, `string`, `number`,
`comment` and `link`, and the lines a diff adds and takes away in `diff-added` and
`diff-removed`. A grammar's queries name each part more finely, such as
`function.method.call`, and a name takes the face of its longest start that has one,
here `function`:

| Parts | Face |
|---|---|
| Functions, methods, macros, decorators | `function` |
| Types, constructors, modules and namespaces | `type` |
| Keywords, attributes, labels and lifetimes, `self` and `this` | `keyword` |
| Strings, characters, escapes | `string` |
| Numbers, booleans, constants | `number` |
| Parameters | `warning` |
| Properties and fields | `error` |
| Operators and punctuation | `muted` |
| Other variables | plain text |

You can give any of those names a face of its own: `syntax.` and the name. A longer
name's face is drawn over a shorter one's.

```scheme
(set-face! 'syntax.keyword 'foreground "#c99cf0" 'bold)
(set-face! 'syntax.function.method 'foreground "#8fd0ff" 'italic)
(set-face! 'syntax.variable.parameter 'foreground "#e0b080")
```

A theme can hold these faces too. [Colouring text](font-lock.md) by pattern is drawn
over the syntax.

To name a part the grammar's queries do not, add a pattern to its highlight query:

```scheme
(syntax-query! "rust" 'highlights "(macro_invocation macro: (identifier) @macro.call)")
(set-face! 'syntax.macro.call 'foreground "#c678dd" 'bold)
```

## Tags in comments

The comments of every language are parsed with
[tree-sitter-comment](https://github.com/stsewd/tree-sitter-comment), which finds tags
such as `TODO:` or `FIXME(name):` and addresses.

| Written | Face | Name to restyle |
|---|---|---|
| `TODO`, `WIP` | `info` | `syntax.comment.todo` |
| `NOTE`, `XXX`, `INFO`, `DOCS`, `PERF`, `TEST`, with a colon | `success` | `syntax.comment.note` |
| `HACK`, `WARNING`, `WARN`, `FIX` | `warning` | `syntax.comment.warning` |
| `FIXME`, `BUG`, `ERROR` | `error` | `syntax.comment.error` |
| An address | `link` | `syntax.link_uri` |

Without a colon after it, only `TODO`, `WIP`, `HACK`, `WARNING`, `FIXME` and `BUG` are
marked.

## Comments

`M-;` or `C-x C-;` (`toggle-comment`) makes the cursor's line a comment, or takes its
comment off. This is `gcc` in Neovim:

| In Neovim | In Vyne |
|---|---|
| `gcc` | `M-;` |
| `3gcc` | `C-u 3 M-;` |
| `gc` on a selection | Select a [region](killing.md), then `M-;` |
| `gc` over a text object | Select the part, such as `M-s a f` for a function, then `M-;` |

- Several lines are made comments unless all of them already are; then their comments
  are taken off.
- The comments start where the least indented line does. Blank lines among others are
  left alone.
- With several cursors, the lines of all of them are toggled together.

The setting `comment-string` says how a comment is written, with `%s` for what it
holds. Each built-in language mode sets it; JSON, diffs, regular expressions and JSDoc
have none. To change it:

```scheme
(set-setting-for! (list 'mode 'c-mode) 'comment-string "/* %s */")
(set-setting-for! (list 'pattern "\\.sql$") 'comment-string "-- %s")
```

It follows the buffer, not the place: within the JSX of a `.tsx` file it still writes
`//`.

## Indentation

In a buffer whose grammar has rules for it, `RET` (`newline-and-indent`) breaks the
line and indents the new one, and `TAB` (`indent-for-tab`) puts the cursor's line, or
every line of the region, where the syntax says it belongs. A cursor within the
indentation goes to the end of it; one further along stays with its text.

One step is what the setting `indent-unit` holds. It is four spaces, two in CSS,
JavaScript, JSON, TSX and TypeScript, and a tab in Go. To change it:

```scheme
(set-setting-for! (list 'mode 'c-mode) 'indent-unit "  ")
(set-setting-for! (list 'pattern "\\.lua$") 'indent-unit "\t")
```

Bash, C, C++, CSS, Dart, Go, JavaScript, JSON, JSON with comments, Python, Rust, TSX
and TypeScript have rules. Elsewhere, Scheme, YAML, Markdown and files with no grammar
among them, `TAB` inserts spaces up to the next step, or a tab where a step is one, and `RET` indents the new line as the one before, a
step further after `(`, `[` or `{`, and in YAML after `:`.

With the setting `smart-indent` on, as it starts:

- `RET` between a pair of brackets puts the closing one on a line of its own, and the
  cursor on an indented line between them.
- Typing `)`, `]` or `}` first on a line indents it as the line with its opening one.
- Without rules, `RET` indents as described above; with it off, `RET` there only
  breaks the line.

To have the old keys everywhere:

```scheme
(bind-key "RET" "newline")
(bind-key "TAB" "insert-tab")
```

- `RET` indents a new line even while the code is half written, such as after a `{`
  with no `}` yet.
- In Python and Shell, where only you may know where a line belongs, `TAB` moves a line
  only where the syntax is certain, and otherwise adds a step at the cursor. After
  `return` or `pass`, take the step back yourself.
- Lines within strings and comments that began on an earlier line are left as they are.
- With an argument, `TAB` inserts that many tabs and `RET` breaks the line that many
  times: `C-u 2 TAB` inserts two tabs.
- Rules are approximate: a formatter may lay some code out otherwise.
- In a file over 256 KB, if you type faster than it is parsed, indentation goes more
  by the line before.

## Tabs and spaces

Two settings say how a buffer is indented:

| Setting | Says |
|---|---|
| `indent-unit` | What one step is made of. Spaces, as many as you write, make `TAB` insert spaces; `"\t"` makes it insert tabs |
| `tab-width` | How many columns apart tab stops are, so how wide a tab is shown: 8 as Vyne starts |

```scheme
(set-setting! 'indent-unit "  ")
(set-setting! 'tab-width 4)
(set-setting-for! (list 'mode 'go-mode) 'indent-unit "\t")
```

Where there are no rules of indentation, `TAB` with spaces inserts them up to the next
step; `C-u 1 TAB` or `M-x insert-tab` still types a tab. Tabs already in a file are left
as they are.

### EditorConfig

A file's [`.editorconfig`](https://editorconfig.org) files are read as it is opened or
reverted, from its directory up to the first that says `root = true`:

| Property | Gives |
|---|---|
| `indent_style` | Tabs or spaces |
| `indent_size` | How many spaces a step is, where `indent_style` is `space` |
| `tab_width` | `tab-width`; without it, a tab is as wide as `indent_size` |
| `insert_final_newline` | `insert-final-newline`: when `true`, saving ends the text with a line break if it has none |
| `trim_trailing_whitespace` | `trim-trailing-whitespace`: when `true`, saving takes spaces and tabs off the ends of lines |

What they say counts before your settings and before those of a mode, and after a
setting for that one buffer or for [a directory](themes.md#settings-for-some-buffers),
a project's among them. The two that saving reads are settings like any other, so
`set-setting-for!` can turn them on for a mode or a directory too.

Two properties say how the file is written:

| Property | Gives |
|---|---|
| `end_of_line` | `lf`, `crlf` or `cr`: what every line break becomes |
| `charset` | `utf-8` (no byte order mark), `utf-8-bom`, `latin1`, `utf-16le` or `utf-16be` |

They apply to new files, and to a file already there from when it is next saved
(opening alone writes nothing, and a buffer with no changes is not saved). A file is
read by its byte order mark if it has one; one that cannot be UTF-16, having no zero
byte, is read as UTF-8 and converted by saving. `latin1` reads every byte as a
character. Saving a `latin1` file with a character Latin-1 lacks fails, saying which,
and leaves the file as it was. Other values are ignored. Without these properties a
file keeps its own line endings and is UTF-8 (a UTF-16 file then does not open).
A changed `.editorconfig` applies once the file is reverted or opened again.

## Folding

Folding shows a part's first line, with `… 12 lines` after it in a muted face, saying how many it hides, in place of all of them.

| Keys | Do |
|---|---|
| `C-c @ C-c` | `toggle-fold`: open the fold under the cursor's line, or else fold the part that starts on it, or the smallest that holds it |
| `C-c @ C-M-h` | `fold-all`: fold every outermost part, and every fold made by hand |
| `C-c @ C-M-s` | `unfold-all`: show everything again |
| `C-c @ C-M-c` | `fold-cycle`: fold every outermost part, then only those one level down, then show everything; one key goes round (`z A` in Evil) |
| `C-c @ C-r` | `fold-region`: fold the lines of the region, or with `C-u 5` that many lines from the cursor's ([by hand](#folding-by-hand)) |
| `C-c @ C-d` | `forget-fold`: forget the fold made by hand at the cursor, and show its lines |
| `C-c @ C-M-d` | `forget-all-folds`: forget all those of the window |

- In a buffer without a grammar the [language server](language-servers.md) names the
  parts, if it can. Without either, or where a grammar names none, the parts are the lines
  followed by more indented ones, down to the last of them: a heading with what is under
  it, a Python function, a YAML key. Blank lines stay inside what they are between.
- The parts are what the grammar names, such as functions, classes and comments, and,
  in the grammars with [indentation](#indentation) rules, what is between brackets that
  are on different lines. A last line that closes a part, such as with `}`, stays in
  view.
- With `(set-setting! 'fold-markers #t)` (off unless set, and by mode or buffer with
  `set-setting-for!`) the margin marks each line that starts a part with `▾` and each
  line that is folded with `▸`, in a muted face, folds made by hand among them. A click on the mark puts the cursor on
  the line and toggles the fold, as `toggle-fold` does. A line with a diagnostic's sign or
  a plugin's shows that instead, and the marks of parts come from the grammar or the
  indentation: not from a language server, and not in a buffer of over 20,000 lines. Folding itself
  needs none of this: the keys above work with the markers off.
- Moving by lines passes over what is folded. Anything else that takes a cursor into a
  fold, such as a search or `goto-line`, opens it. Moving by characters from the end of
  a folded line opens it too.
- A fold stays with its text as you edit elsewhere. Editing commands still reach folded
  text: a region that spans a fold holds all of it.
- Each window folds for itself, starting with what the window it was split from folds,
  and keeps a buffer's folds while it shows others. Folds are not saved.
- While searching, matches below a large fold may go unmarked until you reach them.
- [Relative line numbers](configuration.md) count folded lines, while `C-u 5 C-n`
  counts only those that show.

In Scheme, `syntax-folds`, `indent-folds`, `folds` and `set-folds!` give commands of your own the same
folds; the last takes any lines, with or without a grammar. `make-folds!`, `made-folds`
and `forget-folds!` do so for those [made by hand](#folding-by-hand):

```scheme
(define-command "fold-below" "syntax"
  "Fold away every line under the first."
  "M-x f o l d - b e l o w RET"
  (lambda (cx)
    (when (> (line-count cx) 1)
      (set-folds! cx (list (list 0 (- (line-count cx) 1)))))))
```

### Folding by hand

Any lines can be folded, whatever the syntax says. Select some and press `C-c @ C-r`, or
give a number, as `C-u 5 C-c @ C-r`, for that many lines from the cursor's. The fold takes
whole lines, and the cursor goes to its first. A region that ends at the start of a line
does not take that line. One line alone is not folded, as there would be none to hide
under it. [Evil](evil.md#folds) has `zf` with a motion, a text object or a selection.

- A fold made by hand stays one after it is opened, by a key, a click, a search or the
  cursor going into it: `C-c @ C-c` on any of its lines closes it again. Where a part of
  the syntax fits the line too, one that starts on the line is taken first, and then the
  smallest that holds it. In a buffer whose parts a language server names, yours is taken
  first.
- It may lie inside another fold, around one, or share only some of its lines. Each is
  kept for itself: opening the outer one shows the inner one as it was, open or closed.
  If the last line you fold has others folded under it, those are taken too.
- It moves with its text. Lines added under its first line or among the rest are in it.
  When all of its text is deleted it is gone, and undoing that does not bring it back.
  Making, opening and forgetting a fold changes no text, so undo passes over them.
- `C-c @ C-M-s` opens all of them and forgets none; `C-c @ C-M-h` closes them all again.
  `C-c @ C-d` forgets one, and `C-c @ C-M-d` all in the window.
- They belong to the window, are copied to one split from it, and are not saved: they are
  gone when the window or the buffer is closed, or Vyne stops.

## Symbols

`M-g i` (`imenu`) lists the buffer's functions, types, headings and so on, each after
those that hold it, with its first lines beside the list, in the colours of the syntax.
`RET` goes to one and sets the mark where you were. A letter and a space
[narrow the list to a kind](prompts.md#narrowing-to-a-kind): `f ` leaves the functions,
`s ` the structs and whatever else begins with s. With `C-u`, those of each kind are
listed under a heading of that kind.

C, C++, CSS, Dart, Go, JavaScript, JSON, Markdown, Python, Rust, Scheme, TSX,
TypeScript and YAML have symbols.

In a buffer a [language server](language-servers.md#going-about-your-code) serves, the
symbols are those the server lists, in any language it knows. The grammar's are used if
the server lists none: if it does not do that, is still starting, or answers with an
error, or takes more than three seconds. What you type before the list opens is kept for
it; `C-g` stops waiting.

### In the whole project

In such a buffer, what you type is also searched for in the project, if its server does
that. Where the buffer has no symbols of its own, the list opens empty, as **Symbol in
the project**. What is found is listed under **In the project**, after the buffer's own, each as
its name and the file, line and column it is at. `RET` goes there, and `M-,` brings you
back. A letter and a space narrow these to a kind as well. Beside each is what it is
within, and `deprecated` if the server says it is not to be used any more.

- The server does the matching, so a name may be listed that the letters you typed do
  not seem to fit. Some servers give nothing until you type something, and some give
  names from the libraries you use too.
- At most 200 are listed. A search that takes more than three seconds is given up.
- Nothing is searched for while the buffer's own symbols could not be had from the server.

## Moving over and selecting parts

| Keys | Do |
|---|---|
| `M-g f`, `M-g F` | Next and previous function; also `C-M-a` backwards |
| `M-g k`, `M-g K` | Next and previous class |
| `M-g ;`, `M-g :` | Next and previous comment |
| `M-g ]`, `M-g [` | Next and previous part of a name you choose |
| `M-s a f`, `M-s i f` | Select around, or inside, a function; also `C-M-h` around |
| `M-s a k`, `M-s i k` | The same for a class |
| `M-s a ;`, `M-s i ;` | The same for a comment |
| `M-s a o`, `M-s i o` | The same for a part you choose |
| `C-=`, `C-M-=` | Grow every selection by the syntax, and take that back. Without a grammar the language server grows the primary one |

Selecting a part again takes the one around it. If the cursor is in none, the next is
taken. With the mark on, the motions grow the selection.

The names to choose from are the parts the grammar's queries name, such as `function`
or `class`, and, for the motions, its capture names. Add parts of your own with a query
that captures them as `@name.around` and `@name.inside`, and symbols with `@item` and
`@name`:

```scheme
(syntax-query! "yaml" 'objects "(block_mapping_pair) @entry.around")
```

In Scheme, [the syntax functions](reference/syntax.md) give the same parts to commands
of your own.

## Grammars of your own

A grammar is native code, which **runs with all of your permissions**. Load only
grammars you trust.

Say where one comes from in your [init file](configuration.md): the address of a Git
repository, or a directory by its whole path, then if wanted the tag or commit to build
and the directory within the source that holds the grammar.

```scheme
(grammar-source! "zig" "https://github.com/tree-sitter-grammars/tree-sitter-zig" "v1.1.2")
(define-major-mode 'zig-mode "Zig" "Edit this buffer as Zig." (list "*.zig"))
(set-setting-for! (list 'mode 'zig-mode) 'grammar "zig")
(set-setting-for! (list 'mode 'zig-mode) 'comment-string "// %s")
```

One built before is loaded at once. Otherwise, when a window next opens, Vyne fetches
it with `git`, compiles it with your C compiler (`cc`, or what `CC` and `CXX` name) and
loads it, beside the editor. It is kept in the directory the setting
`grammar-directory` names, or else with Vyne's state. Naming a commit keeps what you run
the same.

`M-x install-grammar` builds one at any time, which also fetches it afresh. Answer with
a declared name, or with `name source [revision [subdirectory]]`, `-` standing for a
default. Paths with spaces cannot be given here.

If you have compiled a grammar yourself, load the library and a directory of its
queries, in place of the paths here:

```scheme
(load-grammar! "zig" "~/grammars/zig.dylib" "~/grammars/zig/queries")
```

The queries are `highlights.scm`, which is required, `outline.scm` for symbols,
`textobjects.scm` for parts, `indents.scm` for indentation and `injections.scm` for
[text in other languages](#text-in-other-languages). A grammar of a built-in one's name takes its place until
Vyne stops.

## Markdown as it reads

A buffer in `markdown-mode` is drawn as it will read while you edit it, as Obsidian's live
preview draws it. Away from the cursor:

- headings are drawn larger, in the faces `markdown-live-h1` to `markdown-live-h6`, with their
  `#` hidden;
- `-`, `*` and `+` in lists are drawn as `•`, numbers stay, and check boxes `[ ]` and `[x]` are
  drawn as `☐` and `☒`;
- emphasis, strong text, strike-through and code are drawn without their marks, and a link as its
  text in the `link` face without its brackets and address;
- block quotes get a bar `▎` before them, and fenced code is set apart: its lines have the
  background of `markdown-live-code-block`, across the row, and its fences are muted;
- tables are laid out in columns with borders `│`, `├───┼───┤`, and a box drawn above and
  below them, `┌───┬───┐` and `└───┴───┘`. Each cell is padded to the width its column is drawn
  at, with the marks inside cells hidden, and to the side the colons of the delimiter row
  say: `:---` left, `---:` right, `:---:` centred. The header row is bold, in the face
  `markdown-live-table-header`;
- `[[Note]]` is drawn as `Note`, `[[Note|alias]]` as `alias` and `[[Note#Heading]]` as
  `Note › Heading`, in the `link` face, or in `markdown-live-link-missing` when no
  [note](notes.md) has the name.

The marks show on every line that holds a cursor or part of a selection, so that you can edit
them. A fenced code block shows as written while a cursor or selection is anywhere in it. A
table stays drawn while you edit one of its cells: only the cell's own marks show, on the lines
that hold a cursor, and the columns and the box are measured with them as written, so that they
stay aligned as the cell grows. Only with the cursor, or a selection, on the delimiter row (the
`|---|---|` line) is the whole table shown as written, to change its alignment. Text drawn in place of marks wraps as it is drawn, with
wrapping on, and with lines folded; a click or a cursor movement on a hidden mark lands at its
edge. Moving by lines keeps the column in the buffer, so it can land a column or two from where
the drawn text is.

The setting `markdown-live` turns it on or off for every buffer in `markdown-mode`, and can
differ by buffer or mode with `set-setting-for!`; `M-x markdown-live-toggle` turns it off or
on in the current buffer. The faces take the theme's colours: a theme may give them its own
with `define-theme` or `set-face!`. The Markdown preview (`C-c C-p`), the help and the guides
are not in `markdown-mode` and are unaffected. The terminal client draws the same, with
headings in bold and colour rather than larger. The text is worked out from Markdown's
syntax tree once for each version of the text, and a text over 2 MiB is drawn as written.

## Text in other languages

Some text holds another language: the script and styles of a Vue file, the code blocks
of Markdown, the comments of JavaScript written for JSDoc, regular expressions. A
grammar's `injections.scm` says where, as Neovim's, Helix's and Zed's do: the part
captured as `@injection.content` is in the language that `(#set! injection.language
"name")` gives, or that the text captured as `@injection.language` names, such as the
`rust` after a Markdown code block's backticks. Common short names count, such as `ts`,
`js`, `sh`, `py` and `yml`. A language Vyne has no grammar for is left as text.

Each language's parts are read as one text, one level deep: text in a third language
within those parts is not looked for. Patterns with predicates other than `#eq?`,
`#match?`, `#any-of?` and their `#not-` forms are left out, as Neovim's `#lua-match?` is.

## Limits

- Markdown has no folding by headings yet.
- A macro's body is not coloured as code of its own language, and text in another
  language is coloured but not indented, folded or listed as symbols by that language.
- A text over 16 MiB is not parsed.
- A very long window of dense code is coloured only up to 10,000 parts.

See also [Adding a language](adding-a-language.md), which takes a new language through its mode, grammar and server.
