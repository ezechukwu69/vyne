# Autosave and crash recovery

Unsaved changes to files are copied aside while the server runs, so that they outlive a
server that ends badly. For how it looks to a user, see
[editing](../site/editing.md#recovery).

## Who does what

| Part | Does |
|---|---|
| Server (`recovery.rs`) | Owns the directory; sends `Event::AutoSave` on a timer and as it stops; writes, finds and removes copies on one thread of their own |
| Core | Decides which buffers need their copy changed, offers what an earlier run left, and applies it when asked |
| Scheme | The commands and keys: `recover-this-file`, `discard-recovery-data` |

The core reads no clock and no files. It is in Rust rather than Scheme because copying
must go on when Scheme is stuck or has failed
([decision 0009](../decisions/0009-features-in-scheme.md)).

## Keeping copies

On `Event::AutoSave` the core asks, with `Effect::AutoSave`, for each buffer that has a
file: its text if it has unsaved changes and the copy is not already of that version,
or removal if it has none and there is a copy. Each is answered with `Event::AutoSaved`.

- One request at a time for a buffer, so that a removal and a write cannot pass each other.
- A save that leaves the buffer unmodified asks for removal at once, or when the copy
  under way is done. Undoing back to the saved text is noticed at the next round.
- A failure is told to every session once, then silently retried each round until it works.
- A stopping server waits for saves, then makes a last round, for up to 10 s.
- [Killing a buffer](buffers.md) removes this run's copy of its file, since the user has
  agreed to lose the changes. Text an earlier run kept stays.

The server runs a round every `Recovery::every` (5 s from `vyne server`). A server given no
`Recovery` keeps nothing, which is the default for the library.

## The files

```
<state>/recovery/<file name>~<hash of the whole path>~<run>
```

`<state>` is `VYNE_STATE_DIR`, else `$XDG_STATE_HOME/vyne`, else `~/.local/state/vyne`. A copy
holds the bytes a save would write. The directory is the user's alone (0700) and the
copies 0600; a directory others could enter is neither written nor read. A copy is
written beside itself, synced and renamed, so it is whole or as it was.

`<run>` differs for every run of a server, so **a run never overwrites what an earlier one
left**. Only `Effect::DiscardRecovery` removes another run's copies. The hash (FNV-1a) must
not change, or copies kept by an earlier version would not be found.

## Recovering

When a file is first opened, the read also returns the newest copy another run left, as
`Loaded::recovery`. If it equals the file, it is discarded unasked. Otherwise the core
keeps it with the buffer and says so to whoever opened the file. A file nobody asked for,
such as one a restored workspace opens, is told of once a client is attached (it has sent
`Event::Drawing`, which a session made for one outside call never does) and every restored
file has been read, so that one message counts them all. Nothing changes until asked:

| Action | Effect |
|---|---|
| `Action::Recover` | Replaces the buffer's text with the copy, as one undoable change by the user. The file is untouched |
| The next successful save after it | `DiscardRecovery` of the copy that was offered |
| `Action::DiscardRecovery` | `DiscardRecovery` of every earlier run's copy, now |
| Saving without recovering | The copy stays, the save says so, and the next run offers it |

## Limits

- Only buffers with a file. `*scratch*` is lost with the server.
- A crash loses what was typed since the last round.
- A copy is offered only when its file is opened. Nothing lists what is waiting, and
  copies of files never opened again stay.
- The offer does not say how old the copy is, or whether the file has changed since.
- Only the newest of several runs' copies is offered. Saving what was recovered removes
  that one alone, so an older one is offered next, even if it holds nothing new.
  `discard-recovery-data` removes them all.
- Two servers running at once, on different sockets, share the directory. Each takes the
  other's copy of a file for an earlier run's, and discarding removes it until the other
  file changes again.
- A copy that cannot be read is only noted in the server's log.
- A renamed or moved file is not matched to its copy. What happens to copies when a buffer
  is [written to another file](write-file.md#recovery-copies) is described there.

## Testing

| Where | Checks |
|---|---|
| `vyne-core/tests/editor.rs` | Which buffers are copied and when copies go, one request at a time, failures, recovering and discarding; `random_events_keep_the_state_sound` ends each run by checking that the copies are exactly the unsaved files |
| `vyne-server/tests/server.rs` | Real files: permissions, saving, stopping, two runs, a directory that cannot be used |
| `vyne-cli/tests/cli.rs` | A server killed with `SIGKILL`, and the text recovered by the next |

Power loss has not been tested.
