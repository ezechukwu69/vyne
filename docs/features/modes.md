# Modes, layered keymaps and hooks

Part of the plan's [M2](../../PLAN.md#m2--scheme-modes-and-keymaps). For users, see
[modes and hooks](../site/modes.md).

| Part | Where |
|---|---|
| Modes, file patterns, modes on in a buffer | `vyne-core/src/modes.rs` |
| Choosing a mode, key precedence, running due hooks | `vyne-core/src/editor.rs` |
| `define-major-mode`, `define-minor-mode`, hooks | `vyne-script/src/prelude.scm` |
| What Scheme declares: `Event::DeclareModes` | `vyne-script/src/runtime.rs` |
| The built-in modes | `vyne-script/src/commands.scm` |
| Names in the status line: `TextWindow::modes` | `vyne-server/src/view.rs` |

## What is where

Scheme declares modes; the **core keeps which are on in each buffer**, so that looking a
key up never waits for a script. This follows
[decision 0009](../decisions/0009-features-in-scheme.md): Rust holds state and does the
one general job, Scheme says what there is.

A mode's keys are the named keymap of the mode's name. `keymaps_for` looks in: the
argument keys, then a prompt's keys, or without a prompt the minor modes (latest first)
and the major mode of the window's buffer, then the global keys. A prefix in one layer and
a command further down merge as one map would. `which-key` and the keys shown in `M-x` use
the same order.

A buffer's major mode follows its file's name (its own name without a file) until one is
asked for. It is chosen when the buffer is made, when its file's name changes and when a
mode or pattern is declared.

## Input modes

`INPUT_MODES` are the four keymaps the core applies by itself, declared as modes of kind
`ModeKind::Input` by `commands.scm` (`%define-input-mode`; no other name is taken). Their
behaviour stays in Rust ([decision 0009](../decisions/0009-features-in-scheme.md)).

Many paths open and end prompts, searches, arguments and completions, so none reports it:
`Editor::note_inputs` compares what a session is in with what it was in each time hooks are
settled. A mode come into owes `<mode>-hook` in `Session::entered`, which runs while the
session is in it; a mode left owes `<mode>-exit-hook` in `Session::left`, which waits until
no prompt or search is open and runs with the buffer's due hooks. Leaving drops an entry
hook that has not run. A state that begins and ends within one event is not seen.

## Hooks

The core fires them ([decision 0013](../decisions/0013-hooks.md)); `HOOKS` in `modes.rs`
lists those that are not of a mode. A hook due is either a name left on a buffer
(`OpenBuffer::due`: modes, files) or a `DueHook` on a session (`Session::later`: what the
user did), with the strings `hook-data` returns. `Editor::note_changes` finds the changes
no single path reports: input modes, and the buffer the window with the keyboard shows.
`Session::hook_runs` counts runs with no input between them and stops at `HOOK_CHAIN`.

`before-save-hook` is not left due: it must run before the write. `save!` in a script, for
the buffer it was run in, becomes `Then::Save`, and `Editor::save_after_hooks` runs the
hook at once and marks the run (`Running::save`). When that reports, failed or not, the
buffer is saved; if `C-g` gave the run up, there is no report and no save. Whatever hooks
have the editor run is marked too (`Running::from_hooks`), and saves at once, so the hook
cannot loop. A session that has meanwhile turned elsewhere also saves at once.
`write-file`, and saving while killing or quitting, run no hook.

The hooks that follow typing are apart from these: `editor/beside.rs` owes them, asks for
them with `Effect::RunBeside` and applies what they come to, so no key waits for them
([decision 0013](../decisions/0013-hooks.md#hooks-that-follow-typing)). None runs after
each command.

Turning a mode on, opening a file and writing one leave a hook **due** on the buffer.
A write that a call of hooks asked for with `save!` is marked (`Write::quiet`) and leaves
none, so a saving hook cannot loop. When a session
that is free shows such a buffer, the core asks for the due hooks as a script call with
`ScriptCall::hooks` set, naming only hooks that Scheme said it has something for (a
session between the keys of a sequence, or with a menu, prompt or search open, is not
free)
(`ModeChange::Hooked`), so that nothing waits on Scheme when there are none. It is a call
like a command's: the session's input waits, `C-g` stops it and its edits are one undo
step. It keeps the argument, the last command and the goal column for the next command.

What is added to a hook is held in Scheme, by hook and name. Redefining a function that a
`lambda` calls takes effect ([redefinition](scheme-runtime.md#defining-again)).

## Limits

- A save by `write-file!` from `file-saved-hook` is not marked, and would run it again.
- A due hook makes the session's input wait. That suits turning a mode on, or opening or
  saving a file, and must not be used for anything that runs after commands or as the cursor moves:
  that is what the hooks beside typing are for.
- Hooks run for one session, the first that shows the buffer.
- A hook name once declared stays declared after its last procedure is removed.
- The Scheme engine rebuilt after a fault loses users' modes and hooks with the rest.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/src/modes.rs` | Which pattern wins |
| `vyne-script/tests/typing_hooks.rs` | The hooks that follow typing: never holding a key, stale edits, switching off |
| `vyne-script/tests/modes.rs` | Choice by name, precedence of keys, hooks before typing, replacing, failing; input modes' hooks and help |
| `vyne-script/tests/built_ins.rs` | Each mode's command runs from `M-x` |
