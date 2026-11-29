# Editing

Editing can be tried in the [window](gui.md) or through the
[command-line client](running.md). This page describes how it behaves; see also
[commands and keys](keys.md) and [Scheme](scheme.md).

## Files

- Files must be UTF-8. Vyne refuses to open anything else instead of damaging it.
- Line endings and a byte order mark are kept. A file that mixes LF and CRLF is left
  exactly as it is.

## Recovery

While the server runs, it keeps a copy of each file's unsaved changes, made every five
seconds and once more as it stops. This is not saving: your file changes only when you
save. If the server crashes or the machine stops, at most the last few seconds are lost.

When you open such a file again, Vyne says that it has unsaved changes from an earlier
run, which includes one that ended because its [last client left](running.md#coming-back).
Nothing changes until you choose:

| To | Press, or `run` in the command-line client |
|---|---|
| Put the changes back | `C-x M-r`, `recover-this-file` |
| Throw them away | `C-x M-k`, `discard-recovery-data` |

Putting them back is an ordinary change: undo reverses it, and the copy is removed once
you save. If you save without recovering, the copy is kept and offered again after the
server's next start.

Copies are kept in `~/.local/state/vyne/recovery`, which only you can read; set
`VYNE_STATE_DIR` or `XDG_STATE_HOME` before starting the server to keep them elsewhere.
They are plain files with your file's name, so you can also look at them yourself.

Limits:

- The `*scratch*` buffer is not copied.
- Nothing lists which files have copies. You are told when you open one.
- The offer does not say how old the copy is. If the file may have changed since, look
  at the result before saving, or undo.
- If you run two servers at once, each may offer the other's copies. Do not discard them.

## Several cursors

A window can have several selections at once. Selections that overlap are merged, and
all of them move correctly when text changes elsewhere, including changes made by other
people.

Each cursor has its own mark, and keeps its own piece of what is killed: see
[killing and yanking](killing.md).

## Undo and redo

Undo is yours. It reverses your own changes, including those made by commands you ran,
and leaves alone what other people and agents did. Their work never discards what you
can redo. Your history follows you, not the window you typed in.

Sometimes undo is refused, naming who is in the way: they have since changed the same
text, for example by deleting it or typing inside it. After they undo that change, you
can undo yours. Changes in other places never get in the way.

Redo works the same way: it is refused if someone has since changed the same place.

Limits:

- Undo does not skip a refused change to reach your older ones.
- Each author's history holds 10,000 changes.
- An agent's changes are undone only on request, separately from yours.
