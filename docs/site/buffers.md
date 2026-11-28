# Killing and saving buffers

**Vyne has no window yet.** These commands can be tried through the
[command-line client](running.md).

| Press | To |
|---|---|
| `C-x k` | Kill (close) a buffer |
| `C-x s` | Save the files that have unsaved changes, asking about each |

Buffers belong to the server and are shared by everyone connected to it. Killing one
closes it for all of them.

## Killing a buffer

`C-x k` asks which buffer. The one you are looking at comes first, so `RET` alone kills
it. To kill another, type part of its name and press `RET`.

If the buffer has a file and unsaved changes, you are asked what to do:

| Answer | What happens |
|---|---|
| `no` (`n`, or `RET` alone) | Nothing |
| `yes` (`y`) | The buffer is killed and the changes are lost |
| `save and then kill` (`sa`) | The file is saved, and the buffer killed once that has worked |

Type the letters shown and press `RET`.

- A killed buffer cannot be brought back. Its undo history and marks go with it, and so
  does the [recovery copy](editing.md#recovery) of its changes. What you killed with
  `C-k` and the like can still be yanked.
- Every window that showed it goes back to the buffer it showed before, or else to the
  most recently opened file, or else to `*scratch*`. Others are told why.
- If someone changes the buffer after you are asked, `yes` keeps it and says so. Ask
  again if you still want it gone.
- A buffer being saved is killed when the save has finished. It stays if the save fails,
  or if it has newer changes that you did not agree to lose.
- A search in the buffer ends. A command that was still running on it does nothing.
- A buffer without a file is killed without a question, whatever it holds.

### `*scratch*` and `*messages*`

- There is always a `*scratch*` buffer. Killing it throws its text away, without a
  question and for everyone, and puts an empty one in its place.
- `*messages*` cannot be killed.

## Saving several files

`C-x s` asks about each buffer that has a file and unsaved changes, oldest first. Answer
with a letter and `RET`:

| Answer | What happens |
|---|---|
| `y`, or `RET` alone | Save this file and ask about the next |
| `n` | Leave it and ask about the next |
| `!` | Save this file and all the rest without asking |
| `.` | Save this file and stop |
| `q` | Stop |
| `v` | Show the buffer, and ask about it again |

`C-g` stops too. Files already saved stay saved. If there is nothing to save, Vyne says
`(No files need saving)`.

A file that has changed on disk is not overwritten: see `save-buffer-anyway` in
[commands and keys](keys.md).

## Differences from Emacs

- You choose from a list; `RET` alone at "kill anyway?" means `no`, and `y` followed by
  `RET` is enough to mean `yes`.
- At "Save file?", each answer needs `RET`, and `RET` alone saves, where it stops in
  Emacs. `v` takes the place of `C-r` and leaves the window on that buffer. There is no
  `d` to see the differences, and no `C-u C-x s` to save without asking.
- Nothing more is said if you answer `n` to every file.
- Buffers without a file are never offered for saving.
- `*messages*` cannot be killed, and a new `*scratch*` appears at once.
- The recovery copy of a killed buffer is removed. Emacs keeps its auto-save file.
- `C-x C-c` does not ask about unsaved files: it disconnects, and the server keeps them.
