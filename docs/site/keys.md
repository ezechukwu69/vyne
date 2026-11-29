# Commands and keys

These keys can be pressed in the [window](gui.md) or sent through the
[command-line client](running.md).

The commands and keys are declared in Scheme. Typing, moving and deleting run directly
in the editor's core so that those keys stay quick; the other commands are written in
Scheme. Either kind can be replaced, and keys rebound, in Scheme
([how](scheme.md)), in your [init file](configuration.md).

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
- These commands take no [argument](#arguments) yet.

## Selecting, killing and yanking

[Killing and yanking](killing.md) explains how these work together.

| Command | Keys | What it does |
|---|---|---|
| `set-mark-command` | `C-@`, `C-SPC` | Mark the places of the cursors, and select from them as you move; again, to stop. After C-u, go back to the mark, and to the one before it each time after. |
| `exchange-point-and-mark` | `C-x C-x` | Put the cursor where the mark is and the mark where the cursor was, selecting between. |
| `mark-whole-buffer` | `C-x h` | Select the whole buffer, with the cursor at its start. |
| `kill-line` | `C-k` | Remove the rest of the line, or the line break if only blanks are left before it. With an argument, remove that many lines, or back to the start of a line if it is not positive. |
| `kill-word` | `M-d` | Remove from each cursor to the end of the word after it, or over as many words as the argument says. |
| `backward-kill-word` | `M-DEL` | Remove from each cursor back to the start of the word before it, or over as many words as the argument says. |
| `kill-region` | `C-w` | Remove the region, keeping it to be yanked. |
| `kill-ring-save` | `M-w` | Keep a copy of the region to be yanked. |
| `yank` | `C-y` | Insert the latest kill at every cursor, replacing selections, and mark where it begins. |
| `yank-pop` | `M-y` | Replace what was just yanked with the kill before it, going round to the latest. |

## Movement

| Command | Keys | What it does |
|---|---|---|
| `forward-char` | `<right>`, `C-f` | Move every cursor forward one character. |
| `backward-char` | `<left>`, `C-b` | Move every cursor back one character. |
| `next-line` | `<down>`, `C-n`, `j`, `n` | Move every cursor down one line. |
| `previous-line` | `<up>`, `C-p`, `k`, `p` | Move every cursor up one line. |
| `forward-word` | `M-f` | Move every cursor to the end of the word after it. |
| `backward-word` | `M-b` | Move every cursor to the start of the word before it. |
| `scroll-up-command` | `<next>`, `C-v` | Show the text further down, keeping two lines in view. |
| `scroll-down-command` | `<prior>`, `M-v` | Show the text further up, keeping two lines in view. |
| `move-beginning-of-line` | `<home>`, `C-a` | Move every cursor to the start of its line. |
| `move-end-of-line` | `<end>`, `C-e` | Move every cursor to the end of its line. |
| `beginning-of-buffer` | `M-<` | Move to the start of the buffer. |
| `end-of-buffer` | `M->` | Move to the end of the buffer. |
| `recenter-top-bottom` | `C-l` | Scroll so that the cursor's line is in the middle, then at the top, then at the bottom, as the command is repeated. With a number, put the line that far from the top, or from the bottom if negative. |
| `goto-line` | `M-g M-g`, `M-g g` | Move to the start of a line given by its number, or by a numeric argument, marking where the cursor was. |

`M-<` and `M->` mark where the cursors were, unless a selection is under way, so that
`C-u C-SPC` goes back.
[Going to a line](goto-line.md) explains `goto-line`.

## Arguments

`C-u` and the digit keys give the next command a number, usually how many times to act.

| Command | Keys | What it does |
|---|---|---|
| `universal-argument` | `C-u` | Give the next command the argument four, four times more each time again; digits typed then give it a number instead. |
| `digit-argument` | `0`, `1`, `2`, `3`, `4`, `5`, `6`, `7`, `8`, `9`, `M-0`, `M-1`, `M-2`, `M-3`, `M-4`, `M-5`, `M-6`, `M-7`, `M-8`, `M-9` | Add a digit to the argument for the next command. |
| `negative-argument` | `-`, `M--` | Make the argument for the next command negative. |

- The plain digits and `-` mean this only while an argument is being typed. `-` is typed
  as itself once there are digits, and another `C-u` ends the number so that digits type
  again: `C-u 3 C-u 0` types `000`.
- The argument so far is shown where unfinished key sequences are.
- Moving by characters, words and lines, typing, `RET`, `TAB`, deleting, undo and redo,
  `C-v` and `M-v` (by that many lines), `C-a` and `C-e` (a line that many less one on),
  killing lines and words, `C-SPC`, `C-l` and `M-g g` (as the line to go to) use it. Other commands ignore it.
- A negative argument turns motions, deleting and killing round.
- One command inserts at most a mebibyte by repeating, and numbers stop at a million.
- A command that asks a question keeps the argument for when it is answered, so
  `C-u 3 M-x forward-char` moves three characters.
- Unlike Emacs, deleting with an argument does not keep what is deleted to be yanked,
  `C-u` before `undo` repeats it rather than undoing within the region, and `C-y`,
  `M-y`, searching, transposing and changing case take no argument.

## Files

| Command | Keys | What it does |
|---|---|---|
| `save-buffer` | `C-x C-s` | Save the buffer to its file. |
| `save-buffer-anyway` | `C-x M-s` | Save the buffer to its file even if the file has changed on disk. |
| `save-some-buffers` | `C-x s` | Save buffers that have files and unsaved changes, asking about each. |
| `recover-this-file` | `C-x M-r` | Put back the unsaved changes an earlier run of the server kept for this file. |
| `discard-recovery-data` | `C-x M-k` | Remove the unsaved changes an earlier run of the server kept for this file. |
| `write-file` | `C-x C-w` | Write the buffer to another file, which it visits from then on. |

[Writing to another file](write-file.md) explains `write-file`.

## Directories

[Directory listings](dired.md) have keys of their own, which apply only in them.

| Command | Keys | What it does |
|---|---|---|
| `dired` | `C-x d` | Show a directory as lines of text, to open, mark, delete, copy and rename its files. |
| `dired-other-window` | `C-x 4 d` | Show a directory in another window, and move the keyboard there. |
| `dired-find-file` | `RET`, `e`, `f` | Open the file or directory on this line. |
| `dired-find-file-other-window` | `o` | Open the file or directory on this line in another window. |
| `dired-up-directory` | `^` | Show the directory this one is in. |
| `dired-revert` | `g` | Read the directory again, keeping the marks of the files that are still there. |
| `dired-next-line` | `SPC`, `n` | Move to the name on the next line. |
| `dired-previous-line` | `p` | Move to the name on the line before. |
| `dired-mark` | `m` | Mark the file on this line, and move down. |
| `dired-unmark` | `u` | Remove the mark of this line, and move down. |
| `dired-flag-file-deletion` | `d` | Flag the file on this line to be deleted by x, and move down. |
| `dired-unmark-backward` | `DEL` | Move up, and remove the mark of that line. |
| `dired-unmark-all-marks` | `U` | Remove every mark and deletion flag. |
| `dired-toggle-marks` | `t` | Mark the files that are not marked, and unmark those that are. Deletion flags stay. |
| `dired-do-delete` | `D` | Delete the marked files, or the one on this line, after asking. Directories go with everything in them. |
| `dired-do-flagged-delete` | `x` | Delete the files flagged with d, after asking. Directories go with everything in them. |
| `dired-do-copy` | `C` | Copy the marked files, or the one on this line. Nothing is written over. |
| `dired-do-rename` | `R` | Rename or move the marked files, or the one on this line. Nothing is written over. |
| `wdired-change-to-wdired-mode` | `C-x C-q` | Edit the names in a listing as text, to rename the files. |
| `wdired-abort-changes` | `C-c C-k` | Stop editing the names, and leave the files as they are. |
| `wdired-finish-edit` | `C-c C-c`, `C-x C-s` | Rename the files whose names were edited, after asking. |

[The explorer](explorer.md) has keys of its own too, as well as `n`, `j`, `p` and `k`
above, which apply only in it.

| Command | Keys | What it does |
|---|---|---|
| `explorer` | `C-x C-j` | Show a folder as a tree in a panel at the side, with the file you are on in it. |
| `find-directory` |  | Show a directory, as a listing or in the explorer, as the setting directory-view says. Vyne runs it when a directory is opened; a command of this name of your own takes its place. |
| `explorer-open` | `RET`, `l` | Open the file on this line in the main window, or open or close the folder. |
| `explorer-close-folder` | `h` | Close the folder on this line, or else the one this line is in. |
| `explorer-up` | `DEL`, `^` | Show the folder above the one at the top. |
| `explorer-set-root` | `.` | Put the folder on this line, or the one its file is in, at the top. |
| `explorer-collapse-all` | `Z` | Close every folder in the explorer. |
| `explorer-toggle-hidden` | `H` | Show the files whose names begin with a dot, or hide them again. |
| `explorer-toggle-ignored` | `I` | Show the files that .gitignore files leave out, or hide them again. |
| `explorer-filter` | `/` | Show only the names that hold what you type, in the folders that are open. RET keeps the filter, and DEL takes a character back. |
| `explorer-add` | `a` | Make an empty file, or a folder if the name ends in /, in the folder at the cursor. Nothing is written over. |
| `explorer-rename` | `r` | Give the file or folder on this line another name. Nothing is written over. |
| `explorer-copy` | `c` | Copy the file or folder on this line. Nothing is written over. |
| `explorer-move` | `m` | Move the file or folder on this line. Nothing is written over. |
| `explorer-delete` | `d` | Delete the file or folder on this line, after asking. A folder goes with everything in it. |
| `explorer-copy-path` | `y` | Copy the full path on this line, to be yanked as text or pasted with P. |
| `explorer-paste` | `P` | Copy the file or folder whose path was last copied with y into the folder at the cursor. Nothing is written over. |
| `explorer-revert` | `g` | Read the folders that are open in the explorer again. |

## Buffers

| Command | Keys | What it does |
|---|---|---|
| `view-echo-area-messages` | `C-h e` | Show the messages buffer, which keeps what the message area has said. |
| `next-buffer` | `C-x <right>` | Show the buffer opened after this one, or the first after the last. |
| `previous-buffer` | `C-x <left>` | Show the buffer opened before this one, or the last before the first. |
| `kill-buffer` | `C-x k` | Close a buffer chosen by name, the current one by default, asking before unsaved changes are lost. |

[Killing and saving buffers](buffers.md) explains the questions asked.

## Windows

[Windows](windows.md) explains them.

| Command | Keys | What it does |
|---|---|---|
| `delete-other-windows` | `C-x 1` | Close every window but this one. |
| `enlarge-window` | `C-x ^` | Make this window a line taller, or as many lines as the argument says; shorter if it is negative. |
| `enlarge-window-horizontally` | `C-x }` | Make this window wider by a percent of the width it shares, or as many as the argument says. |
| `shrink-window-horizontally` | `C-x {` | Make this window narrower by a percent of the width it shares, or as many as the argument says. |
| `delete-window` | `C-x 0` | Close this window, giving its room to its neighbour. |
| `find-file-other-window` | `C-x 4 C-f`, `C-x 4 f` | Show a file chosen by its path in another window, and move the keyboard there. |
| `other-window` | `C-x o` | Move the keyboard to the next window, or as many windows on as the argument says. |
| `quit-window` | `C-x 4 q`, `q` | Put away what this window shows: close a window made for it, or show what it showed before. |
| `toggle-popup` | `C-x w p` | Put the popup away, or bring back the one up last. Its buffer is kept. |
| `next-popup` | `C-x w n` | Bring up the next of the buffers that have been popups. |
| `split-window-below` | `C-x 2` | Split the window in two, one above the other. |
| `split-window-right` | `C-x 3` | Split the window in two, side by side. |
| `switch-to-buffer-other-window` | `C-x 4 b` | Show a buffer chosen by name in another window, and move the keyboard there. |

## Prompts

| Command | Keys | What it does |
|---|---|---|
| `execute-extended-command` | `M-x` | Run a command chosen by name, from a list that shows each one's key, category and description, with those chosen lately first. |
| `find-file` | `C-x C-f` | Show a file chosen by its path, creating it when first saved if it is not there. |
| `forget-history` |  | Forget the answers given to prompts, those saved between runs too. |
| `history-order-mode` |  | Turn on or off listing recently used choices first in every prompt. |
| `minibuffer-cycle-matching` | `C-c C-s` | Match the input in the next way: words, prefix, substring, regexp, flex, then each style you define. |
| `minibuffer-export` | `C-c C-e` | Close the prompt and show the candidates that match in a buffer, one to a line. |
| `minibuffer-toggle-history-order` | `C-c C-o` | List the choices you made before first, latest first, or return to the usual order. |
| `switch-to-buffer` | `C-x b` | Show a buffer chosen by name. |

[Prompts](prompts.md) explains how to answer them. These keys apply while one is open,
before the ones above:

| Command | Keys | What it does |
|---|---|---|
| `minibuffer-accept` | `RET` | Answer the prompt with the selected candidate, or the input if none is; on a directory, go into it. |
| `minibuffer-accept-input` | `M-RET` | Answer the prompt with the input as it is, whatever is selected. |
| `minibuffer-backward-delete` | `DEL` | Delete the character before the cursor. In a prompt for a file, right after a /, delete the whole name before it. |
| `minibuffer-next-candidate` | `<down>`, `C-n` | Select the next candidate. |
| `minibuffer-previous-candidate` | `<up>`, `C-p` | Select the previous candidate. |
| `minibuffer-insert-candidate` | `TAB` | Make the input the selected candidate. |
| `minibuffer-previous-answer` | `M-p` | Replace the input with the answer given before it to the same command. |
| `minibuffer-next-answer` | `M-n` | Replace an earlier answer in the input with the one given after it, or with what had been typed. |

## Scheme

| Command | Keys | What it does |
|---|---|---|
| `eval-expression` | `M-:` | Evaluate Scheme typed in a prompt, and show its value. The code may use cx to work on the buffer. |
| `eval-buffer` | `C-c C-b`, `C-c C-c` | Evaluate the whole buffer as Scheme, such as the init file after changing it. |
| `eval-region` | `C-c C-r` | Evaluate the selected text as Scheme. |

See [configuring Vyne](configuration.md).

## Modes

[Modes](modes.md) say what a buffer is edited as. In a Scheme buffer, `C-c C-c` also
evaluates it.

| Command | Keys | What it does |
|---|---|---|
| `fundamental-mode` |  | Edit this buffer with no language in mind. |
| `text-mode` |  | Edit this buffer as plain text. |
| `scheme-mode` |  | Edit this buffer as Scheme. |
| `rust-mode` |  | Edit this buffer as Rust. |
| `dired-mode` |  | Show this buffer as a directory listing. |
| `wdired-mode` |  | Show this buffer as a directory listing whose names are being edited. |
| `explorer-mode` |  | Show this buffer as the directory explorer. |

## Help

[Help](help.md) opens in the `*help*` buffer; `C-h C-h` opens its [menu](menus.md). The keys from `RET` on work only there, except `C-c C-d`, which is for Scheme buffers.

| Command | Keys | What it does |
|---|---|---|
| `describe-function` | `C-h f` | Describe a function or command chosen by name: what it takes and does, and an example. |
| `describe-command` | `C-h x` | Describe a command chosen by name: what it does, its keys and an example. |
| `describe-key` | `C-h k` | Describe the command that a key sequence runs, typed after this one. |
| `apropos` | `C-h a` | List the commands and functions whose name or description mentions what is typed. |
| `apropos-command` |  | List the commands whose name or description mentions what is typed. |
| `help-menu` | `C-h C-h` | Choose from a menu what to ask help about. |
| `help-open-source` | `o` | In help, open the file where the command or function whose name is at the cursor is defined, at that line. Vyne's own files open as copies that cannot be changed. |
| `describe-mode` | `C-h m` | Describe the modes on in the buffer and list the keys each binds. After C-u, describe a mode chosen by name. |
| `describe-bindings` | `C-h b` | List the keys in effect in the buffer and the commands they run, except those of prompts and searches. |
| `describe-variable` | `C-h v` | Describe a setting chosen by name: what it is, its value and how to change it. |
| `describe-symbol-at-point` | `C-h .` | Describe the command or function whose name is at the cursor. |
| `help-mode` |  | Read what help says. |
| `help-follow` | `RET` | In help, describe the command or function whose name is at the cursor. |
| `help-source` | `s` | In help, show the source of the command or function whose name is at the cursor. |
| `help-back` | `l` | Go back to the page help showed before this one. |
| `help-forward` | `r` | Go forward again to the page gone back from. |
| `help-quit` | `q` | Leave help: close a window made for it, or show what the window showed before. |
| `describe-call` | `C-c C-d` | Describe the function whose call is being typed at the cursor. |

## Text size

| Command | Keys | What it does |
|---|---|---|
| `text-scale-increase` | `C-x C-+`, `C-x C-=` | Show text a step larger, in every window of this server. |
| `text-scale-decrease` | `C-x C--` | Show text a step smaller, in every window of this server. |
| `text-scale-reset` | `C-x C-0` | Show text at the size set. |

## Themes

| Command | Keys | What it does |
|---|---|---|
| `load-theme` |  | Draw with a theme chosen from those there are, shown as you move through them. With C-u, only for the system appearance the theme is made for. |
| `import-zed-theme` |  | Turn the Zed theme file in this buffer into Vyne themes, shown as Scheme in another buffer to read, evaluate and save. |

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
| `save-buffers-kill-client` | `C-x C-c` | Disconnect this client. The server then quits, unless it is kept or others are connected. |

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
