# Evil

Vim's keys over Vyne's editor. What it does for the user is in
[the user page](../site/evil.md), and why it is built so in
[decision 0025](../decisions/0025-evil.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-script/packages/evil/evil.scm` | The states, motions, operators, text objects, registers, macros and keys |
| `vyne-core/src/vim.rs` | Where words begin and end, which brackets or tags hold a place, and `:s`'s replacing |
| `vyne-core/src/editor.rs` | The keys typed lately, keys fed by a script, one key read, typing turned off, undo held |
| `vyne-server/tests/evil.rs` | A script of keys with the text and cursor they leave |

## States

Each state is a minor mode, so its keymap is looked in before the major mode's and the
global one, and anything it does not bind keeps its usual meaning. `%evil-enter` leaves
the others and turns one on; a command calls it once, since `minor-modes` shows the
buffer as it was when the command began.

Hooks give a buffer its state as it is come to: `session-started-hook`,
`buffer-switched-hook`, `file-opened-hook` and the hooks of the listing modes. Hooks
run before the next key is taken. `evil-mode` also sets every buffer at once with
`set-minor-mode-of!`.

Nothing is typed in a state where keys are commands because its mode sets `self-insert`
to `#f`.

## Motions and operators

A motion is a procedure from the cursor and a count to a place and a kind:
`'exclusive`, `'inclusive` or `'line`. `%evil-go` moves there, extends the selection in
visual state, or gives the stretch to the operator waiting. Operator state is a keymap of
its own: the operators in it take lines, `i` and `a` read a text object, and keys that
mean nothing there give the operator up.

A command reads the text as it was when it began, and its edits are in that text's
positions, so every place is worked out before a `replace!`. `select!` takes positions in
the new text.

`f`, `r`, `q`, `@`, `"` and text objects read one key with `read-key!`, which gives the
key whatever is bound after it, and `evil-take-key` passes it to the procedure waiting.

## Repeating

The core keeps the last 2048 keys typed and counts them. A change notes the count before
its first key; once it is over, `keys-since` gives its keys, and `.` feeds them back with
`feed-keys!`. A macro is the same between two `q`s, kept
with the registers in `registers.scm` (see [killing](killing.md#rectangles-registers-and-macros)). Fed keys are not kept, and at most
10,000 are fed before the user types again.

`join-undo!` holds an undo group open, so a change and what is typed in insert state undo
as one.

## The command line

`evil-ex` asks with a prompt whose candidates a procedure computes: the typed line first
when it can be run, then the commands and arguments it may go on to. So `RET` takes what
is chosen, which is the typed line until the user moves. `accept-any-input!` lets `RET`
run the line where the candidates for it have not come yet. The keys of this prompt are
in the keymap `prompt:evil-ex`, which is looked in before those of every prompt.

`%evil-ex-parts` reads a range, a name, `!` and the rest. `%evil-ex-commands` is the
table of Vim's commands, with what each takes; anything else is looked for among Vyne's
commands. A new command is a row and a clause of `%evil-ex-do`.

`:normal` and `:g` with `normal` feed the keys once for each line, from the last line
up, so that the numbers of the lines above stay true. `:g` finds its lines with
`regexp-lines` and edits them in one command.

## Several cursors

`%evil-command` defines a command that runs at every cursor: `%evil-each` runs its
procedure once for each with the contexts `%split-cursors` gives, the main cursor's last,
and joins them ([how](text-model.md#several-cursors)). Evil keeps state between keys in
globals, so `%evil-held` lists those a command may change and each run starts from them
as they were; a global added later that a command sets belongs in that list. After the
runs the registers hold a list, a piece for each cursor, and `%evil-goals` each one's
column. A block is one selection to Evil and is not run so. What was typed in insert state
is read at the first cursor, whose place the others' typing does not move.

## Blocks

What visual state keeps for a buffer is `(list anchor linewise cursor)`, with `'block`
after for a block, so that the two older kinds read as before. A block is a selection on
each line that reaches it, the cursor's line the main one. Operators ask `%evil-block`
first: those on characters work on each line's stretch, and the others on the lines.
What a block gave last is remembered, and pasting that text puts it back as a block.

## Folds

`zf` is the operator `fold` of `%evil-apply`, which hands whole lines to `%make-fold!` in
`syntax.scm`. Like a copy it is no change: `.`, `g;` and `U` do not see it. It is bound in
normal and visual state only, as `z` gives up an operator that waits. `zd` and `zE` are
`forget-fold` and `forget-all-folds`.

## Programs

`!` and `:read` run a program with `start-process-with-input!` into `*evil-filter*`,
which is first set to a marker line. `evil-filtered` hears the end: it takes what lies
between that line and the one saying how the program ended, and gives up if the marker
is gone (the buffer lost its start for being too long), the status was not 0, or the
buffer the lines came from is not shown or has changed.

## Leader keys

`%evil-leader-defaults` is bound after `SPC` as the package loads, so Space is bound as
a motion in operator state only. The package loads before the init file, so
`evil-leader-bind` and `evil-local-leader-bind` call `%evil-follow-leader`, which moves
the defaults if the setting has since named another key; changing the setting alone
moves nothing. A keymap refuses a key that is both a command and a prefix, so
`evil-leader-bind` first unbinds the defaults its keys overlap (kept in
`%evil-leader-kept`, as it has no context to read keymaps with) and the leader key
itself. A mode's keymap comes after the states', which is why `evil-local-leader-bind`
frees the key in the states too.

## Marks and jumps

A mark is a marker of the buffer (`set-marker!`), which the core moves with edits. A jump
keeps a numbered marker and the buffer's name in a list that `C-o` and `C-i` walk.

## Limits

State between keys is held in the engine, not for each session. Search patterns are
Rust's regular expressions. `%evil-word-char?` counts every character beyond ASCII as a
letter, where the word motions use Unicode's test.

## Location lists and the tag stack

Both are Scheme in `evil.scm`, over what language servers' places already use
(`%go-to-found`, `%place-label`). Location lists are kept by window number, as Vim keeps
one a window; the `*location list*` buffer remembers whose it shows, and its lines are
in the items' order, so the line under the cursor is the item. The tag stack and the
matches of the last name are global. With a language server `C-]` asks for definitions
and keeps all of them for `]t`.

Without one, `%tags` (`crates/vyne-script/src/tags.rs`) reads the nearest `tags` file.
That file comes from the project, so it is untrusted: its search commands are never run
or compiled as expressions, only matched as plain text, and what is read is limited. It
runs on the command's thread. Tests: `tags::` in `vyne-script`, and
`evil::location_lists_and_the_tag_stack_go_to_places` in `vyne-server`.
