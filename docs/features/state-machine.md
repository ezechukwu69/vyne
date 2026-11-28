# State, sessions, keys and commands

`crates/vyne-core`, added in M1. Nothing runs it yet: there is no server or client.

## The one rule

`Editor::handle(event) -> effects` is how the state changes. It does no IO, starts no
threads, reads no clock and keeps nothing in statics, so the same events always give the
same state. The server (M1) is to own the `Editor` on its single writer thread, feed it
events and carry out effects on workers.

`registry_mut` and `keymap_mut` also change it, for setting up commands and keys.

## Modules

| File | Holds |
|---|---|
| `editor.rs` | `Editor`, `Event`, `Effect`, sessions, windows, open buffers, `Context`, file reads and writes, the input state machine |
| `command.rs` | `Command` and `Registry` |
| `commands.rs` | The built-in commands and Emacs keys, in one table |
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

A command has a unique name, a description, a category, whether users are offered it
(`interactive`) and a Rust function. Registering without a description or category
fails. The function runs inside `handle`, so it must not block.

Scheme commands (M2) cannot run this way, because the core thread never runs Scheme.
They will need a second kind of command that returns an effect for a script thread,
and a way to send their changes back ([decision 0008](../decisions/0008-command-registry.md)).

To add a built-in command, add a row to `BUILT_IN` in `commands.rs` and to
[the user page](../site/keys.md). A test fails if they differ.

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
- No window splits, scrolling, minibuffer, search or message history yet.
- Effects do not say which buffers or selections changed. The server will have to
  compare versions, or the core will have to report changes.

## Testing

`tests/editor.rs`: named behaviours, plus two seeded random tests.

| Test | Checks |
|---|---|
| `random_keys_in_one_window_match_a_model` | Typing, deleting and moving against a simple model |
| `random_events_keep_the_state_sound` | Four sessions, slow and failing files, outside edits: replay gives the same state, selections fit, one write per file, an unmodified buffer matches its file |
