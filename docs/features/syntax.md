# Syntax

How Tree-sitter fits into Vyne. What it does for the user is in
[the user page](../site/syntax.md); why it is built so is in decisions
[0018](../decisions/0018-tree-sitter.md) and
[0019](../decisions/0019-loading-grammars.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-syntax` | Grammars and their queries, trees, highlights, symbols, parts |
| `vyne-grammar-loader` | Fetching, compiling and opening a user's grammar; the only unsafe code |
| `vyne-core/src/syntax.rs` | Which grammar a buffer has and keeping its tree in step |
| `vyne-server` | The threads that parse, and the faces a view sends |
| `vyne-script/src/syntax.rs`, `syntax.scm` | Functions and commands |

Tree-sitter's own types stay in `vyne-syntax`.

## Parsing

- Each open buffer keeps its tree. After an event, `Editor::settle_syntax` looks at the
  buffers shown in windows: it moves each tree along the changes since it was last,
  from the buffer's change log, and if the text has changed asks for a parse with
  `Effect::Parse`. A tree whose changes are no longer all known is dropped.
- A job holds a snapshot of the text and the moved tree. The server runs jobs on two
  threads of their own, and returns `Event::Parsed`.
- A buffer has one job at a time. A job is not stopped because the text changed, or a
  large file would never be parsed while someone types; it is stopped when its buffer
  or grammar goes.
- A result arrives for an older version: it is moved along the changes since, so what
  is drawn is never placed against other text.
- Grammars are compared by identity, so loading one again under a name parses afresh.

## Texts within texts

After the main tree, two more may be parsed over parts of it: the text within lines of
Markdown, and every node whose kind has `comment` in its name, with the `comment`
grammar. Their highlights come after the main ones, and so draw over them.

The parts of one grammar are parsed as one text, which is cheap but lets what it finds
run from one part into the next. Each comment is therefore given with the end of its
line, and a highlight is cut off at the end of the part it starts in.

## Faces

A view asks for the highlights of the lines it sends. A capture gets Vyne's face for
the longest start of its name that has one (`FACES` in `languages.rs`), so
`function.method.call` is drawn as `function`, then `syntax.` and each start of the
name that some theme or `set-face!` defines, shortest first. A test checks that every
capture of the built-in queries has a face or is plain on purpose (`variable`,
`embedded`). Rust's grammar reads a macro's arguments only as tokens, so its query
takes a name just before `(` there as a call. They lie under font lock
and selections, and the protocol did not change.

## Comments

`toggle-comment` is in `commands.scm`, and reads the buffer's `comment-string`. It does
not look at the tree.

## Indentation

`indent.rs` says what a line is like: another line, perhaps a step further. It reads the
language's `indents` query (`@indent` for a part, `@start` and `@end` to narrow it,
`@outdent` to step back), merging matches that start at one place, and also how the line
before ends, since code being typed seldom parses. A few rules that other editors keep
in per-language settings are written there: Python's `:`, Shell's `then`, `do` and
`else`, Go's `case`. `newline-and-indent` and `indent-for-tab` are Rust helpers in the
core, as they are key presses ([decision 0009](../decisions/0009-features-in-scheme.md)):
they must not wait for Scheme. Scheme declares them and binds the keys.

`pairs.rs` types brackets and quotes in pairs (the setting `auto-pairs`) and does what
`smart-indent` asks for without a tree: what `self-insert-command`,
`delete-backward-char` and `newline-and-indent` add to what they did. It counts brackets
as text, within 100,000 bytes back, so one in a string or a comment counts too.

## Folding

The parts that may be folded are those the `objects` query names as a whole and those
the `indents` query finds between brackets (`Tree::folds`); `fold_lines` in the core
makes lines of them. `toggle-fold`, `fold-all` and `unfold-all` are Scheme over
`syntax-folds`, `folds` and `set-folds!`. Where `syntax-folds` is false and the buffer
has a language server, the commands ask it `folds` instead, and `expand-selection`
asks `selections`, which is about the primary cursor alone.

What is folded belongs to a window, not to the buffer
(`vyne-core/src/editor/folds.rs`). It is kept as the selection of a view of the
buffer, so it moves with the text like a cursor, and each stretch runs from the end of
the line shown to the end of the last one hidden. So such folds that overlap become one,
and folding around one forgets the inner one, unless either was made by hand. No cursor is left in a fold: whatever
follows the cursor first opens those that hide one.

A window that folds anything counts its rows as one that wraps does, with unbounded
width where it does not wrap (`Rows` and `Hidden` in `wrap.rs`). A view sends the rows
that show, each line's last row saying in `folded` how many lines follow it unseen.
Syntax is asked about each run of shown lines, so that a large fold costs nothing
there.

A fold made by hand (`fold-region`, Evil's `zf`) must outlive being opened and may nest,
which the ranges of one selection may not. So each has a view of its own in
`Window::made_folds`, with whether it is closed. `folds` gives the closed ones with the
rest, the outer of two first, and `put`, which every change of the folds goes through,
closes those made ones that are in the list it is given and opens the others: nothing
that opens a fold has to know of them. The stretch of one runs from the start of its first
line to the start of the line after its last, unlike the others', because it is edited
while open: `RET` at the end of the first line stays in it, and deleting its last line
does not take in the next one. The empty line after a final line break is therefore
never part of one. A stretch that becomes empty is dropped by the next `put`.

Folds that overlap are kept apart, as Vim nests them, and not merged. `make-folds!` and
`forget-folds!` add to what is there, so that several cursors can each make theirs;
`%join-cursors!` keeps those actions of every cursor. `fold_signs` (`view.rs`) marks the
made ones after `foldable`'s. `toggle-fold` and `fold-all` do not wait for a language
server to close made folds (`%asks-for-folds?`): it may not answer about folds at all.

Tests: `syntax::` in `vyne-script`, `evil::folds_are_made_by_motions_and_selections` and
`scaled::indented_lines_fold_and_the_margin_marks_the_folds` in `vyne-server`.

## Questions from commands

A command is given the tree as it was when it started, with the snapshot of the text.
Queries run on the script's thread, outside the context's lock. Offsets from a tree
that is behind are moved to whole characters. Keys can come faster than trees are
settled, so a tree is also moved along when a command starts. Indentation, which depends
on what was just typed, parses a tree that is behind again first, in the core: only
in texts of up to 256 KB, and for at most 20 ms.

## Timing

Typing is not to wait for a parse. On one Mac on 2026-11-29, in a debug build, keys
were handled in the middle of Rust files while no parse was ever returned, the worst
case, 40 of each key. These are the editor's own times, without drawing:

| Key | 250 KB, median | 5.5 MB, median | 5.5 MB, longest |
|---|---|---|---|
| A character | 0.10 ms | 0.63 ms | 0.69 ms |
| `RET` | 4.0 ms | 0.84 ms | 0.93 ms |
| `TAB` | 3.9 ms | 0.27 ms | 0.33 ms |
| `C-n` | 0.05 ms | 0.05 ms | 0.07 ms |

Asking the moved tree for a screenful of colours took 2 to 5 ms. The longest `RET` at
250 KB, 53 ms, was probably the first of the run, which also compiles the grammar's
indentation query; which one it was is not recorded. Before the limit of 256 KB, `RET` and `TAB` took a median of 21 ms at 5.5 MB:
the whole time allowed, for a parse that did not finish. Parsing that file at first
took 4.8 s, on a worker. Release builds were not timed.

## Grammars loaded at run time

The registry in `vyne-syntax` belongs to the process: the latest grammar loaded under a
name counts before the built-in one. Loaded libraries and replaced grammars are never
freed, as trees may still use them.

## Tabs and EditorConfig

`tab-width` is read by the core wherever columns are counted for a buffer: `Rows` in
`wrap.rs` carries it, `TAB` in a buffer without rules uses it to find the next step, and formatting sends it
as `tabSize` for a step of tabs. A window's settings carry it when it is not 8, which is
what a client lays tabs out by. Markdown, inline diagnostics and `columns` count 8.

As a file is read, the server reads the `.editorconfig` files above it
(`project_indentation` in `vyne-server/src/server.rs`), and
`vyne-core/src/editorconfig.rs` makes of them the `indent-unit`, `tab-width`, `insert-final-newline` and
`trim-trailing-whitespace` of
`Loaded::settings`. The buffer keeps them (`OpenBuffer::file_settings`), and
`Locals::of` ranks them above rules for modes and patterns, below those for a directory
or the buffer. A file that is written under another name keeps what it had. The last two
are read on saving by the `save-tidying` hook of `before-save-hook` in `commands.scm`.
