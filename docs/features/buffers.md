# Killing and saving buffers

`kill-buffer` (`C-x k`) and `save-some-buffers` (`C-x s`). For how they look to a user,
and the differences from Emacs, see [buffers](../site/buffers.md).

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | Both commands: what is asked, in which order, what each answer means, and the keys |
| Core (`editor/buffers.rs`) | Saves or closes a buffer named by number, refuses what would lose changes, and clears away what was kept about a closed one |
| Server | Nothing new: it ignores `Effect::Closed`, since views are made from the editor's state |

## What Scheme is told and asks

A script command is given, for each open buffer, its number, name, file, whether it is
modified, its version and its text (`ScriptCall::states`, read with `buffer-id`,
`buffer-name-of`, `buffer-file`, `buffer-modified?`, `buffer-version`,
`buffer-size-of`, `buffer-substring-of`, `search-text` and `search-regexp`). All are as
they were when the command began. A text is a rope, whose copy shares its pieces. The two
searches run on the script's thread with the core's scanner, forward and with capitals
counting, and `C-g` does not stop one under way.

| Helper | Action |
|---|---|
| `save-buffer-by-id!` | `SaveBuffer` |
| `kill-buffer!` | `KillBuffer` with no `discard` |
| `discard-buffer!` | `KillBuffer` whose `discard` is the version agreed to be lost |

These are carried out after the command's edits and its actions on its own buffer, in
the order asked, so saving and then killing is two requests. Showing a buffer comes
after them.

A buffer is named by number because names are used again: between a question and its
answer, another session may kill a buffer and open one of the same name. Numbers are
never reused. For the same reason a question carries the buffers it is about with it:
`prompt-with-data!` keeps strings in the prompt (`PromptData`), and `command-data` gives
them to the command run with the answer. Each session's prompt holds its own.

## What the core refuses

Whatever a script asks, so that a replaced command cannot break the editor or lose
work by accident:

| Case | Result |
|---|---|
| `*messages*` | Kept: the core writes to it |
| A number that is no longer open | A message |
| A buffer being written | The kill waits, as below |
| A file with unsaved changes, and `discard` is not its present version | Kept, with a message |

A kill that waits is held with the buffer (`Doomed`); the latest one asked replaces any
before. When the last write under way is answered, the kill is tried again by the same
rules, so changes made during the write keep the buffer. If the write failed, the buffer
is kept, and the message saying why stays the one shown. Waiting means no write ever
outlives its buffer, which could otherwise finish after a write by a later buffer of
the same file.

## Closing a buffer

| Kept | What happens |
|---|---|
| Searches on it | Ended first, since they read the buffer. Input waiting for a find is then taken up |
| Windows showing it | Moved to the buffer each showed most recently (`Window::previous`), else the newest other than `*scratch*` and `*messages*`, else `*scratch*`. Sessions other than the one asking are told. What their last command did is forgotten |
| Selections, marks, scroll offsets | Go with the buffer, or are removed from each window |
| Typing group | Ended |
| Scripts given it | Left to finish; their outcome does nothing but say `its buffer was killed`. Input waiting for them then goes to the buffer shown |
| Open prompts | Stay. The answer's command runs on the buffer the window shows by then |
| Reads under way | One that finds the closed file, under another name, is asked again: it may be from before the last save |
| This run's recovery copy | Removed (`Effect::AutoSave` without contents), if there is one or one is being made. One of a file it had [left](write-file.md#recovery-copies) is not, if another buffer visiting that file has taken it over or is making one |
| Text an earlier run kept | Left on disk, and offered when the file is next opened |
| `*scratch*` | A new, empty one is made at once, announced with `Effect::Opened` |

`Effect::Closed` follows the `Opened` and `Changed` effects of a buffer, so that copies
built from them can be dropped.

Showing the replacement is done by the core, not through `display-buffer`: it happens
to sessions other than the one running a command, and may happen long after the command,
when a write ends. Of these commands only `v` shows a buffer by name, and it uses
`display-buffer`.

## Reverting

`revert!` has the core ask for the file with the same effect that opens one, and keeps
the buffer and its version until the answer (`editor/revert.rs`). A text changed since
is left alone. Otherwise the difference between the two texts goes in as one change, so
that undo works and cursors outside it stay, and the buffer takes the file's stamp and
line endings and counts as saved.

### Reading every view again

`define-reload!` (prelude.scm) records a major mode's reload command in `%reloads`; a
package's record is taken back with its commands (`%package-note!`), restoring what
the mode had. `reload-view` runs the current mode's command, or else reverts an
unmodified file, and refuses a modified one. `reload-all-views` reverts the unmodified
file buffers by id and skips the modified ones. A command runs only in the buffer the
window shows, so the views are reloaded by a chain: each queued
buffer is shown with `%show-buffer!` and given `run-command!` of `%reload-step`, which calls the
mode's command procedure from `%commands` and shows the next, at last the buffer it began
in, and says the counts. Limits: the core has no test of whether a file changed on
disk, so every unmodified file is read again (an unchanged one makes no edit); the
`Reverted` message of a read arrives after the counts and replaces them in the message
area; a reload command that fails leaves the window on that view.

## Limits

- The replacement cannot be chosen or changed from Scheme, and there are no hooks or
  questions run before a buffer is killed.
- If removing the recovery copy fails, it is not tried again, and a later run offers it.
- A write never answered leaves its buffer unable to be killed, as it cannot be saved
  again.
- A command whose buffer is killed does nothing at all, even what did not concern that
  buffer, such as opening a prompt.
- Anyone connected can kill any buffer, including `*scratch*` with others' text in it.
- Questions are not repeated by themselves when a buffer changes meanwhile.

## Testing

| Where | Checks |
|---|---|
| `vyne-core/tests/buffers.rs` | Each row above with scripts answered by hand; a seeded random test mixing kills with sessions, searches, prompts, slow scripts, reads, saves, writes to other files and copies, answered in any order |
| `vyne-script/tests/buffers.rs` | Both commands as written in Scheme, with a second session editing, killing and asking at the same time |
| `vyne-server/tests/buffers.rs` | Both through a running server with two clients: real files written, windows moved and recovery copies removed |
| `vyne-script/tests/built_ins.rs` | The examples of both commands |

Neither command has a test through the command-line client.
