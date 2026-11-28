# Writing to another file

`write-file` on `C-x C-w`. For how it looks to a user, see
[writing to another file](../site/write-file.md).

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | Asks for the path, completes a directory with a file name, asks before replacing, acts on the answer |
| Core (`editor/visit.rs`) | Looks before writing, refuses what cannot be done, and moves the buffer once written |
| Server | Says what is at a path (`find`) and writes as for [saving](server.md#files) |

Moving a buffer is in Rust because it changes the editor's state: which file a buffer
visits, its name, its recovery copy and the writes under way.

## Steps

| Step | What happens |
|---|---|
| `(write-file! cx path command)` | `Action::WriteTo`. A prompt's input, a read-only buffer, a relative path or a buffer being written is refused at once. Otherwise `Effect::FindFile` |
| Waiting | The session's input queues, `running_command` names the command and `C-g` gives up (`CancelRead`) |
| `Event::FileFound` | The file's true path and whether it exists. Refused if another buffer visits it, another write is going there, or the buffer is being written |
| A file exists | The window shows the buffer and the command is run, with the path as its `command-data`. Nothing is written |
| `(write-file-anyway! cx path)` | The same, writing whatever is there (`Expect::Anything`) |
| Otherwise | `WriteFile` expecting no file (`Expect::Absent`), so one created meanwhile is not replaced |
| `FileWritten`, failed | A message. The buffer is unchanged |
| `FileWritten`, written | The buffer visits the path, takes its name (numbered if taken) and is saved as of the text written |

The question is an ordinary [prompt](prompts.md), listing `no` then `yes`. Its data
carries the path and the buffer's name to the answer, which writes only if the window still
shows a buffer of that name. A read that ends meanwhile, or a request to open a file, can
change what the window shows.

The path is looked at first because only the server knows a file's true path, by which
buffers are told apart: links and `..` must not give one file two buffers.

Writing to the buffer's own file is a save that happens even if nothing changed.

## One buffer for a file

- A path another buffer visits is refused, as is one another write is going to.
- A read that finds the file a write is going to is held back until the write ends. Then it
  shows the moved buffer, or what it read if the write failed.
- A save asked for during the write is carried out after it, to whichever file the buffer
  then visits.
- When the `*scratch*` buffer is given a file, a new one is made, announced with `Opened`.
  New sessions start in it; sessions that showed the old one keep showing it.

## Recovery copies

| Copy | What happens |
|---|---|
| This run's, of the old file | Removed once the new file is written, after any request under way for it. A failed write leaves it |
| This run's, of the new file | Replaced if the buffer has changes since the write, otherwise removed |
| An earlier run's, of the old file | Kept, even if it had been recovered, and offered again by a later run |
| An earlier run's, of the new file | Kept. It is not offered in this run, since the file is not read |

The core asks about one file's copy once at a time, whichever buffer it is for. Until the
old copy is gone, none is made for the new file, so a copy that cannot be removed also
delays that one.

A buffer that comes to a file whose copy another buffer is still to remove takes that
copy over, unless it has an old copy of a different file to remove first: it could move
again without having seen to this one.

## Differences from Emacs

Compared with the source of Emacs 32.0.50.

- A file another buffer visits is refused; Emacs asks whether to proceed.
- The buffer is moved after a successful write. Emacs moves it first, and so leaves it
  visiting the new name if saving fails.
- The question takes `y RET` (or `n`, or `RET` for no), not a single key.
- Read-only buffers are refused; Emacs writes them.
- Execute permission is not carried to the new file.
- Emacs renames the auto-save file to the new name; Vyne removes the old copy and makes a
  new one.
- Missing directories are not offered to be created.
- With no file, Emacs offers the buffer's name as the default; Vyne's prompt starts in `/`.

## Limits

- Looking reads the whole file at the new path.
- A file changed between the question and the yes is overwritten.
- A file that appears between looking and writing is refused, but the check and the write
  are not one step ([server](server.md#limits)).
- Two paths are one file only if their true paths are equal: hard links and a file system
  that ignores case can give one file two buffers, as when opening.

## Testing

| Where | Checks |
|---|---|
| `vyne-core/tests/write_file.rs` | Each step and refusal, failures, saves and reads during the write, quitting, a second session, recovery copies, `*scratch*` |
| `vyne-core/tests/editor.rs`, `random_events_keep_the_state_sound` | Mixed with everything else: one buffer and one write for a file, unique names, copies matching the unsaved files |
| `vyne-core/tests/buffers.rs`, `random_kills_keep_the_state_sound` | Mixed with kills and saves, answered in any order: nothing left waiting, and no copy left of a file killed or left |
| `vyne-script/tests/goto_write.rs` | The command and its keys |
| `vyne-server/tests/write_file.rs` | Real files and links, a second client, real recovery copies |
| `vyne-cli/tests/cli.rs` | Through the command-line client |

A server stopping or killed in the middle of such a write has not been tested.
