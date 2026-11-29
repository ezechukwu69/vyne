# Writing to another file

This can be tried in the [window](gui.md) or through the
[command-line client](running.md).

`C-x C-w` writes the buffer to a file you name. From then on the buffer belongs to that
file: it takes the file's name, and `C-x C-s` saves there. The old file is left as it is.
Everyone who has the buffer open sees the change. It works for `*scratch*` too, after
which there is a new, empty `*scratch*`.

## Naming the file

The [prompt](prompts.md#files) starts in the directory of the buffer's file, or in `/`.
Type the rest of the path and press `RET`, or type `~` to begin again from your
[home directory](prompts.md#files).

While names in the list match what you typed, `RET` chooses the selected one. To write the
path exactly as typed, press `M-RET`. That includes pressing `RET` before typing a name,
which chooses the first file listed.

A path ending in `/` names a directory: with `M-RET`, the file is written there under the
name it has now, or under the buffer's name if it has no file.

## Replacing a file

If there is already a file there, you are asked:

```
File /home/me/notes exists; overwrite?
```

Type `y` and press `RET` to replace it. `RET` alone answers no, and `C-g` also writes
nothing.

## When nothing is written

| You are told | Because |
|---|---|
| `Buffer ... is visiting ...` | That file is open in another buffer. Choose another path |
| `... is still being written` | The buffer is being saved. Try again |
| `... is already being written` | Another buffer is being written there |
| `... has appeared on disk` | A file was created there just now. Run `C-x C-w` again |
| `cannot write ...` | For example the directory does not exist, the file is read-only, or the path names a directory |
| `*messages* is read-only ...` | The messages buffer stays what it is |

If writing fails, the buffer keeps its old name and file, and your changes stay unsaved.

## Differences from Emacs

- A file open in another buffer is never written. Emacs asks whether to go on.
- The buffer changes its name only once the file has been written.
- Answer with `y` and `RET`, not `y` alone.
- Directories are not created, and a directory named without a final `/` is refused.
- The new file does not take over the old file's permissions, such as being executable.

[Recovery copies](editing.md#recovery) follow the buffer to its new file.
