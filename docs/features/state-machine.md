# State, sessions, keys and commands

`crates/vyne-core`, added in M1. The [server](server.md) runs it.

## The one rule

`Editor::handle(event) -> effects` is how the state changes. It does no IO, starts no
threads, reads no clock and keeps nothing in statics, so the same events always give the
same state. The [server](server.md) owns the `Editor` on its single writer thread, feeds it
events and carries out effects on workers.

A new editor has no commands or keys: `Event::Define` and `Event::Bind` give it them.
`registry_mut` and `keymap_mut` also change it, for commands written in Rust and for
tests.

## Modules

| File | Holds |
|---|---|
| `editor.rs` | `Editor`, `Event`, `Effect`, sessions, windows, open buffers, `Context`, file reads and writes, scrolling, the input state machine |
| `file.rs` | What a read found, what a write may replace, and file stamps |
| `editor/visit.rs` | [Writing a buffer to another file](write-file.md), which it then visits |
| `command.rs` | `Command` and `Registry` |
| `script.rs` | What goes to a script command and what comes back |
| `commands.rs` | The Rust helpers that commands can run |
| `editor/buffers.rs` | [Closing buffers](buffers.md), and saving one a command was not run in |
| `editor/windows.rs` | [Windows](windows.md): the layout, splitting and the focus |
| `search.rs`, `isearch.rs`, `scan.rs` | [Incremental search](search.md): its state and jobs, what the editor does for it, and the scanner |
| `argument.rs` | [The universal argument](arguments.md) |
| `key.rs` | `Key` and its Emacs notation |
| `keymap.rs` | Key sequences to command names |

## Sessions and windows

A session is one client's state: the person using it, its window, the keys of an
unfinished sequence, the [argument](arguments.md) typed for the next command, and the
current run of typing. It lasts until `SessionEnded`, so a
client that loses its connection can return to it. The server decides when that is.

A session has one or more [windows](windows.md), one with the focus. A window's `ViewId` is attached to every buffer it
has shown, so returning to a buffer restores the selection there. Another of its views
holds the [marks](killing.md), and the session holds its kill ring.

A client says how many lines its window shows (`Event::Viewport`) and asks to
`Scroll`; `Editor::first_line` and `Editor::scroll_offset` answer where the window is. The
place is a line and a part of it, never a number of pixels. The line is held as the cursor
of a second view of the buffer, so it stays on the same text when lines above it change;
the part is held beside it. Both are kept for each buffer. When a command runs, a script's
outcome arrives, the window changes size or it shows another buffer, the window moves as
little as brings the cursor wholly into view, which on the first line means dropping the
part. Scrolling moves only the window. This runs after every key, so it is in Rust.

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
| A script command runs | `Effect::RunScript` carries a `ScriptCall`: a ticket, the command, typed input, a snapshot of the buffer, the window's selection and marks, the session's kills, whether the command before killed or yanked, and, if the buffer is a prompt's input, the [prompt's candidates](prompts.md#from-scheme). The session is now waiting |
| More input from that session | Keys, text, invoked commands and file requests queue in the session, in order |
| `Event::ScriptDone` | The outcome is carried out, then the queue is taken up until another script has to be waited for |
| `C-g` while waiting | The session stops waiting at once: `Effect::InterruptScript`, the queue is dropped, and the outcome will be ignored |
| The session ends | `Effect::InterruptScript` |

The core never holds back another session's input, but one thread runs all scripts, so
other sessions' script commands wait their turn behind a slow one. `C-g` does not
need the script to cooperate, so it frees its session even if the script cannot be
interrupted.

A `ScriptOutcome` holds changes, a selection and marks for the snapshot it was given,
messages, and actions (save, overwrite, undo, redo, disconnect, show a buffer, recover and
discard recovered text, keep killed or copied text and note a yank,
[select a candidate or answer](prompts.md#from-scheme) the prompt it ran in, and
[save or close a buffer](buffers.md) by its number). It names no author or view, and no
buffer but for those two: the core takes them from the call, so a script cannot act as
someone else.

- The changes are one transaction, and so one undo step. It is moved past changes made
  since the snapshot. If they touch the same text, or the outcome does not fit the
  text, nothing happens but a message: no messages or actions from it either.
- Actions follow the changes and act on the buffer the command was given, even if the
  window has since turned to another. Saving or closing buffers by number comes after
  those, and showing a buffer after that; only the last request to show counts.
- If the buffer the command was given has been closed, nothing happens but a message.
- A script is given the names of the open buffers, so that Scheme decides which to show.
  Vyne's commands ask for it with `display-buffer` (`prelude.scm`), which calls a
  procedure a user can replace; only that file calls the helper under it. Files are still
  shown by the core, both one already open and one that has just been read: running Scheme
  when a read ends would queue that session's input behind whatever command the one script
  thread is running, so another session's runaway command would stall it.
- A ticket is never reused, and an outcome nobody waits for is ignored.
- The queue has no size limit here. The server bounds what a client can send while its
  session waits.
- A script command does not join or keep a run of vertical movement: the next
  `next-line` starts from the cursor's column.

### A task's result

`Event::TaskFinished` brings what a [task](tasks.md) came to. A failure is said at once. A
result joins the session's queue, and `settle_tasks` runs its command once the session
runs no command, has no keys waiting or half typed, and has no menu, question, prompt,
search or numeric argument open. The command must be a script's. It gets the strings as
its data, and leaves the session's last command and column goal as they were.

Of that command's outcome, the first action that would ask, open something, move between
windows or run another command is refused with a message. What it shows goes to another
window without the focus, or stays unshown with a message. Several results waiting are
run one at a time.

## Prompts

A session may hold one [prompt](prompts.md). While it does, `run` works on the prompt's
input instead of the window's buffer, and `finish_script` applies an outcome to whichever
the command was given.

## Searching

A session may be in an [incremental search](search.md), which takes its typed text and its
`isearch` keys. Finding is done outside `handle`, as `Effect::Search` answered by
`Event::Searched`; until a find is answered, the session's input waits as it does for a
script.

## Messages

Every `Effect::Message` is also kept in two places, both plain state in the core:

| Place | Holds | Ends |
|---|---|---|
| `Session::echo`, the message area | The latest message to that session | With the session's next input |
| The `*messages*` buffer | The last `MESSAGE_LINES` lines said to anyone, and refused definitions and bindings | Never |

`record_messages` reads the effects gathered so far. It runs at the end of every event and
before each input is taken, so that a message from a finished script cannot outlast the
input that had waited for that script. A message is cut to `MESSAGE_BYTES`. Scroll and
size changes are not input.

`*messages*` is an ordinary buffer marked read-only: commands, undo, scripts and
`Event::Edit` are refused, and selections still move. Only `log_messages` changes its
text, reporting it with `Changed` like any change. It is never modified, keeps one step of
undo history, and moves a window along only if its cursor was at the end. Since one buffer
serves every session, each user can read what the others were told.

## Reporting changes

`Opened` gives a new buffer's text, and `Changed` every later change to it with the
resulting version, whether it came from a command, an undo or an `Edit` event. A server
can keep clients up to date from these without resending text, and drop its copy on
`Closed`. The first `*scratch*` and `*messages*` exist from the start, so no `Opened`
announces them. Commands change text only through `Context::apply` or `Context::revert`,
which refuse a read-only buffer and report the change.

## A prompt's source

| Step | What happens |
|---|---|
| The input of a [sourced prompt](prompts.md#sources) changes, with no question under way | Asks with `Complete` |
| `Completed` | The candidates, or an error, of the prompt still waiting for that request; any other is ignored |
| The prompt closes | `EndSource`, naming the question under way if there is one |

## Files

| Step | What happens |
|---|---|
| `OpenFile` | Shows the buffer visiting that path, joins a read under way, or asks for `ReadFile` |
| `FileRead` | Carries the file's one true path and what is there. Shows the buffer already visiting that path, or creates one. A missing file gives an empty buffer |
| `save-buffer` | Asks for `WriteFile` with a snapshot and what it expects to replace |
| `write-file` | Asks what is at the path with `FindFile`, then writes there and [moves the buffer](write-file.md) once written |
| `FileWritten` | Marks that snapshot saved; edits made meanwhile leave the buffer modified |
| `C-g`, or the session ends | `CancelRead` for each read that nobody else waits for |

A buffer has at most one write under way, so an older write cannot finish after a newer
one. Saving during a write starts another afterwards if still needed. A session only
takes over its window for the latest file it asked for.

A read gives the file's `FileStamp`, and so does a write. The next write expects that
stamp, or no file if there was none; if it finds otherwise it reports
`WriteError::Changed` and the user is told. `save-buffer-anyway` writes whatever is
there.

Whoever carries out the effects must give each read the file's canonical path, decode
with `decode`, write with `encode` and check the expectation; the server does
([files](server.md#files)). `Editor::opening` names the file a session is waiting to see.

[Recovery copies](recovery.md) of unsaved text are asked for and answered the same way,
with `AutoSave` and `AutoSaved`.

## Known gaps

- A change on disk is noticed only on saving. Nothing watches files, and there is no
  way yet to read a file again.
- A write whose outcome never arrives leaves its buffer unable to save again. Every
  `ReadFile` and `WriteFile` must be answered.
- `Event::Edit` trusts its sender: any author or view can be named. Clients of the
  server cannot send it; whatever lets agents send it must check what they claim.
- A script that never answers leaves its session waiting until the user presses
  `C-g`. Nothing times it out.
- No window splits yet. Long lines are not scrolled sideways: the server sends
  the part around the cursor.
- Effects report buffers added and text changed, but not selections that moved or
  whether a buffer is modified. The server builds views from the editor's state instead.

## Testing

`tests/editor.rs`: named behaviours, plus two seeded random tests.

| Test | Checks |
|---|---|
| `random_keys_in_one_window_match_a_model` | Typing, deleting and moving against a simple model |
| `random_events_keep_the_state_sound` | Four sessions, slow, failing and cancelled files, scrolling, outside edits: replay gives the same state, selections and windows fit, copies built from effects match, one write per file, an unmodified buffer matches its file |

`tests/script.rs`: named behaviours of script commands, plus two seeded random tests.

| Test | Checks |
|---|---|
| `slow_scripts_change_nothing_but_the_time_taken` | One session ends with the same text, selection, messages and undo history whether scripts answer at once or after more keys |
| `random_scripts_keep_the_state_sound` | Three sessions, late, wrong and repeated answers, quitting and leaving: replay gives the same state, and every script asked for is awaited by its session until answered or interrupted |

Of 18 bugs planted in the script handling, the tests in `script.rs` caught 17 as first
written, and all 18 after one named test was extended.

CI runs 500 and 300 seeds in each pair. After larger changes, raise the loop bounds and run a release
build locally.
