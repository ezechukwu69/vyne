# Commands and keys

**Vyne has no window yet.** These keys can be pressed through the
[command-line client](running.md).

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
| `insert-tab` | `TAB` | Insert a tab at every cursor. |

## Reordering and changing case

| Command | Keys | What it does |
|---|---|---|
| `transpose-chars` | `C-t` | Swap the characters around every cursor and move past them; at a line's end, the two before. |
| `transpose-words` | `M-t` | Swap the words around every cursor, keeping what is between them, and move past both. |
| `upcase-word` | `M-u` | Make the text from every cursor to the end of the word after it upper case, and move there. |
| `downcase-word` | `M-l` | Make the text from every cursor to the end of the word after it lower case, and move there. |
| `capitalize-word` | `M-c` | Capitalize the text from every cursor to the end of the word after it, and move there. |
| `upcase-region` | `C-x C-u` | Make the region upper case. |
| `downcase-region` | `C-x C-l` | Make the region lower case. |

- `C-t` pressed again carries a character further on. At the end of a line it swaps the
  two before the cursor; at the start of one, the line break and the first character.
- `M-t` swaps the word before the cursor, or around it, with the next one. If no word
  comes before the cursor, blanks and punctuation at the start of the buffer count as part
  of the first word.
- `M-u`, `M-l` and `M-c` change case from the cursor, which may be inside a word, to the
  end of that word or of the next one.
- `C-x C-u` and `C-x C-l` change the case of the [region](killing.md). They do not ask
  first, as Emacs does.
- Case follows Unicode and no particular language, so I and i are a pair in Turkish text
  too. A change of case may change the length of the text, as when ß becomes SS.
- Words are runs of letters and digits, of one script or several.
- With several cursors each acts for itself. Where two would change the same text, the
  first does and they become one cursor.
- There are no repeat counts or negative arguments yet.

## Selecting, killing and yanking

[Killing and yanking](killing.md) explains how these work together.

| Command | Keys | What it does |
|---|---|---|
| `set-mark-command` | `C-@`, `C-SPC` | Mark the places of the cursors, and select from them as you move; again, to stop. |
| `exchange-point-and-mark` | `C-x C-x` | Put the cursor where the mark is and the mark where the cursor was, selecting between. |
| `mark-whole-buffer` | `C-x h` | Select the whole buffer, with the cursor at its start. |
| `kill-line` | `C-k` | Remove the rest of the line, or the line break if only blanks are left before it. |
| `kill-word` | `M-d` | Remove from each cursor to the end of the word after it. |
| `backward-kill-word` | `M-DEL` | Remove from each cursor back to the start of the word before it. |
| `kill-region` | `C-w` | Remove the region, keeping it to be yanked. |
| `kill-ring-save` | `M-w` | Keep a copy of the region to be yanked. |
| `yank` | `C-y` | Insert the latest kill at every cursor, replacing selections, and mark where it begins. |
| `yank-pop` | `M-y` | Replace what was just yanked with the kill before it, going round to the latest. |

## Movement

| Command | Keys | What it does |
|---|---|---|
| `forward-char` | `<right>`, `C-f` | Move every cursor forward one character. |
| `backward-char` | `<left>`, `C-b` | Move every cursor back one character. |
| `next-line` | `<down>`, `C-n` | Move every cursor down one line. |
| `previous-line` | `<up>`, `C-p` | Move every cursor up one line. |
| `forward-word` | `M-f` | Move every cursor to the end of the word after it. |
| `backward-word` | `M-b` | Move every cursor to the start of the word before it. |
| `scroll-up-command` | `<next>`, `C-v` | Show the text further down, keeping two lines in view. |
| `scroll-down-command` | `<prior>`, `M-v` | Show the text further up, keeping two lines in view. |
| `move-beginning-of-line` | `<home>`, `C-a` | Move every cursor to the start of its line. |
| `move-end-of-line` | `<end>`, `C-e` | Move every cursor to the end of its line. |
| `beginning-of-buffer` | `M-<` | Move to the start of the buffer. |
| `end-of-buffer` | `M->` | Move to the end of the buffer. |

## Files

| Command | Keys | What it does |
|---|---|---|
| `save-buffer` | `C-x C-s` | Save the buffer to its file. |
| `save-buffer-anyway` | `C-x M-s` | Save the buffer to its file even if the file has changed on disk. |
| `recover-this-file` | `C-x M-r` | Put back the unsaved changes an earlier run of the server kept for this file. |
| `discard-recovery-data` | `C-x M-k` | Remove the unsaved changes an earlier run of the server kept for this file. |

## Buffers

| Command | Keys | What it does |
|---|---|---|
| `view-echo-area-messages` | `C-h e` | Show the messages buffer, which keeps what the message area has said. |
| `next-buffer` | `C-x <right>` | Show the buffer opened after this one, or the first after the last. |
| `previous-buffer` | `C-x <left>` | Show the buffer opened before this one, or the last before the first. |

## Prompts

| Command | Keys | What it does |
|---|---|---|
| `execute-extended-command` | `M-x` | Run a command chosen by name. |
| `find-file` | `C-x C-f` | Show a file chosen by its path, creating it when first saved if it is not there. |
| `switch-to-buffer` | `C-x b` | Show a buffer chosen by name. |

[Prompts](prompts.md) explains how to answer them. These keys apply while one is open,
before the ones above:

| Command | Keys | What it does |
|---|---|---|
| `minibuffer-accept` | `RET` | Answer the prompt with the selected candidate; on a directory, go into it. |
| `minibuffer-accept-input` | `M-RET` | Answer the prompt with the input as it is, whatever is selected. |
| `minibuffer-next-candidate` | `<down>`, `C-n` | Select the next candidate. |
| `minibuffer-previous-candidate` | `<up>`, `C-p` | Select the previous candidate. |
| `minibuffer-insert-candidate` | `TAB` | Make the input the selected candidate. |

## Searching

[Searching](search.md) explains how a search behaves.

| Command | Keys | What it does |
|---|---|---|
| `isearch-forward` | `C-s` | Search forward for what is typed, or go on to the next match. |
| `isearch-backward` | `C-r` | Search backward for what is typed, or go on to the match before. |
| `isearch-forward-regexp` | `C-M-s` | Search forward for the regular expression typed, or go on to the next match. |
| `isearch-backward-regexp` | `C-M-r` | Search backward for the regular expression typed, or go on to the match before. |

These keys also apply during a search. Typed text is added to what is searched for, and
any other key ends the search and does what it always does.

| Command | Keys | What it does |
|---|---|---|
| `isearch-delete-char` | `DEL` | Take back the latest change to the search: a character, or a move to a match. |
| `isearch-exit` | `RET` | End the search where it is, marking where it began. |
| `isearch-toggle-regexp` | `M-r` | Switch between searching for the string as it is and as a regular expression. |
| `isearch-toggle-case-fold` | `M-c` | Switch between letters matching their other case and only their own. |
| `isearch-ring-retreat` | `M-p` | Search for the string searched for before this one. |
| `isearch-ring-advance` | `M-n` | Search for the string searched for after this one. |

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

## Messages

- Short feedback and errors appear in the message area below the window. It shows the
  latest message until you next press a key, enter text, run a command or open a file,
  and it never takes focus.
- The `*messages*` buffer keeps the last 1,000 lines said, to every session. You can move
  and select in it but not change it. A window whose cursor is at its end follows new
  lines. `C-x <left>` leaves it.
- The command-line client prints each message as it arrives.

## Files

- Saving refuses to overwrite a file that another program has changed since it was
  opened or last saved. `C-x M-s` overwrites it anyway.
- Unsaved changes in files are copied for [recovery](editing.md#recovery). That is not
  saving: the file itself is only changed when you save.
