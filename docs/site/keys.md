# Commands and keys

**Vyne cannot be used yet:** no client exists to press these keys in. This page lists
what the editor already does with them.

The commands and keys are declared in Scheme. Typing, moving and deleting run directly
in the editor's core so that those keys stay quick; the other commands are written in
Scheme. Either kind can be replaced, and keys rebound, in Scheme
([how](scheme.md)), once there is somewhere to put your code.

Keys are written as in Emacs: `C-` is Control, `M-` is Meta (Alt or Option), `RET` is
Return and `DEL` is Backspace. A space separates keys pressed one after another.

## Editing

| Command | Keys | What it does |
|---|---|---|
| `self-insert-command` |  | Insert the typed text at every cursor, replacing selections. |
| `newline` | `RET` | Break the line at every cursor. |
| `delete-backward-char` | `DEL` | Delete the character before every cursor, or the selections. |
| `delete-char` | `<delete>`, `C-d` | Delete the character after every cursor, or the selections. |
| `undo` | `C-/`, `C-_`, `C-x u` | Undo your latest change in this buffer. |
| `undo-redo` | `C-M-_` | Redo the change you last undid in this buffer. |

## Movement

| Command | Keys | What it does |
|---|---|---|
| `forward-char` | `<right>`, `C-f` | Move every cursor forward one character. |
| `backward-char` | `<left>`, `C-b` | Move every cursor back one character. |
| `next-line` | `<down>`, `C-n` | Move every cursor down one line. |
| `previous-line` | `<up>`, `C-p` | Move every cursor up one line. |
| `move-beginning-of-line` | `<home>`, `C-a` | Move every cursor to the start of its line. |
| `move-end-of-line` | `<end>`, `C-e` | Move every cursor to the end of its line. |
| `beginning-of-buffer` | `M-<` | Move to the start of the buffer. |
| `end-of-buffer` | `M->` | Move to the end of the buffer. |

## Files

| Command | Keys | What it does |
|---|---|---|
| `save-buffer` | `C-x C-s` | Save the buffer to its file. |
| `save-buffer-anyway` | `C-x M-s` | Save the buffer to its file even if the file has changed on disk. |

## Session

| Command | Keys | What it does |
|---|---|---|
| `keyboard-quit` | `C-g` | Cancel: drop extra cursors and selections. |
| `save-buffers-kill-client` | `C-x C-c` | Disconnect this client. The server keeps running. |

## How keys behave

- A key with no command types its character. `self-insert-command` is what typing runs.
- An unfinished sequence such as `C-x` waits for the next key. `C-g` gets out of it.
- A sequence with no command is reported as undefined and does nothing else.
- Commands act at every cursor.
- Moving up and down keeps the column you started from across shorter lines. Columns
  count characters, so lines with wide characters or tabs do not line up exactly.
- Typing is undone up to 20 characters at a time. Pasted text is undone on its own.
- Repeating `undo` goes further back; it never redoes, unlike Emacs' default. Use
  `undo-redo`.

## Files

- Saving does not yet check whether the file has changed on disk since it was opened:
  **such changes would be overwritten.**
- There is no autosave or crash recovery yet.
