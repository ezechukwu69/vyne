# Language servers

A **language server** is a program that understands a language: it checks your code as you
type. Vyne starts one when you open a file it serves, and sends it only what you change.

Vyne shows what a server finds wrong, goes where it says things are, shows what it says
of a name, completes what you type, and renames and lays out your code with it.

## What you need

Install the server so that the command below is on your `PATH`.

| Files | Command | Name |
|---|---|---|
| Rust | `rust-analyzer` | `rust-analyzer` |
| TypeScript, TSX, JavaScript | `typescript-language-server --stdio` | `typescript` |
| Python | `ty server`, `pyrefly lsp`, `basedpyright-langserver --stdio` or `pyright-langserver --stdio`: the first found, see [below](#several-servers-for-one-language) | `ty`, `pyrefly`, `basedpyright`, `pyright` |
| Go | `gopls` | `gopls` |
| C and C++ | `clangd` | `clangd` |
| Dart | `dart language-server` | `dart` |
| Shell | `bash-language-server start` | `bash` |
| HTML | `vscode-html-language-server --stdio` | `html` |
| CSS | `vscode-css-language-server --stdio` | `css` |
| JSON | `vscode-json-language-server --stdio` | `json` |
| YAML | `yaml-language-server --stdio` | `yaml` |
| TOML | `taplo lsp stdio` | `taplo` |
| Vue | `vue-language-server --stdio` | `vue` |
| | `typescript-language-server --stdio` | `typescript-vue` |

If a command is missing, a message says so the first time. Vyne looks where your shell does,
also when it is [opened as an app](running.md#the-programs-vyne-finds); after installing a
server, open the file again, and if your `PATH` changed, stop Vyne with `vyne stop` first.

Python's (Pyright 1.1.414), shell's (bash-language-server), HTML's and CSS's (the
`vscode-*-language-server` programs) were run for real on small projects, as were
the others above that are installed here: each gave diagnostics or, for shell without
ShellCheck, hover. Shell's server finds mistakes only through [ShellCheck](https://www.shellcheck.net),
so install that too. HTML's and CSS's servers are given their settings as they ask,
as they check nothing without them. `cargo test -p vyne-server --test all language:: -- --ignored
the_servers_installed` runs this again for those installed (`ONLY=pyright-langserver` for one).

## Keys

What you ask of a language server is under `C-c c`, for "code". Type `C-c c` and then:

| Key | Does | Key | Does |
|---|---|---|---|
| `a` | Code actions | `d` | Go to the declaration |
| `r` | Rename | `t` | Go to the type's definition |
| `f` | Format | `i` | Go to an implementation |
| `s` | Signature | `c` | Callers |
| `k` | What is at the cursor | `C` | Callees |
| `l` | Run a code lens | `p` | Supertypes |
| `L` | Code lenses on or off | `P` | Subtypes |
| `h` | Inlay hints on or off | `o` | Follow a link |
| `e` | Inline diagnostics on or off | `m` | Moniker |
| `n` | Select linked names | `g` | The servers' log |
| `A` | Answer a server's question | `R` | Restart the servers |

`M-.` goes to a definition, `M-?` lists references, `M-,` goes back, and `M-g n` and
`M-g p` go between [diagnostics](#diagnostics). Where there are several places to go to,
each is listed with its path from the project's root (in full if it is outside), its line
and column, and the line of code. The places of `M-?` are a buffer of their own, like
[project search's results](project-search.md#editing-references). To bind a key of your own in the group:

```scheme
(bind-key "C-c c x" "lsp-restart")
```

## Diagnostics

What a server finds wrong is marked in the text, whether it sends that by itself or
only when asked; Vyne asks when you pause after a change. Errors, warnings and other notes each have
a colour. Put the cursor on a mark to read it in the line below the windows.

| Keys | Do |
|---|---|
| `M-g n` | `next-diagnostic`: go to the next one |
| `M-g p` | `previous-diagnostic`: go to the one before |
| `C-c !` | `list-diagnostics`: [list everything that is wrong](formatting.md#everything-wrong) |

Some servers, `rust-analyzer` among them, also report files you have not opened. What they
say is kept, listed by `C-c !` with its file, and marked in the text once the file is
opened. It is kept until the server says the file is clean, or stops. In the list, the
column of a file that is not open is the server's, so on a line with other than plain
letters before the place, `RET` may land a little off it until the file has been opened.

A symbol beside the line number marks each line that something starts on: `✖` for an error,
`▲` for a warning, `●` for a note and `·` for a hint. The worst on a line wins. The
settings `diagnostic-error-sign`, `diagnostic-warning-sign`, `diagnostic-info-sign` and
`diagnostic-hint-sign` change them, and an empty string shows none. They are shown in
[the margin](themes.md#the-margin), which widens to fit them.

What is wrong is also written in the text. Each line ends with the first words of the worst
thing on it, and `(+1)` if there is one more. On the cursor's line the whole of every one is
written on rows below it, parted to fit the window; these rows are not part of the file.
`M-x toggle-inline-diagnostics` goes round three ways for the buffer: at the end of the
line, **under the line**, and off. Under the line, each diagnostic has rows of its own below
its line, with a `└─` at its column and a `│` from the ones to its left that stack above it;
long messages are parted over up to four rows. The setting `inline-diagnostics-style` (`"end"`
or `"under"`) picks it for all buffers, and `inline-diagnostics` turns them all off:

```scheme
(set-setting! 'inline-diagnostics-style 'under)
```

```scheme
(set-setting! 'inline-diagnostics #f)
```

To keep the other lines clear and have only the cursor's written, in full below it, set
`inline-diagnostics-lines` to `current` (under the line, only the cursor's line has rows). Margin symbols and underlines show on every line
either way.

```scheme
(set-setting! 'inline-diagnostics-lines 'current)
```

Where a server says what other places a diagnostic is about, each is written on a line of
its own under it, with its file and line. Code a server says nothing uses is faded, and
code it says is deprecated is struck through, whether a diagnostic or the
[colouring](#colours) says so.

The colours are the faces `diagnostic-error`, `diagnostic-warning`, `diagnostic-info` and,
for unused code, `diagnostic-unused` of the [theme](themes.md). Deprecated code is in the
face `deprecated`, which strikes it through in a theme that gives it no look of its own.

## Colours

A server that says what each part of a file is, as `rust-analyzer` and `clangd` do, has
the text coloured by that over the colours of its [grammar](syntax.md): a type, a
parameter and a method look as the theme draws those, wherever the grammar could not tell
them apart. Comments keep the grammar's colours, which mark [tags](syntax.md) in them.
What the server says more of a name counts too: one from the language's own library is
drawn as built in (`syntax.function.builtin`, `syntax.type.builtin`), one that cannot be
changed as a constant (`syntax.constant`), and a documentation comment can be given a face
of its own (`syntax.comment.documentation`). They come a moment after you stop typing. A server that can
say what changed since it last answered is asked for only that. The built-in themes draw variables,
parameters and properties like other text: [give them a face](themes.md) such as
`syntax.variable.parameter` or `syntax.property` to set them apart.

To keep to the grammar's colours:

```scheme
(set-setting! 'semantic-highlighting #f)
```

## Completion

What a server offers for the word you are typing is in [the completion list](completion.md),
before words from your buffers.

## Signatures

As you type the arguments of a call, the server's signature of the function is shown in a
small box above the cursor, with the argument you are on picked out. Under it are what is
said of that argument, if the server says anything, and then, more quietly, the first
paragraph about the function. The line below the windows names it too, with that argument
in brackets. Both follow the cursor and go once it has left the call, or at `C-g`.

| Keys | Do |
|---|---|
| `C-c c s` | `signature-help`: show the signature of the call the cursor is in, and again for the next of several |

The server says which characters, usually `(` and `,`, make Vyne ask. To have it ask only
when you do, turn the setting off:

```scheme
(set-setting! 'signature-help #f)
```

Where there are several signatures of one name, the one the server picks is shown, with how
many there are. `C-c c s` steps to the next, and the one you step to stays as you type on.

## What is at the cursor

When you pause, the message area shows how the thing at the cursor is declared, or else
the first line of what the server says of it. It goes once the cursor moves on, and gives
way to a signature or to what is wrong there.

What servers write in Markdown, here and in the box of a signature, is shown formatted:
its marks are left out, headings and emphasis stand out, and blocks of code are set in and
coloured as their language is. The [faces](themes.md#markdown) of headings and emphasis
are yours to change. The command-line client shows the text without the faces.

`C-h .` shows all of it in `*documentation*`. While that buffer holds what a server said,
it is brought up to date: with all that is said of a signature as it is answered, and of
the thing at the cursor when you pause.

`C-h p` shows all of it in a box [beside the cursor](help.md#beside-the-cursor) instead,
as far as it fits.

The setting `documentation-at-cursor` turns this off, for all buffers or some.

## Other uses of a name

Pause with the cursor on a name and its other uses in the buffer are marked, where the
server says them. The marks stay while the cursor is on one of them and the text is
unchanged. Their face is `symbol-highlight`.

While `rename-symbol` asks for the new name, every place of the name is marked the same way
in every window that shows the buffer, until you give the name or press `C-g`. They are asked
of the server once typing pauses.

To turn this off, for all buffers or some:

```scheme
(set-setting! 'symbol-highlights #f)
```

## Code lenses

Some servers offer to do things at a line, such as running the test that starts there or
showing how often something is used. What they offer is written in a row of its own above
the line, in line with its code, as `Run | Debug`.

| Keys | Do |
|---|---|
| `C-c c l` | `run-code-lens`: run what is offered on the cursor's line, choosing if there are several |

In a window you can also click the row. `M-x toggle-code-lenses` hides them in the buffer and
shows them again, and the setting `code-lenses` does so for all.

Many lenses the server carries out itself. Of those meant for the editor, Vyne does the
ones that list places, such as `rust-analyzer`'s `1 implementation`: it goes to the only
one, or has you choose, and `M-,` brings you back. For any other it says that it cannot.

A `Run` lens of `rust-analyzer`, above a test or `main`, runs it as
[a compilation](processes.md): the output is in `*compilation*`, the places it names can
be gone to, and `M-x recompile` runs it again. The program is started with the words the
server gives, with no shell in between. A `Debug` lens builds the test or binary the
same way, as a compilation (`cargo test --no-run` or `cargo build`, told to report what
it made as JSON), and only if that succeeds starts it under [`lldb`](debugging.md) with
the test's name and the other arguments the server gave. It needs `lldb-dap`; the build
stays in `*compilation*`, and `C-c d R` runs the program again without building it.
`clangd` offers no code lenses.

## Inlay hints

A server can say more of your code than is written in it, such as the type a name has
or what an argument you pass is called. Vyne writes these quietly **where they belong**:
a type after its name, and an argument's name before what you give for it. They are not
part of your text: the cursor passes over them, and they are not saved or copied.

In a window that [wraps its lines](themes.md#long-lines), they are at the ends of the lines
instead, as `total: u32` and `count: 10`, since wrapping leaves no room within them.

They are off until you ask for them, with `M-x toggle-inlay-hints` for one buffer or:

`(set-setting! 'inlay-hints #t)`

They are asked for again a moment after you stop typing, and take the face `inlay-hint`.

## Going about your code

| Keys | Do |
|---|---|
| `M-.` | `go-to-definition`: go to where the thing at the cursor is defined |
| `M-?` | `find-references`: list where it is used in a buffer to go through and [edit](project-search.md#editing-references) |
| `M-,` | `go-back`: return to where you were |
| `M-g i` | [`imenu`](syntax.md#symbols): go to one of the symbols the server finds in the buffer, or [search the project](syntax.md#in-the-whole-project) for one |
| `C-h .` | Show what the server says of it, such as its type, in `*documentation*`, a popup at the bottom |
| `C-h p` | `describe-at-cursor`: show the same in a box beside it, until the next key |

`go-to-declaration`, `go-to-type-definition` and `go-to-implementation` work like
`M-.`. If there are several places, you choose one from a list.

These have no keys, and are run with `M-x`:

| Command | Does |
|---|---|
| `find-callers` | Lists where the function at the cursor is called, one line for each call |
| `find-callees` | Lists what it calls |
| `find-supertypes` | Lists the types the type at the cursor is a kind of |
| `find-subtypes` | Lists the types that are a kind of it |
| `follow-document-link` | Goes to the file the link at the cursor leads to. A web address is only shown |
| `show-moniker` | Shows the name a thing goes by between projects |
| `select-linked-names` | Selects a name with those edited along with it, such as the two tags of an element, so that what you type changes them all |

A server has to offer each of these.

In a buffer without a [grammar](syntax.md), the server also says what can be
[folded](syntax.md#folding) and what `C-=` selects. With a grammar, the grammar does.

You can go on typing while a server looks. If you change the text or move the cursor
before it answers, the answer is dropped.

A server may also ask a question that offers answers. If it asks while carrying out
something you chose, you pick one from a list at once. At other times, such as while it
starts, the question is read out, and `M-x answer-language-server` lets you answer it
when you wish. That also brings back one you left with `C-g`.

What a server says of its own accord, its errors and warnings and that it has stopped,
is shown in the message area of every window, and `C-h e` shows it again. A prompt or a
search you are typing in stays as it is. The same words of one server are shown once a
minute at most; repeats in between go only to the server's log.

A server may also ask to have a file shown while it carries out something you chose.
Vyne goes there, and `M-,` brings you back. Web pages and anything else outside Vyne are
not opened.

## Libraries

A file you are taken to that is a library's is opened read-only, so that you do not
change it by accident. That is a file a package manager or a toolchain keeps, such as
under `node_modules` or Cargo's registry, or one outside the
[project](projects.md) you came from. `C-x C-q` (`toggle-read-only`) lets you change
it. A file you already have open is left as it is, and so is one you open yourself.
To open them all as any other file:

`(set-setting! 'read-only-libraries #f)`

## Changing your code

| Keys | Do |
|---|---|
| `C-c c r` | `rename-symbol`: give the thing at the cursor another name, wherever the server finds it |
| `C-c c f` | `format-buffer`: have the server lay out the buffer, or only what is selected |
| `C-c c a` | `code-actions`: choose from what the server offers to do here, such as a fix. They are listed by kind, with what each puts right; type `fix` or `refactor` and a space to list one kind |

To rename, put the cursor on a name, press `C-c c r`, edit the name offered and press `RET`.

- A change to several files is made **all together or not at all**. If any of them has
  changed since the server was asked, or has unsaved changes the server has not seen,
  nothing is changed and Vyne says why.
- Files that were not open are opened. **Nothing is saved for you**: `C-x s`
  [saves them](buffers.md). Each file is undone by itself.
- Formatting tells the server what a step of indentation is, from the setting
  `indent-unit`. A server may go by a style of its own instead: `clangd` follows the
  project's `.clang-format`, or its own style without one.
- A server may ask to change files while it carries out something you chose. It cannot
  change anything otherwise.
- A change written as a snippet goes in as its text, without a place in it being selected.

### As you type

`(set-setting! 'format-on-type #t)` has a server lay out what you have just typed, after
the characters it names: `clangd` after a new line, and Vue's also after `;` and `}`.
Nothing waits for it and nothing is said. Its changes are undone by themselves, so
`C-/` once takes back only them. If you have typed on before it answers, they are
dropped. It is off unless you turn it on, and it can be on in some buffers only.

### Making, renaming and deleting files

Some changes make, rename or delete files, such as a fix that moves a module into a file
of its own. Vyne does these at once on disk, after changing the text:

- **A new file is made empty.** What goes in it is in its buffer, for you to save.
- A renamed file's buffer follows it to the new name, with whatever it holds.
- A deleted file's buffer is closed.
- Nothing is done if it would lose unsaved changes, reach outside the project the server
  was started for, or rename a folder that has files open in it.
- A file is replaced only if the server says it may be.

With `preview-server-changes` on, the diff begins with a line for each of these, and none
is done until `C-c C-c`. If one fails on disk, those before it stay done, and Vyne says
how far it got. **Undo brings back text, not files.**

The other way round, files you make, rename or delete in a [directory
listing](dired.md) or the [explorer](explorer.md) are told to the servers of those
files that ask to hear of them, as `gopls` and TypeScript's do, so that what they know
stays right.

A server that asks to be asked **before** files are renamed, deleted or made, as TypeScript's
does, may change other text first, such as the lines that import a file you rename. Its
changes are made in buffers and **not saved**: Vyne says so, and you save them yourself.
Then the files are renamed. Where the server takes more than two seconds, or its changes
no longer fit because you typed meanwhile, the files are renamed without them and Vyne
says why. With `preview-server-changes` on, the files wait until you have applied or
discarded the diff; discarding it renames them all the same. Every server that asks is asked in turn, about each kind of change (renames,
deletions, new files) among the files it says it cares about.

### When you save

A server that asks to is told that a file is about to be saved, and may change it first,
as some do to put imports in order. The changes are made to the buffer, where undo takes
them back, and are what is written.

No diff is shown first, even with `preview-server-changes` on. Saving does not wait long: after a second, or if you have typed meanwhile, the file is
written without them. Writing to another file (`C-x C-w`) asks no server. Where several
serving a file would change it, only the first is asked.

A server may mark changes as ones to be agreed to, as for a name also found in
comments. Those are always shown first, as below, whatever the setting says, and the diff
begins with what the server says of them. All the changes are made or none: you cannot
take some and leave others. A save that would have such changes made is done without them.

### Seeing changes first

With `preview-server-changes` on, nothing is changed at once. Renaming, formatting and
code actions show what they would change as a diff, in the buffer `*server changes*`
[to the right of yours](display-rules.md#where-vynes-buffers-go): each file under its
name with how many lines it gains and loses, and the words that differ marked within
lines that are replaced. [Diffs](diffs.md) says how they are written.

`(set-setting! 'preview-server-changes #t)`

There, `M-n` and `M-p` [go from change to change](diffs.md#moving-between-changes),
`C-c C-c` makes the changes and `C-c C-k` drops them. They are made only if
every buffer they touch is as it was when they were shown. Files opened just for them
are closed again if they are dropped. One diff waits at a time: newer changes take the
place of older ones. A server that asked for the changes itself is answered when you
decide.

## While a server is busy

A server that reports its work, such as `rust-analyzer` while it indexes, has it named
on the [status line](status-line.md), with how far it is if it says: `rust-analyzer:
Indexing 40%`. One piece of work is shown at a time.

What servers log, and their messages that are not errors or warnings, are kept in
`*language-server-log*`: `M-x view-language-server-log` brings it up at the bottom. Like `*messages*`, it
keeps the latest thousand lines.

To see more of what a server is doing, ask it for a trace:
`(set-language-server-trace! "gopls" "messages")`, or `"verbose"` for more with each
message. It goes into the same log, and a server need not send any. The server is started
again; `""` asks for nothing.

## Files that change on disk

A server may ask to be told when files change outside the editor: a build writing
`Cargo.lock`, a checkout of another branch, a file made in a terminal. Vyne then follows
the files of the project for that server and tells it of each file made, changed or
deleted that its patterns name, a moment (about a tenth of a second) after the changes
stop. `.git`, `target` and `node_modules` are not followed. The following ends as the
server drops its request, or stops.

Servers also register and drop other parts while they run, such as formatting. Vyne takes
those it uses (hover, completion, code actions, formatting, rename, inlay hints, semantic
tokens, diagnostics and the rest of what these pages describe) as if the server had
offered them as it started, and answers any other request successfully without doing
anything. A registration that names only some files is taken for all of them.

## If a server stops

Vyne starts it again after 1, 4 and 16 seconds. After that it is left stopped:
`M-x lsp-restart` starts it.

## Parts a server goes without

A server that cannot cope with some part of the protocol is tried without it, and Vyne
says so:

- One that answers `initialize` with an error is started again without what the error
  names; if it names nothing, without the extras it can best do without, one at a
  time, and then without everything.
- One that ends before it has started is started again, then without the extras, then
  without everything, within the three restarts.
- One that says it knows no such request is not asked for that again. The question
  goes on to the next server of the file.
- One that stops twice over the same request is started again without it. So is one
  that stops twice having said nothing since it was told of a saved file or of its
  settings: it is no longer told.

What a server is to go without is also noted in the log of language servers, which
`M-x view-language-server-log` shows.

This lasts until the server is next declared or changed, or `M-x lsp-restart`, which
tries everything again.

To turn parts off yourself, such as one server's diagnostics where another's are
enough:

```scheme
(disable-language-server-features! "typescript" (list "diagnostics" "code-lens"))
```

The parts are `experimental`, `progress`, `configuration`, `workspace-folders`,
`diagnostics`, `code-lens`, `completion`, `signature-help`, `hover`, `highlights`,
`code-action`,
`rename`, `format`, `commands`, `definition`, `declaration`, `type-definition`,
`implementation`, `references`, `symbols`, `did-save`, `call-hierarchy`,
`type-hierarchy`, `document-links`, `monikers`, `pull-diagnostics`, `will-save`,
`semantic-tokens`, `folding-ranges`, `selection-ranges`, `on-type-formatting`,
`linked-editing` and `inlay-hints`. Each call replaces the last, and
`(list)` brings everything back. What a server says is wrong stays on screen until it
next says something, or its file is opened again.

## Your own servers

`define-language-server!` takes a name, the command, the major modes served (each with
what the protocol calls the language) and the files that mark a project's root. A name
already used is replaced:

```scheme
(define-language-server! "rust-analyzer" (list "rustup" "run" "stable" "rust-analyzer")
  (list (list "rust-mode" "rust"))
  (list "Cargo.lock" "Cargo.toml"))
```

Two more can follow: a regular expression that a file's path must match, and the options
the server is given as it starts, in JSON. Give `""` for the first to serve every file:

```scheme
(define-language-server! "deno" (list "deno" "lsp")
  (list (list "typescript-mode" "typescript"))
  (list "deno.json")
  "/deno/"
  "{\"enable\": true}")
```

A command that is empty takes a server away:

```scheme
(define-language-server! "bash" (list) (list) (list))
```

## Which languages are ready

`vyne health` lists every language in a terminal, as `hx --health` does: its
Tree-sitter grammar (built in, built, fetched when a file is first opened, or none),
then its language servers and debuggers and whether each program is installed.

```bash
vyne health
```

`✓` is installed, `✗` is not, and `–` is a server of a group that is installed but not
the one picked. What your `init.scm` or a package declares, or declares over something
of Vyne's, is marked `*`, and those languages come first; then Vyne's own, then those
from Helix.

`vyne health rust` shows one language in full: its files, where each program is, which
server of a group runs and why, and what is missing. It takes a mode's name with or
without `-mode`, a title or a grammar, and a name it does not know is an error that
suggests close ones.

```bash
vyne health rust
```

It needs no running editor and does not touch one. It loads your packages and
`init.scm` in a process of its own, with no socket, so nothing is restored or saved,
and no language server, debugger, agent or grammar fetch is started. A function of
Vyne's that would write, send or start something at the top of the file is refused and
named. The rest of your init file does run, as it does when the editor starts: what it
does with Steel's own functions, such as writing a file or running a program, it does
here too.
`VYNE_NO_INIT` and `VYNE_SAFE` leave it out. To know whether Python's debug adapter is
there it asks `python3` whether it can find `debugpy`, and on macOS it asks `xcrun`
for `lldb-dap`. Programs are looked for on the terminal's `PATH`, which a window
started from the Dock may not share.

In the editor, `M-x language-health` shows the same list.

## Several servers for one language

Python has four servers, and you need only one of them. They are declared as a group,
`python`, in the order `ty`, `pyrefly`, `basedpyright`, `pyright`, and the first whose
program is on your `PATH` is the one that runs. `M-x list-language-servers` shows which
ran and why, and what each of the others is doing:

```text
python: pyrefly, the first of ty, pyrefly, basedpyright, pyright that is on PATH
  ty: not on PATH
  pyrefly: run
  basedpyright: not on PATH
  pyright: on PATH, not run
```

Programs are looked for when a file is first opened, and again by `M-x lsp-restart`.
To change what runs:

```scheme
;; Name one outright, installed or not.
(set-setting! 'python-language-server "basedpyright")
;; Or run every one found, each reporting what it finds.
(set-setting! 'python-language-servers-together #t)
;; Or change the order; the servers are declared already.
(define-language-server-group! "python" (list "pyright" "ty" "pyrefly" "basedpyright"))
```

For other languages, `define-language-server-group!` takes the names of servers
declared with `define-language-server!`. Define the settings `NAME-language-server`
(a string) and `NAME-language-servers-together` (true or false) with `define-setting`
for a group of your own.

## A server's settings

Settings a server reads while it runs are written in JSON, named as its own documentation
names them:

```scheme
(set-language-server-settings! "gopls" "{\"gopls\": {\"staticcheck\": true}}")
```

The server is given them as it starts and whenever it asks. Setting them again replaces
all that was set, and starts a running server again; `""` sets nothing. Say this after
declaring a server, since declaring it again drops its settings. Vyne's own server names
are in the table above.

To change a few settings and keep the rest, set them over the others. Objects are gone
into, and any other value takes the place of the one there:

```scheme
(override-language-server-settings! "gopls" "{\"gopls\": {\"gofumpt\": true}}")
```

This server is now told both `staticcheck` and `gofumpt`. What is set over, and what
is turned off, stays when the server is declared or its settings are set again, so it
can be said before or after a configuration that does either.

## Several servers of one file

Where more than one server serves a file, each is told of it and what each finds wrong is
shown. What each offers to complete a word is offered in one list; a server that takes
more than a second longer than the first is left out.

A question, such as where a name is defined, goes to the first server, by name, that
answers its kind, and on to the next if that one has nothing. So do renaming and
formatting. Signatures and code actions come from the first server that offers them.

## Vue

A `.vue` file is served by two servers: Vue's, for templates and styles, and a TypeScript
server for the script. Install both commands of the table, and `typescript`. Vyne gives
the TypeScript server the plugin that comes with `vue-language-server`, and passes what
Vue's server asks of it from one to the other. Your project needs the `vue` package
installed: without it the types of what a template uses are unknown, and renaming
something in the script leaves its uses in the template as they were.

`.vue` files are [highlighted](syntax.md#text-in-other-languages): the template as Vue, `<script>` as JavaScript or the language its `lang` names, `<style>` as CSS, and the expressions as TypeScript.

### Servers that work together

For another pair like this one, say which server's requests another answers:

```scheme
(forward-server-requests! "vue" "tsserver/request" "typescript-vue"
                          "typescript.tsserverRequest" "tsserver/response")
```

That is: when `vue` sends the notification `tsserver/request`, have `typescript-vue` run
its command `typescript.tsserverRequest`, and send `vue` what came of it as
`tsserver/response`. Declaring a server again ends this, so say it again afterwards.

In a server's options, `${package-of:program}` stands for the directory of the package a
program on your `PATH` belongs to, which is how the TypeScript server is told where Vue's
plugin is.

## Safety

A server runs with all of your permissions, and some run code of the project they look at:
`rust-analyzer` runs build scripts and macros. Only your own Scheme can declare servers; a
project's settings cannot. To run none:

```scheme
(set-setting! 'language-servers #f)
```

To turn them off only for some buffers, give the files of a directory, a mode or buffers
by name their own value:

```scheme
(set-setting-for! (list 'under "/home/ada/untrusted") 'language-servers #f)
(set-setting-for! (list 'buffer "scratch.py") 'language-servers #f)
```

A project can do the same for itself with the line `language-servers false` in its
[settings file](projects.md#settings-of-a-project). That file can only turn servers off:
`true` there is passed over. It applies once you have opened a file of the project and
agreed to the file, so a server may already have started by then, and is closed. To keep
one from ever starting in a directory, use the rule `under` above.

See also [Adding a language](adding-a-language.md), which takes a new language through its mode, grammar and server.
