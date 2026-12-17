# Local history

This can be tried in the [window](gui.md) or through the
[command-line client](running.md).

Each time a file is saved, Vyne keeps a copy of it in its own state directory. The copies
are not Git's: they cover files no repository has, and files outside any project. The
timeline lists them, shows one, compares it with the buffer and puts it back.

## The timeline

`C-x v H` (`local-history`) lists the copies of the file in the buffer, the newest
first. Each row has the time it was saved, in UTC, its size, and how the size changed from
the copy before: `+120 B`, `-3 B`, `same size`, or `first copy` for the oldest.

| Key | Does |
|---|---|
| `n`, `p` | Move to the next (older) or previous (newer) copy. |
| `RET` | Show the copy in a buffer of its own. |
| `d` | Show how the copy differs from the buffer now, as a [diff](diffs.md). |
| `r` | Put the copy back in the buffer, after asking. |
| `q` | Leave. |

The keys are listed at the foot of the timeline.

`d` and `r` compare with, and change, the buffer of the file, so the file must be open.
`r` asks `yes` or `no` and then replaces the text of the buffer with the copy, as one edit:
`C-/` takes it away. Nothing is saved until you save, which keeps the text you put back as
a new copy.

## Files saved lately

`M-x local-history-project` lists the files of the current project that have copies, the
one saved last first, with how many copies each has. `RET` opens a file's timeline.

## What is kept

- A save whose text is the same as the newest copy keeps nothing.
- `local-history-limit` (default 50) is how many copies each file keeps; the oldest go
  first.
- `local-history-max-file-size` (default 1048576, 1 MiB) is the size in bytes above which
  a file is not copied.
- `(set-setting! 'local-history #f)` turns it off. Copies already kept stay.
- Files opened over [ssh](remote.md) are not copied.

Copies are whole, uncompressed, in `local-history/` under the state directory, one folder
for each file named by a hash of its whole path.
