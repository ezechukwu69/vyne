# State, sessions, keys and commands

`crates/vyne-core`, added in M1. Nothing runs it yet: there is no server or client.

## The one rule

`Editor::handle(event) -> effects` is how the state changes. It does no IO, starts no
threads, reads no clock and keeps nothing in statics, so the same events always give the
same state. The server (M1) is to own the `Editor` on its single writer thread, feed it
events and carry out effects on workers.

A new editor has no commands or keys: `Event::Define` and `Event::Bind` give it them.
`registry_mut` and `keymap_mut` also change it, for commands written in Rust and for
tests.

## Modules

| File | Holds |
|---|---|
| `editor.rs` | `Editor`, `Event`, `Effect`, sessions, windows, open buffers, `Context`, file reads and writes, the input state machine |
| `command.rs` | `Command` and `Registry` |
| `script.rs` | What goes to a script command and what comes back |
| `commands.rs` | The Rust helpers that commands can run |
| `key.rs` | `Key` and its Emacs notation |
| `keymap.rs` | Key sequences to command names |

## Sessions and windows

A session is one client's state: the person using it, its window, the keys of an
unfinished sequence, and the current run of typing. It lasts until `SessionEnded`, so a
client that loses its connection can return to it. The server decides when that is.

Each session has one window for now. A window's `ViewId` is attached to every buffer it
has shown, so returning to a buffer restores the selection there.

There is no current buffer. A command receives a `Context` naming the session, window,
buffer and author, and can reach only that buffer. Changes go through `Context::apply`,
which records the author and command for [undo](text-model.md). Everything one run of a
command changes is one undo step; a run of typing is the exception that joins several.

## Commands

A command has a unique name, a description, a category, an example of its use, whether
users are offered it (`interactive`) and what runs it: a Rust function or a script.
Registering without a description, category or example fails. A Rust function runs
inside `handle`, so it must not block. A built-in command's example is a key sequence
that shows it at work, which a test presses; a script's is Scheme.

Which commands Vyne has, their names, documentation and keys are declared in Scheme,
in [`commands.scm`](../../crates/vyne-script/src/commands.scm). Some run a helper from
`commands.rs`; the core finds it by the name in the definition and refuses a definition
naming none (`Effect::NotDefined`). To add a helper, add it to `HELPERS`; to add a
command, declare it in Scheme and add it to [the user page](../site/keys.md). A test
fails if they differ.

The core's tests cannot run Scheme, so `tests/common` declares a command for each helper
under the same keys. `self-insert-command`, `keyboard-quit`'s key and the typing undo
group are the places where the core knows a name or key itself.

## Script commands

The core thread never runs Scheme ([decision 0009](../decisions/0009-features-in-scheme.md)),
and the core has no dependency on it. A definition replaces any command with its name,
so Scheme can swap a helper for its own code and back. A key bound to a Rust command
never waits for a script.

| Step | What happens |
|---|---|
| A script command runs | `Effect::RunScript` carries a `ScriptCall`: a ticket, the command, typed input, a snapshot of the buffer and the window's selection. The session is now waiting |
| More input from that session | Keys, text, invoked commands and file requests queue in the session, in order |
| `Event::ScriptDone` | The outcome is carried out, then the queue is taken up until another script has to be waited for |
| `C-g` while waiting | The session stops waiting at once: `Effect::InterruptScript`, the queue is dropped, and the outcome will be ignored |
| The session ends | `Effect::InterruptScript` |

The core never holds back another session's input, but one thread runs all scripts, so
other sessions' script commands wait their turn behind a slow one. `C-g` does not
need the script to cooperate, so it frees its session even if the script cannot be
interrupted.

A `ScriptOutcome` holds changes and a selection for the snapshot it was given,
messages, and actions (save, undo, redo, disconnect). It names no author, view or
buffer: the core takes those from the call, so a script cannot act as someone else.

- The changes are one transaction, and so one undo step. It is moved past changes made
  since the snapshot. If they touch the same text, or the outcome does not fit the
  text, nothing happens but a message: no messages or actions from it either.
- Actions follow the changes and act on the buffer the command was given, even if the
  window has since turned to another.
- A ticket is never reused, and an outcome nobody waits for is ignored.
- The queue has no size limit. The server should bound what a client can send while
  its session waits.
- A script command does not join or keep a run of vertical movement: the next
  `next-line` starts from the cursor's column.

## Reporting changes

`Opened` gives a new buffer's text, and `Changed` every later change to it with the
resulting version, whether it came from a command, an undo or an `Edit` event. A server
can keep clients up to date from these without resending text. `*scratch*` exists from
the start, so no `Opened` announces it. Change text only through `Context::apply` or
`Context::revert`, which report it.

## Files

| Step | What happens |
|---|---|
| `OpenFile` | Shows the buffer visiting that path, joins a read under way, or asks for `ReadFile` |
| `FileRead` | Creates the buffer and shows it to the sessions still waiting. A missing file gives an empty buffer |
| `save-buffer` | Asks for `WriteFile` with a snapshot |
| `FileWritten` | Marks that snapshot saved; edits made meanwhile leave the buffer modified |

A buffer has at most one write under way, so an older write cannot finish after a newer
one. Saving during a write starts another afterwards if still needed. A session only
takes over its window for the latest file it asked for.

Whoever carries out the effects must canonicalise paths before `OpenFile`, decode with
`decode`, and write with `encode`.

## Known gaps

- `WriteFile` does not check that the file is unchanged on disk since it was read, so
  outside changes would be overwritten. This must be handled before anyone relies on
  saving.
- A write whose outcome never arrives leaves its buffer unable to save again. Every
  `ReadFile` and `WriteFile` must be answered.
- Reads cannot be cancelled, buffers cannot be closed and sessions have no way to
  switch buffers yet.
- `Event::Edit` trusts its sender: any author or view can be named. The server must
  check what a client or agent may claim.
- A script that never answers leaves its session waiting until the user presses
  `C-g`. Nothing times it out.
- No window splits, scrolling, minibuffer, search or message history yet.
- Effects report buffers added and text changed, but not selections that moved or
  whether a buffer is modified. The server will have to read those from the editor.

## Testing

`tests/editor.rs`: named behaviours, plus two seeded random tests.

| Test | Checks |
|---|---|
| `random_keys_in_one_window_match_a_model` | Typing, deleting and moving against a simple model |
| `random_events_keep_the_state_sound` | Four sessions, slow and failing files, outside edits: replay gives the same state, selections fit, copies built from effects match, one write per file, an unmodified buffer matches its file |

`tests/script.rs`: named behaviours of script commands, plus two seeded random tests.

| Test | Checks |
|---|---|
| `slow_scripts_change_nothing_but_the_time_taken` | One session ends with the same text, selection, messages and undo history whether scripts answer at once or after more keys |
| `random_scripts_keep_the_state_sound` | Three sessions, late, wrong and repeated answers, quitting and leaving: replay gives the same state, and every script asked for is awaited by its session until answered or interrupted |

Of 18 bugs planted in the script handling, the tests in `script.rs` caught 17 as first
written, and all 18 after one named test was extended.

CI runs 500 and 300 seeds in each pair. After larger changes, raise the loop bounds and run a release
build locally.
