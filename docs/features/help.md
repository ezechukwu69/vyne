# Help

Part of the plan's [M2](../../PLAN.md#m2--scheme-modes-and-keymaps). For users, see
[help](../site/help.md).

| Part | Where |
|---|---|
| The commands, pages and history | `vyne-script/src/help.scm` |
| `command-documentation`, `command-names`, `key-bindings`, `keymap-bindings` | `vyne-script/src/context.rs` |
| `function-documentation`, `function-names`, `setting-names` | `vyne-script/src/runtime.rs` |
| Writing a buffer: `Action::SetText` | `vyne-core/src/editor.rs` |
| Reading the next keys: `Action::ReadKey` | `vyne-core/src/editor.rs` |

Help is Scheme (decision [0009](../decisions/0009-features-in-scheme.md)). The core adds
three general things:

- **A buffer only the editor writes.** `set-buffer-text!` makes or replaces one, marked
  saved, with the cursors of the windows looking at it at the start. It refuses a buffer
  of the user's and `*messages*`. `*help*` gets `help-mode` by its name.
- **Reading a key sequence.** The next sequence is looked up as always, then given to the
  command named, with the command it would have run, instead of running it. `C-g`, typed
  text or a command run by a client ends the wait.
- **Going back.** `show-previous-buffer!` shows what the window showed before.

A script is told of every command: those offered to users in `ScriptCall::commands`, the
rest in `others`, each with the keys that run it in the buffer's keymaps. It is also
given every keymap but the global one (`ScriptCall::keymaps`), shared with the core and
copied only when a key is bound, from which `describe-mode` lists a mode's keys. The
modes it offers by name are those `prelude.scm` records as they are defined.

Vyne's lists show a name and a line about it, and no more until an entry is chosen: the
owner asked for this on 2026-11-29, in place of the help shown beside the list before.
Scheme can still give a candidate of `prompt!` a preview. The server sends only the
selected one's (`Prompt::preview`), and the window draws it beside the list
(`vyne-gui/src/app/panels.rs`), at 90 columns or more.

`define-documented` is not a macro: `redefine.rs` spells it out as a `define` followed by
`%document!` before the code is evaluated, so that defining the function again reaches its
callers like any other definition.

Pages are text. `help-follow` and `help-source` take the name around the cursor, marked or
not. A page marks a link by putting a name between two private-use characters (`%link`),
which `%help-show` takes out, giving the core the places (`Action::SetText::links`); the
view sends those in sight as highlights with the face `link`.

Sources (`sources.rs`): the top-level forms of Vyne's Scheme and of the user's code that
define something, kept by name; failing that, the method of a Rust helper, cut out of
`context.rs`, which is built into the program. A command that Vyne's Scheme only declares
has its function in `vyne-core`'s `commands.rs` shown with the declaration. A user's
definition has a file when the code was the init file (`Runtime::evaluate_file`) or the
whole of a file's buffer. `definition-place` gives the file and line, and
`help-open-source` opens it with `open-file!`, or for Vyne's own puts `vyne-source` in a
read-only buffer, then `show-at-line!` (`Action::ShowAtLine`, which waits with the
session for a file still being read). `show-documentation!` keeps up to 50 pages for
`help-back` and `help-forward`. Prose is broken at 78 characters.

## At the cursor

It must not wait for Scheme (see [modes](modes.md#limits)), so Scheme gives the core the
lines beforehand (`Event::DeclareHints`): one for each documented function in
`scheme-mode` (`hint_of` in `runtime.rs`), and what `documentation-source!` adds. For each
view the core reads at most 4 KiB before the cursor, from the last line there that starts
a list at the margin, and looks up the innermost list's first word that has a line
(`vyne-core/src/hints.rs`). The view carries it (`View::documentation`), and a client
shows it when it has nothing else to say. A running command is told the name
(`called-name`), which `describe-call` uses.

## Limits

See the [user page](../site/help.md#limits). Also: user code's source is kept when
evaluation succeeds as a whole. A Rust source is found by its text, in the three files
built into the program (`helpers.rs`, `context.rs`, `vyne-core`'s `commands.rs`).

## Testing

| Test | Checks |
|---|---|
| `vyne-script/tests/help.rs` | Describing commands, functions and keys, following, going back, quitting |
| `vyne-script/tests/built_ins.rs` | Each help command's example runs |
| `vyne-script/tests/commands.rs` | Every function is documented and every example runs |
