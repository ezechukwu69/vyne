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
| `self-insert-command` |  | Insert the typed text at every cursor, replacing selections. A character of the setting auto-pairs brings its other with it, or goes around the selection. |
| `agent-accept-all` | `A` | Accept every hunk of the edit the agent waits on. |
| `agent-always` | `a` | Allow the command the agent waits on for the rest of this session. |
| `agent-cards-read` |  | Keep the cards the agents hold, for the sessions list to show: what the task that asks the board runs. |
| `agent-close` |  | Close the agent panel. The agent keeps running; open the panel again from the sessions. |
| `agent-folder-chosen` |  | Put the folder chosen at the prompt in the agent picker's Folder there field. |
| `agent-full-output` | `d` | Show the whole output of the agent's tool calls, or only the first lines. |
| `agent-hosts-listed` |  | Show the machines an agent can run on in the picker: the hosts of ~/.ssh/config and the tailnet's. |
| `agent-mode` |  | Show this buffer as an agent surface. |
| `agent-model` | `C-c m` | Choose the model of the agent, among those it offers. |
| `agent-model-chosen` |  | Set the model the user chose. |
| `agent-panel` | `C-c a a` | Show the panel of the agent you were last working with, or the sessions if there is none. |
| `agent-picker-approval` | `m` | Choose the approval mode the agent starts in, where it takes one at its start. |
| `agent-picker-carry` | `b` | Turn on or off bringing the uncommitted work to the other machine. |
| `agent-picker-clone` | `c` | Turn on or off cloning the project to the other machine when the folder is missing. |
| `agent-picker-folder` | `f` | Choose the folder on the other machine, in the minibuffer from the folders there. |
| `agent-picker-host` | `h` | Edit the machine the picker starts the agent on: ssh:name, tailscale:name or a name of ~/.ssh/config. |
| `agent-picker-install` | `i` | Say how to install the agent chosen, when it is not on the PATH. |
| `agent-picker-mode` |  | Choose an agent to start: p the project, w a new worktree, m the approval mode, t the first prompt, i how to install, 1 to 9 the agent; on another machine h the host, u the user, f the folder there, c cloning it there, b bringing your work. |
| `agent-picker-pick-1` | `1` | Choose agent 1 of the picker's list. |
| `agent-picker-pick-2` | `2` | Choose agent 2 of the picker's list. |
| `agent-picker-pick-3` | `3` | Choose agent 3 of the picker's list. |
| `agent-picker-pick-4` | `4` | Choose agent 4 of the picker's list. |
| `agent-picker-pick-5` | `5` | Choose agent 5 of the picker's list. |
| `agent-picker-pick-6` | `6` | Choose agent 6 of the picker's list. |
| `agent-picker-pick-7` | `7` | Choose agent 7 of the picker's list. |
| `agent-picker-pick-8` | `8` | Choose agent 8 of the picker's list. |
| `agent-picker-pick-9` | `9` | Choose agent 9 of the picker's list. |
| `agent-picker-project` | `p` | Edit the project the picker starts the agent in. |
| `agent-picker-prompt` | `t` | Edit the first prompt of an agent in the panel. |
| `agent-picker-user` | `u` | Edit the user the agent runs as on another machine. |
| `agent-picker-worktree` | `w` | Turn on or off a new worktree for the agent, and name its branch. |
| `agent-project-chosen` |  | Put the folder chosen at the prompt in the agent picker's Project field. |
| `agent-reject-all` | `R` | Reject every hunk of the edit the agent waits on. |
| `agent-send` |  | Send what is typed in the panel's message field to the agent. |
| `agent-session-close` | `x` | Forget the ended agent session of the row the cursor is on. |
| `agent-session-open` |  | Open the panel of the agent session of the row the cursor is on; for an agent in a terminal, show its terminal. |
| `agent-session-retry` | `r` | Start the agent of the failed session of the row the cursor is on again, in the same folder, and forget the failed one. |
| `agent-session-stop` | `k` | Ask whether to end the agent session of the row the cursor is on. |
| `agent-session-stopped` |  | End the agent session that agent-session-stop asked about, if the answer was yes. |
| `agent-sessions` | `C-c j` | Show every agent session, what each is doing and which wait for you. |
| `agent-start` | `C-c a s`, `s` | Start an agent: pick which, in which project, and what to ask it first. |
| `agent-started` |  | Show the agent that was started, or say why it did not start, taking away the worktree made for it. |
| `agent-stop` | `C-c C-k` | Interrupt what the agent is doing, or end its session. Asks first. |
| `agent-stopped` |  | Do what the answer to the question of agent-stop was. |
| `agent-turn-undone` |  | Say what agent-undo-turn did. |
| `agent-undo-turn` | `C-c a u`, `u` | Take back what the agent's last writing turn changed, in every buffer it touched, as one. Your own changes stay. Files that were written while no buffer held them are not undone. |
| `agent-wrote` |  | Tell the agent that an edit it was allowed to make has been made in the buffer of its file, or write the file itself when no buffer holds it. |
| `agent-edit-plan` | `C-c a e`, `e` | Change the steps of the plan that are left: type them separated by semicolons, and the agent is told to go on from them. |
| `agent-fold-step` | `C-c a f`, `f` | Fold the output of every step of the agent's work, or unfold them all. A step's own arrow folds just that one. |
| `agent-mention` | `@`, `C-c a @` | Add what the agent should look at to your message: in a buffer with a selection, that selection; otherwise a file or an open buffer, which you choose. |
| `agent-mention-buffer` |  | Mention the open buffer the user chose. |
| `agent-mention-file` |  | Mention the file the user chose. |
| `agent-mention-kind` |  | Ask which file or buffer to mention, after agent-mention asked what kind. |
| `agent-mention-kind-file` |  | Ask which file to mention. |
| `agent-mention-pick` |  | Mention what the user chose in the list that an @ typed in the message opens. |
| `agent-newline` | `C-j`, `M-RET` | Start another line of the message in the agent panel (S-RET; M-RET and C-j do the same where a terminal cannot tell S-RET): RET still sends the whole of it. |
| `agent-no` | `C-c a n`, `n` | Reject the hunk the agent waits on, or deny the command it waits on. |
| `agent-yes` | `C-c a y`, `y` | Accept the hunk the agent waits on, or allow the command it waits on once. |
| `agent-pause` | `C-c a p`, `p` | Ask the agent to stop when the plan step that is running now ends, or take that back. |
| `agent-plan-edited` |  | Tell the agent the plan the user wrote. |
| `agent-resume` | `C-c a r` | Bring back an earlier agent session of this run: pick which, and a new session of that agent in that folder loads or resumes it. |
| `agent-resume-chosen` |  | Start the agent of the session the user chose again, and resume that session in it. |
| `agent-resumed` |  | Show the session that agent-resume brought back, or say why it could not. |
| `agent-terminal` | `C-c a t` | Start a coding agent in a terminal, in this project, with the Board's MCP server set up for it. |
| `agent-terminal-chosen` |  | Start the agent the user chose in a terminal. |
| `agent-terminal-jump` | `C-c a o` | Show the terminal of an agent: the one a Board window asked for, else one you choose. |
| `agent-terminal-jumped` |  | Show the agent terminal the user chose. |
| `agent-terminal-start-queued` |  | Start the agent terminals asked for from outside the editor, such as the Board's start agent, and show the last. |
| `agent-terminal-start-quietly` |  | Start the agent terminals the Board asked for, for cards that wait, without showing them; C-c a o shows one. |
| `agent-terminal-wake` |  | Type what the Board's wake-up asked into the agent terminals still running: a card for an agent idle at its prompt. |
| `newline` |  | Break the line at every cursor. |
| `newline-and-indent` | `C-j` | Break the line at every cursor and indent the new line by the syntax; where there are no rules for it, as the line was and a step further after an open bracket, if smart-indent is on. Between a pair of brackets the closing one gets a line of its own. With an argument, this is newline. |
| `delete-backward-char` | `C-h`, `DEL` | Delete the character before every cursor, or the selections; between the two of a pair in auto-pairs, with nothing in it, both. |
| `delete-char` | `<delete>`, `C-d` | Delete the character after every cursor, or the selections. |
| `undo` | `C-/`, `C-_`, `C-x u`, `u` | Undo your latest change in this buffer. |
| `undo-redo` | `C-M-_`, `C-r`, `r` | Redo the change you last undid in this buffer. |
| `undo-later` | `M-+`, `g +` | Go to the state of the text made after this one, as undo-earlier goes to the one made before. An argument goes on as many states. |
| `undo-history-previous` | `k`, `p` | Move the cursor to the row before it in the undo history, the state made after. |
| `undo-history-taken` |  | Take the text to the state chosen, once its buffer is shown again. |
| `undo-history-take` | `RET` | Take the text to the state at the cursor of the list, and close the list. |
| `undo-history-show` |  | Show what the state of the text that the cursor moved to looked like. |
| `undo-history-read` |  | Show the states of a text that undo-states! has told of, or what one of them looked like. |
| `undo-history-next` | `j`, `n` | Move the cursor to the next row of the undo history, the state made before. |
| `undo-history-mode` |  | Show this buffer as a list of the states of a text. |
| `undo-history` | `C-x U`, `g` | List the states your changes have brought this buffer's text through, the newest first, with how undo reaches each, and show what the one at the cursor looked like beside them, with what its change did. Those you undid and then typed over are on another branch, and are there too. RET takes the text to the state at the cursor, g reads the list again, and q leaves the text as it is. |
| `undo-earlier` | `M-_`, `g -` | Go to the state the text was in before this one was made, whether or not undo reaches it: what you undid and then typed over comes back. An argument goes back as many states. |
| `insert-tab` |  | Insert a tab at every cursor. |
| `indent-for-tab` | `TAB` | Indent the lines of the cursors, or of the region, by the syntax; a cursor in its line's indentation goes to the end of it. Where the syntax says nothing of the line, insert one step of indentation. In a buffer without rules of indentation, insert a tab, or where a step of indent-unit is spaces, spaces up to the next step. With an argument, this is insert-tab. |
| `snippet-next-place` | `TAB` | Select the next place of the snippet being filled in; at the last one it is done with. A snippet comes with a completion, and is left once the cursor goes out of it. |
| `snippet-previous-place` | `M-TAB` | Select the place before this one in the snippet being filled in. |
| `toggle-read-only` | `C-x C-q` | Stop this buffer's text being changed, or let it be changed again. |
| `toggle-indent-guides` |  | Draw lines through this buffer's indentation, or stop. They come back as far apart as they were, else as the setting indent-guides says, else one step of indentation apart. |
| `markdown-live-toggle` |  | Draw this Markdown buffer as it reads, with its marks hidden except on the lines being edited, or as it is written. The setting markdown-live says which for every buffer in markdown-mode. |
| `toggle-relative-line-numbers` |  | Number the lines from the cursor's, or from the top of the buffer again, in every buffer. Turns the numbers on when they are off. A mode that hides them, such as a version control list, still does. |
| `fill-paragraph` | `M-q` | Break the lines of the paragraph at each cursor, or of those of the region, anew, so that none goes past the column fill-column says. Comment marks, quotation marks and the indentation of lists are kept. In code only comments, and strings over several lines, are filled, unless a region says which lines. |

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
| `fill-paragraph-sentences` |  | Put each sentence of the paragraph at each cursor, or of those of the region, on a line of its own, whatever the width, keeping comment marks, quotation marks and the indentation of lists. A sentence ends in a full stop, ! or ? before a word that does not begin in a small letter, but not after an initial or an abbreviation such as e.g. or Dr. |
| `unfill-paragraph` |  | Join the lines of the paragraph at each cursor, or of those of the region, into one, keeping comment marks, quotation marks and the indentation of lists. |
| `delete-duplicate-lines` |  | Remove from the lines of the region, or of the buffer if there is no region, each that an earlier one repeats, keeping the first of each, in order. |
| `sort-lines` |  | Put the lines of the region in order, by their characters; after C-u, in the opposite order. |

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
| `kill-region` | `C-w` | Remove the region, keeping it to be yanked. With no region, remove the word before each cursor, unless the setting kill-region-dwim is false. |
| `kill-ring-save` | `M-w` | Keep a copy of the region to be yanked. |
| `yank` | `C-y` | Insert the latest kill at every cursor, replacing selections, and mark where it begins. With the setting yank-reindent true, the lines are reindented to fit the code around them. |
| `yank-reindented` |  | Insert the latest kill as yank does, and then give its lines the indentation that the syntax gives them there, so that it fits the code around it. The first line is left as it is if text comes before it on its line. |
| `reindent-yanked` |  | Give the lines of what was just yanked, from the mark to the cursor, the indentation the syntax gives them. Yank-reindented runs it after the yank. |
| `yank-from-kill-ring` |  | Choose among the kills, the latest first, and insert the one chosen at every cursor. |
| `yank-pop` | `M-y` | Replace what was just yanked with the kill before it, going round to the latest; after anything else, choose a kill to insert, as yank-from-kill-ring does. |

## Several cursors

[Several cursors](editing.md#several-cursors) explains how these work together. A click
with Alt (Option) held adds a cursor where it lands, or takes away the one there.

| Command | Keys | What it does |
|---|---|---|
| `add-cursor-above` | `C-M-p` | Add a cursor on the line above the first one, in the same column. An argument adds as many. |
| `add-cursor-below` | `C-M-n` | Add a cursor on the line below the last one, in the same column. An argument adds as many. |
| `add-cursor-on-each-line` | `C-x c l` | Put a cursor on every line of the region, in the column of the cursor. |
| `add-next-match` | `M-n` | Select the next place that has the selected text too, or with nothing selected the word at the cursor and the next place that has it. What you type then goes to all of them. Whole words are looked for when a whole word is selected, and capitals count. |
| `add-previous-match` | `M-p` | Select the place before that has the selected text too, as add-next-match does the next. |
| `select-all-matches` | `C-x c a` | Select every place in the buffer that has the selected text or, with nothing selected, the word at the cursor, as add-next-match does one at a time. |
| `select-matches-in-region` | `C-x c r` | Ask for a text and select every place in the region that has it, or in the buffer without a region. |
| `skip-match` | `M-'` | Leave the match last selected out, and select the next one in its place. |

## Rectangles

[Rectangles](killing.md#rectangles) are the columns between the mark and the cursor.

| Command | Keys | What it does |
|---|---|---|
| `clear-rectangle` | `C-x r c` | Put blanks over the columns between the mark and the cursor on every line between them. |
| `copy-rectangle-as-kill` | `C-x r M-w` | Keep the columns between the mark and the cursor of every line between them for yank-rectangle, without removing them. |
| `delete-rectangle` | `C-x r d` | Remove the columns between the mark and the cursor from every line between them, without keeping them. |
| `kill-rectangle` | `C-x r k` | Remove the columns between the mark and the cursor from every line between them, keeping them for yank-rectangle. |
| `open-rectangle` | `C-x r o` | Put blanks in the columns between the mark and the cursor on every line between them, moving what is there to the right. |
| `string-rectangle` | `C-x r t` | Put a text you type in place of the columns between the mark and the cursor on every line between them. With the two in one column, it goes in there. |
| `yank-rectangle` | `C-x r y` | Insert the rectangle killed or copied last with its corner at the cursor, a line of it on each line from there down, and mark where it begins. |

## Registers

[Registers](killing.md#registers) hold a text or a place under a character.

| Command | Keys | What it does |
|---|---|---|
| `copy-to-register` | `C-x r s` | Keep the text of the region in the register named by the key typed next. After C-u, remove it from the buffer too. |
| `insert-register` | `C-x r i` | Insert the text in the register named by the key typed next at every cursor, replacing selections, and mark where it begins. |
| `jump-to-register` | `C-x r j` | Go to the place in the register named by the key typed next, showing its buffer or opening its file again. |
| `point-to-register` | `C-x r SPC` | Keep the cursor's place in the register named by the key typed next, for jump-to-register. |
| `register-arrive` |  | Go to the place jump-to-register showed this buffer for. |
| `register-take-key` |  | Take the key that names the register a command asked for. |

## Keyboard macros

[Keyboard macros](editing.md#keyboard-macros) play again the keys you typed.

| Command | Keys | What it does |
|---|---|---|
| `call-last-kbd-macro` | `C-x e` | Play the keyboard macro recorded or played last, as many times as the argument says. Then e alone plays it again. While one is being recorded, end it first. |
| `end-kbd-macro` | `C-x )` | End the keyboard macro being recorded, for call-last-kbd-macro to play. |
| `name-last-kbd-macro` | `C-x C-k n` | Make a command, under a name you type, of the keyboard macro recorded or played last. It lasts as long as this run of Vyne; what it says is the line that keeps it in your init file. |
| `offer-kbd-macro` |  | Have e alone play the last keyboard macro again, if it is the next key. |
| `start-kbd-macro` | `C-x (` | Record the keys you type from now on as a keyboard macro, until end-kbd-macro. |

## Comments

A mode says [how its comments are written](syntax.md#comments).

| Command | Keys | What it does |
|---|---|---|
| `toggle-comment` | `C-x C-;`, `M-;` | Make the lines of the cursors, or of the region, comments, or take their comments off if all of them are. With an argument, do so for that many lines from each cursor. The setting comment-string says how a comment is written. |

## Movement

| Command | Keys | What it does |
|---|---|---|
| `forward-char` | `<right>`, `C-f` | Move every cursor forward one character. |
| `backward-char` | `<left>`, `C-b` | Move every cursor back one character. |
| `next-line` | `<down>`, `C-n`, `n` | Move every cursor down one line. |
| `previous-line` | `<up>`, `C-p`, `p` | Move every cursor up one line. |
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

## Syntax

In a buffer a grammar has parsed, [the syntax](syntax.md) says where its parts
are.

| Command | Keys | What it does |
|---|---|---|
| `contract-selection` | `C-M-=` | Take back the last expand-selection. |
| `expand-selection` | `C-=` | Grow every selection to the part of the syntax around it. In a buffer without syntax the language server is asked what is around the cursor, and the primary selection grows. |
| `fold-cycle` | `C-c @ C-M-c`, `z A` | Go through three states, one after another: every outermost part of the syntax folded away, then those inside them, one level down, folded so that the outer ones show, then everything shown. From any other state, fold every outermost part. |
| `fold-all` | `C-c @ C-M-h`, `z M` | Fold away every outermost part of the syntax, such as each function and type of the file, and every fold made by hand. |
| `fold-region` | `C-c @ C-r` | Fold away the lines of the region under its first, whatever the syntax says, or with an argument that many lines from the cursor's. The window remembers the fold: opened, toggle-fold on any of its lines closes it again, until forget-fold. |
| `forget-all-folds` | `C-c @ C-M-d`, `z E` | Forget every fold made by hand in the window, and show their lines. The text is not changed. |
| `forget-fold` | `C-c @ C-d`, `z d` | Forget the fold made by hand at the cursor, the one closed under its line or else the smallest that holds it, and show its lines. The text is not changed. |
| `grammar-installed` |  | Say that a grammar has been installed: what the task that installs one runs. |
| `imenu` | `M-g i`, `SPC c s`, `g O` | Go to a symbol of this buffer, such as a function or a heading, chosen from them all, marking where the cursor was. Each is shown within those that hold it, and its first lines beside the list. A letter and a space narrow the list to the kinds that begin with it: f for functions. With C-u, those of each kind are listed under a heading. In a buffer a language server serves, they are the server's, and the grammar's if it gives none; and what is typed is also searched for in the whole project, whose symbols are listed after them. |
| `install-grammar` |  | Fetch and compile a grammar, beside the editor, and load it. Give the name of one declared with grammar-source! or of Vyne's catalogue, which a file of its language fetches by itself, or a name, then a directory or repository address, then if wanted a revision (- for the default) and a subdirectory. |
| `next-class` | `M-g k` | Move to the start of the next class, as the buffer's grammar finds them. |
| `next-comment` | `M-g ;` | Move to the start of the next comment, as the buffer's grammar finds them. |
| `next-function` | `M-g f` | Move to the start of the next function, as the buffer's grammar finds them. |
| `next-syntax-capture` | `M-g ]` | Move to the start of the next part of a name, chosen from those the buffer's grammar captures. |
| `previous-class` | `M-g K` | Move to the start of the previous class, as the buffer's grammar finds them. |
| `previous-comment` | `M-g :` | Move to the start of the previous comment, as the buffer's grammar finds them. |
| `previous-function` | `C-M-a`, `M-g F` | Move to the start of the previous function, as the buffer's grammar finds them. |
| `previous-syntax-capture` | `M-g [` | Move to the start of the previous part of a name, chosen from those the buffer's grammar captures. |
| `select-around` | `M-s a o` | Select the whole of a part chosen from those the buffer's grammar names, at the cursor or else the next. |
| `select-around-class` | `M-s a k` | Select the whole class at the cursor, or else the next. Again selects the one around that. |
| `select-around-comment` | `M-s a ;` | Select the whole comment at the cursor, or else the next. Again selects the one around that. |
| `select-around-function` | `C-M-h`, `M-s a f` | Select the whole function at the cursor, or else the next. Again selects the one around that. |
| `select-inner` | `M-s i o` | Select what is within a part chosen from those the buffer's grammar names, at the cursor or else the next. |
| `select-inner-class` | `M-s i k` | Select what is within the class at the cursor, or else the next. Again selects the one around that. |
| `select-inner-comment` | `M-s i ;` | Select what is within the comment at the cursor, or else the next. Again selects the one around that. |
| `select-inner-function` | `M-s i f` | Select what is within the function at the cursor, or else the next. Again selects the one around that. |
| `toggle-fold` | `C-c @ C-c`, `z a` | Show what is folded under the cursor's line, or else fold away the part of the syntax or the fold made by hand that starts on it, or the smallest that holds it, such as a function. In a buffer without syntax the language server says what the parts are, and without one the lines indented under another are the parts. |
| `unfold-all` | `C-c @ C-M-s`, `z R` | Show every line the window has folded away of the buffer. |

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
| `%reload-step` |  | Reload the buffer shown, then show the next one reload-all-views has left, or the one it began in. |
| `reload-view` |  | Read this buffer again: run the reload command of its major mode, such as the directory listing's, or else read its file again. A file with unsaved changes is left as it is; revert-buffer asks before discarding them. |
| `save-buffer` | `C-x C-s`, `SPC f s` | Save the buffer to its file. |
| `save-buffer-anyway` | `C-x M-s` | Save the buffer to its file even if the file has changed on disk. |
| `save-some-buffers` | `C-x s`, `SPC f S` | Save buffers that have files and unsaved changes, asking about each. |
| `recover-this-file` | `C-x M-r` | Put back the unsaved changes an earlier run of the server kept for this file. |
| `discard-recovery-data` | `C-x M-k` | Remove the unsaved changes an earlier run of the server kept for this file. |
| `write-file` | `C-x C-w`, `SPC f w` | Write the buffer to another file, which it visits from then on. |
| `revert-buffer` | `C-x x g` | Read the buffer's file again, in place of its text. With unsaved changes it asks first, unless given an argument. Undo brings back what there was. |
| `reload-all-views` | `C-x x G` | Read every buffer again, as reload-view does, without asking: a file with unsaved changes is left as it is, and counted. The window shows each view in turn, then comes back. |

[Writing to another file](write-file.md) explains `write-file`.

### Other machines

[Files on other machines](remote.md) says how `ssh:user@host` and `remote:NAME` connect.

| Command | Keys | What it does |
|---|---|---|
| `remote-connect` |  | Connect to a machine and show its home there: ssh:user@host, with :port when it is not 22, or remote:NAME for a host kept; a bare host is taken as ssh:host. A login that wants a key file asks for it, and keeps it. |
| `remote-hosts-close` | `C-g` | Close the remote hosts panel; what is saved stays. |
| `remote-hosts-connect` | `C-c C-c` | Keep the host of the form and connect to it, from the remote hosts panel. |
| `remote-hosts-edit` |  | Show the machines kept for remote:NAME, to add, change and remove them: each has a name, ssh or tailscale ssh, the host, the user, the port and a key file. |
| `remote-hosts-mode` |  | Keep the machines remote:NAME reaches: TAB moves between the hosts, the fields and the actions, RET presses one. |
| `remote-hosts-remove` | `C-c C-d` | Remove the host of the form from the remote hosts panel. |
| `remote-hosts-save` | `C-c C-s` | Keep the host of the form in the remote hosts panel. |
| `remote-key-ask` |  | Ask for the key file of a machine whose ssh login was refused for want of one, keep its path for that machine, and open again what was being opened. Vyne runs it when a login is refused so. |

### Local history

[Local history](local-history.md) keeps a copy of a file at each save.

| Command | Keys | What it does |
|---|---|---|
| `local-history` | `C-x v H` | Show the copies local history kept of this file, one at each save and newest first, with the time and the change in size. n and p move, RET shows a copy, d shows how it differs from the buffer, r puts it back in the buffer after asking, which one undo takes away, and q leaves. |
| `local-history-apply` |  | Replace the text of this buffer with the copy local-history-restore asked for. |
| `local-history-diff` | `d` | Show how the copy the cursor is on differs from the buffer of the file now: lines the buffer has that the copy has not are added, the others removed. |
| `local-history-mode` |  | Browse the copies local history kept of a file, newest first: n and p move, RET shows the copy, d shows how it differs from the buffer, r puts it back in the buffer after asking, and q leaves. |
| `local-history-next` | `n` | Move to the next copy in the list, an older one. |
| `local-history-previous` | `p` | Move to the previous copy in the list, a newer one. |
| `local-history-project` |  | List the files of this project saved lately, newest save first, with how many copies each has; RET shows a file's copies. |
| `local-history-restore` | `r` | Put the copy the cursor is on back into the buffer of the file, after asking. It is one edit, which undo takes away; nothing is saved. |
| `local-history-show` | `RET` | Show the copy the cursor is on, or in the list of files, the copies of the file. |
| `local-history-view-mode` |  | A copy of a file, or how it differs from the buffer. q leaves. |

## Directories

[Directory listings](dired.md) have keys of their own, which apply only in them.

| Command | Keys | What it does |
|---|---|---|
| `dired` | `C-x d`, `SPC f d` | Show a directory as lines of text, to open, mark, delete, copy and rename its files. |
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
| `explorer` | `C-x C-j`, `SPC e` | Show a folder as a tree in a panel at the side, with the file you are on in it: the project's folder, or the file's own outside a project. |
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
| `explorer-next` | `j`, `n` | Move the cursor to the next row of the explorer. |
| `explorer-previous` | `k`, `p` | Move the cursor to the row before it in the explorer. |

## The Board

See [the Board](board.md). Keys without `C-c` work only in its buffers; `?` in one shows them
as a menu.

| Command | Keys | Does |
|---|---|---|
| `board-agent-adopt` | `a` | Adopt the orphaned agent at the cursor onto a node of its own. |
| `board-agent-dismiss` | `x` | Take an ended agent out of the list. |
| `board-agent-goto` | `g` | Open the goal of the agent at the cursor, on its node. |
| `board-agent-message` | `m` | Message the agent at the cursor. |
| `board-agent-open` |  | Open the terminal of the agent at the cursor. |
| `board-agent-pause` | `p` | Pause the agent at the cursor, or resume it. |
| `board-agent-peek` | `SPC` | Show the last rows of the screen of the agent at the cursor. |
| `board-agent-restart` | `r` | Start the agent at the cursor again. |
| `board-agent-stop` | `K` | Stop the agent at the cursor, or kill an orphan, after asking. |
| `board-agents` | `C-c b a`, `a` | Show every agent the board started, live or ended, and any orphaned host, with keys to open, peek, message, pause, stop, restart, dismiss and adopt them. With C-u, in another window. |
| `board-agents-menu` | `?` | Show every key of the agents' screen as a menu. |
| `board-agents-mode` |  | The board's agents: j and k move, RET opens its terminal, SPC peeks, m messages, p pauses or resumes, g goes to its node, K stops (asking), r restarts, x dismisses an ended one, a adopts an orphan; ? shows them as a menu. |
| `board-agents-next` | `j` | Move to the next agent. |
| `board-agents-previous` | `k` | Move to the agent before. |
| `board-agents-run-on` |  | Choose the machine the goals' workers run on, such as ssh:devbox, or local for this one, and the folder there that holds the projects (empty for the home folder). |
| `board-chat` | `c` | Open the chat with the goal's master large, in a buffer of its own; from there, go back to the goal. |
| `board-chat-down` | `j` | Scroll the chat down a line. |
| `board-chat-leave` | `ESC` | Leave the chat's field, keeping what is typed: the screen's keys work again. |
| `board-chat-menu` | `?` | Show every key of the large chat as a menu. |
| `board-chat-mode` |  | The chat with a goal's master: what it says, what you said to it, and the goal's major actions, with a summary on top. It opens ready to type: RET sends to the master, and ESC or TAB leaves the field for the keys: i types again, j and k scroll a line, PageUp and PageDown a page, G goes to the newest and follows it, o opens the master's terminal, c goes back to the goal, g refreshes, ? shows them as a menu. The master's text comes when each of its messages is finished; the goal's timeline has every step. |
| `board-chat-newest` | `G` | Go to the newest text of the chat, and follow it. |
| `board-chat-page-down` | `<next>`, `C-v` | Scroll the chat down a page. |
| `board-chat-page-up` | `<prior>`, `M-v` | Scroll the chat up a page: it stays there while text is added, until G. |
| `board-chat-type` | `i` | Type to the goal's master in its chat: RET sends, ESC or TAB leaves the field. |
| `board-chat-up` | `k` | Scroll the chat up a line. |
| `board-dock-board` |  | Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does. |
| `board-dock-deliverables` |  | Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does. |
| `board-dock-knowledge` |  | Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does. |
| `board-dock-needs-you` |  | Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does. |
| `board-dock-settings` |  | Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does. |
| `board-goal` | `C-c b g` | Open a goal by name: its master and timeline, its graph and its swarm of workers. With C-u, in another window. Before the goals are read, it shows the list of them. |
| `board-goal-accept` | `a` | Accept the node in focus: its work is merged into the goal's branch. |
| `board-goal-add-edge` | `=` | Make the node in focus need another node. |
| `board-goal-add-node` | `+` | Add a node to the goal, after the node in focus. |
| `board-goal-answer` | `y` | Answer the question a worker asked: the node in focus's, else the first one asked. The worker is told, and runs on. |
| `board-goal-approve` | `A` | Approve the plan the goal's master proposed. |
| `board-goal-click` |  | Go to where the agent of a clicked row works: its node in the graph (its detail with the graph hidden), or the master's card. |
| `board-goal-detail` | `RET` | Show the node in focus, or with the master in focus (TAB) the whole timeline. |
| `board-goal-down` | `j` | Go to the next node of the layer. |
| `board-goal-edit` | `e` | Change the title of the node in focus, then whether you or the master accepts it. |
| `board-goal-fix` | `F` | Ask the master to fix the merge conflict of the node in focus. |
| `board-goal-hold` | `H` | Hold the goal's master, or let it go: while it is held its workers go on and nothing new starts. |
| `board-goal-left` | `h` | Go to a node the node in focus needs. |
| `board-goal-menu` | `?` | Show every key of the goal's screen as a menu: a key runs its action on the node in focus, and what cannot be done to it says why. |
| `board-goal-message` | `m` | Message the worker of the node in focus, or the master if none runs. |
| `board-goal-message-master` | `M` | Message the goal's master. |
| `board-goal-mode` |  | A goal: ? shows every key as a menu, with what cannot be done to the node in focus said. The header names what needs you and its keys; n goes to the next, y answers a worker's question. TAB gives the keys to the graph, the master's timeline or the agents' overview in turn: in the graph h and l follow edges, j and k move in a layer, RET shows the node; in the timeline j and k scroll it and RET goes to its top entry's node; in the agents j and k choose one (the focus goes to its node) and RET goes to its node, o opens its terminal, m messages it. The chat under the graph is with the master: i types to it (RET sends, ESC or TAB leaves the field), PageUp and PageDown scroll it, G goes to its newest, c opens it large. T t, T g and T a show or hide the timeline, the graph, and the agents with the chat, for every goal. t shows the whole timeline, m messages its worker (or the master), M the master, a accepts, b sends back, w marks the node to wait for your review (or lets the master accept it) and W every node, r retries, p pauses or resumes, o opens the agent's terminal, SPC peeks, K stops (asking), P asks the master to re-plan the node, F asks it to fix a conflict, e edits its title and who accepts it, + adds a node, = and - add and remove an edge, D removes the node (asking), v the outline, A approves the plan, H holds the master, R replaces it, C c turns Claude Code's Remote Control of it on or off (C y copies its link, C o opens it, C s shows it in full), g refreshes. |
| `board-goal-next-need` | `n` | Go to the next thing that needs you, which the header names with its keys. |
| `board-goal-open-at` |  | Open the goal whose row the cursor is on in the list of goals. |
| `board-goal-outline` | `v` | Switch the goal between its graph and an outline of its nodes. |
| `board-goal-pause` | `p` | Pause the worker of the node in focus, or resume it. |
| `board-goal-peek` | `SPC` | Show the last rows of the screen of the worker of the node in focus. |
| `board-goal-region` | `TAB` | Give the keys to the next panel shown: the graph, the master's timeline (j and k scroll it, RET goes to its top entry's node) or the agents (j and k choose one, RET goes to its node). |
| `board-goal-remote` | `C c` | Turn Claude Code's Remote Control of the goal's master on, so that you can go on with it at claude.ai or in the mobile app, under your own account; or, when it is on, open its panel in the master's terminal, where Disconnect this session turns it off. |
| `board-goal-remote-copy` | `C y` | Copy the link of the master's Remote Control. Whoever opens it needs your claude.ai account. |
| `board-goal-remote-open` | `C o` | Open the master's Remote Control at claude.ai, in Vyne's browser or the system's. |
| `board-goal-remote-show` | `C s` | Show the link of the master's Remote Control in full, or why it could not be turned on. |
| `board-goal-remove` | `D` | Remove the node in focus from the goal, after asking: its worker is stopped, and nodes that waited on it no longer do. Its branch and worktree are kept. A done node stays, as its work is merged. |
| `board-goal-remove-edge` | `-` | Take a node out of what the node in focus needs. |
| `board-goal-replace` | `R` | Start the goal's master again, a new run in place of the old. |
| `board-goal-replan` | `P` | Ask the master to plan the node in focus again. |
| `board-goal-retry` | `r` | Retry the node in focus. |
| `board-goal-review` | `w` | Mark the node in focus, or of the proposed plan, for your review: once it is done it waits for you, and what needs it does not start before. On a marked node, let the master accept it. |
| `board-goal-review-all` | `W` | Mark every unfinished node of the goal for your review, and those it gets later; or, when they are, let the master accept them, after asking. |
| `board-goal-right` | `l` | Go to a node that needs the node in focus. |
| `board-goal-send-back` | `b` | Send the node in focus back to its worker, with a note. |
| `board-goal-stop` | `K` | Stop the worker of the node in focus, after asking. |
| `board-goal-terminal` | `o` | Open the terminal of the worker of the node in focus, or the master's. |
| `board-goal-timeline` | `t` | Show the goal's whole timeline, each event in full. |
| `board-goal-toggle-agents` | `T a` | Show or hide the agents' overview, on every goal. |
| `board-goal-toggle-graph` | `T g` | Show or hide the graph, on every goal. |
| `board-goal-toggle-timeline` | `T t` | Show or hide the master's card and its timeline, on every goal. |
| `board-goal-up` | `k` | Go to the node before in the layer. |
| `board-goals` | `C-c b t` | Show the board's goals in a buffer: each with its status, its nodes and what needs you. With C-u, in another window. |
| `board-goals-approve` | `A` | Approve the plan the master of the goal at the cursor proposed: its nodes are made and the swarm starts. |
| `board-goals-drop` | `D` | Drop the goal at the cursor, after asking: it and its context go; its branches are kept. |
| `board-goals-menu` | `?` | Show every key of the list of goals as a menu. |
| `board-goals-mode` |  | The board's goals: j and k move, RET opens the goal, n a new goal, A approves a proposed plan, R starts the master of a waiting goal, D drops a goal, W lists the worktrees left behind, a the agents, g refreshes; ? shows them as a menu. |
| `board-goals-next` | `j` | Move to the next goal. |
| `board-goals-previous` | `k` | Move to the goal before. |
| `board-goals-start` | `R` | Start the master of the goal at the cursor, which plans it: for a goal that waits for one. |
| `board-master-agent` |  | Choose the agent a new goal's master is, unless the New goal form picks another. |
| `board-message-master` | `C-c b m` | Message the master of the goal whose buffer you are in, or of a goal you choose. |
| `board-new-goal` | `C-c b n`, `n` | Start a goal: a form for its title, description, context and master agent; C-c C-c makes it and starts its master. The region of the buffer you came from is offered as context. With C-u, in another window. |
| `board-new-goal-agent` | `C-c p`, `p` | Choose the next agent to be the new goal's master. |
| `board-new-goal-branch` | `C-c r` | Choose in the minibuffer the branch the new goal starts from, among all the project's branches, the one chosen now first. |
| `board-new-goal-cancel` | `C-c C-k` | Leave the new goal unmade. |
| `board-new-goal-create` | `C-c C-c` | Make the goal of the form and start its master, which plans it. |
| `board-new-goal-file` | `C-c f`, `f` | Add a file to the new goal's context. |
| `board-new-goal-image` |  | Add a pasted picture to the new goal's context: paste one (Cmd-V in the window) while the form is shown. |
| `board-new-goal-link` | `C-c l`, `l` | Add a link to the new goal's context. |
| `board-new-goal-mode` |  | A new goal: TAB and M-TAB move between the fields; C-c f, C-c s, C-c l and C-c n add a file, the region you came from, a link and a note; C-c r, or RET on START FROM, chooses in the minibuffer the branch it starts from; C-c p chooses the master; C-c w chooses whether every node waits for your review; C-c C-c makes it, C-c C-k leaves it. In the context list, f s l n p w and x (remove) work without C-c. |
| `board-new-goal-note` | `C-c n`, `n` | Add a note to the new goal's context. |
| `board-new-goal-remove` | `x` | Take the context item at the cursor out of the new goal. |
| `board-new-goal-review` | `C-c w`, `w` | Choose whether every node of the new goal waits for your review, or only those marked for it. |
| `board-new-goal-selection` | `C-c s`, `s` | Add the region of the buffer you came from to the new goal's context. |
| `board-notifications` |  | Turn the board's desktop notifications on or off: one when an agent needs you, and one when a goal is done. They never take the keyboard. |
| `board-open` | `C-c v` | Show the board's goals, the same as running vyne board: C-c b t does too. |
| `board-open-link` |  | Open what a vyne://board link or vyne board asked for: a goal by its project and name, or the list of goals. |
| `board-refresh` | `g` | Read the board again; in a goal, the focus goes to what needs you if the node in focus needs nothing. |
| `board-remote-control` |  | Start every new goal's master with Claude Code's Remote Control, or not (as it is until you choose): its session is then at claude.ai and in the mobile app, under your account. C c on a goal's screen turns it on or off for one. |
| `board-who-accepts` |  | Choose who accepts the finished nodes that are not marked for your review: the master (as it is until you choose), the master but for nodes that touch paths you name, or you. A marked node (w on a goal's screen) waits for you whatever you choose. |
| `board-worktrees` | `W` | List the worktrees the board left behind, of goals dropped or completed and of nodes done or removed, in every project: what each holds, and keys to remove them. With C-u, in another window. |
| `board-worktrees-choose` | `m` | Choose the worktree at the cursor to be removed, or leave it out again. |
| `board-worktrees-choose-clean` | `a` | Choose every clean worktree, its commits merged too, or none if they are chosen. |
| `board-worktrees-menu` | `?` | Show every key of the worktrees left behind as a menu. |
| `board-worktrees-mode` |  | The worktrees the board left behind: j and k move, m or RET chooses one, a every clean one, x removes the chosen (asking), or the one at the cursor, g refreshes; ? shows them as a menu. |
| `board-worktrees-next` | `j` | Move to the next worktree. |
| `board-worktrees-previous` | `k` | Move to the worktree before. |
| `board-worktrees-refresh` | `g` | Read the worktrees left behind again. |
| `board-worktrees-remove` | `x` | Remove the chosen worktrees, or the one at the cursor if none is chosen, after asking. Their branches are kept, and so is one with uncommitted changes. |
| `%board-accept-paths` |  | Keep the paths typed, and let the master accept the other nodes. |
| `%board-acted` |  | Say what the board did for a key, or why it did not, and refresh the board's buffers. |
| `%board-agent-kill-chosen` |  | Kill the orphan if the user said so. |
| `%board-agents-read` |  | Show the agents as the task that asked the board read them. |
| `%board-approve-read` |  | Approve the plan of the goal just read, if one is proposed. |
| `%board-chat-read` |  | Show the chat with a goal's master as the task that asked the board read it. |
| `%board-chat-sent` |  | Say whether the board took what was typed to a goal's master. |
| `%board-detail-read` |  | Show a node's detail as the task read it. |
| `%board-goal-dropped` |  | Say what dropping the goal stopped and removed, close its buffer, and refresh the board. |
| `%board-goal-edit-accepts` |  | Change the node to the title typed and who accepts it chosen. |
| `%board-goal-read` |  | Show a goal as the task that asked the board read it. |
| `%board-goal-remote-done` |  | Say how Remote Control went, and show the panel that turns it off. |
| `%board-goal-remove-chosen` |  | Remove the node if the user said so. |
| `%board-goal-removed` |  | Say the node is removed, put the focus on the one beside it, and refresh the board. |
| `%board-goal-review-none` |  | Take the mark off every node if the user said so. |
| `%board-goals-drop-chosen` |  | Drop the goal if the user said so. |
| `%board-goals-read` |  | Show the goals as the task that asked the board read them. |
| `%board-message-send` |  | Send the message typed to the agent it was asked for. |
| `%board-new-goal-branches` |  | Fill the New goal form's branches in. |
| `%board-new-goal-made` |  | Say whether the goal the form asked for was made and its master started, and show it. |
| `%board-new-goal-master` |  | Choose the master agent of the settings in the New goal form. |
| `%board-peek-read` |  | Show a run's screen as the task read it. |
| `%board-run-on-host` |  | Keep the host typed and ask for the folder there. |
| `%board-run-on-root` |  | Set where the goals' workers run. |
| `%board-stop-chosen` |  | Stop the run if the user said so. |
| `%board-worktrees-read` |  | Show the worktrees left behind as the task that asked the board read them. |
| `%board-worktrees-remove-chosen` |  | Remove the worktrees if the user said so. |
| `%board-worktrees-removed` |  | Say how many worktrees were removed, and name those kept and why. |
| `%board-worktrees-show` |  | Show in full the worktree the cursor moved to. |

## Start screen

See [the start screen](start-screen.md). The digit keys and `q` work only in it.

| Command | Keys | Does |
|---|---|---|
| `agent-run-open` | `C-c a g` | Open the terminal of one of the board's running agents, a goal's master or a worker: what it shows is replayed, and keys go to it. Leaving or killing the buffer leaves the agent running; C-] k stops it, after asking. |
| `agent-run-open-chosen` |  | Open the terminal of the agent run the user chose. |
| `agent-run-open-read` |  | Offer the board's running agents to open, as the task that asks the board read them. |
| `agent-run-stop` |  | Stop the board agent whose terminal this is, after asking, as C-] k in it does: it is asked to quit, and its worktree is kept. |
| `agent-run-stop-chosen` |  | Stop the agent if the user said so. |
| `start-screen` | `C-c s` | Show the start screen: Open Board, the files and projects to open, an agent to start, and the projects most recently used, each of which opens as a project or as its board. |
| `start-screen-close` | `q` | Close the start screen. |
| `start-mode` |  | Show this buffer as the start screen. |
| `start-screen-at-start` |  | Show the start screen, if the setting start-screen is on and nothing is being edited. The window and the terminal run it when they are started with no file. |
| `start-activate` |  | Do what the button or the link of the start screen under the cursor says: restore the last session, open the Board window, ask for a file or a project, start an agent, or open a recent project or its board. |
| `start-project-1` | `1` | Open recent project number 1 of the start screen. |
| `start-project-2` | `2` | Open recent project number 2 of the start screen. |
| `start-project-3` | `3` | Open recent project number 3 of the start screen. |
| `start-project-4` | `4` | Open recent project number 4 of the start screen. |
| `start-project-5` | `5` | Open recent project number 5 of the start screen. |
| `start-project-6` | `6` | Open recent project number 6 of the start screen. |
| `start-project-7` | `7` | Open recent project number 7 of the start screen. |
| `start-project-8` | `8` | Open recent project number 8 of the start screen. |
| `start-project-9` | `9` | Open recent project number 9 of the start screen. |
| `start-board-1` | `b 1` | Open the board of recent project number 1 of the start screen. |
| `start-board-2` | `b 2` | Open the board of recent project number 2 of the start screen. |
| `start-board-3` | `b 3` | Open the board of recent project number 3 of the start screen. |
| `start-board-4` | `b 4` | Open the board of recent project number 4 of the start screen. |
| `start-board-5` | `b 5` | Open the board of recent project number 5 of the start screen. |
| `start-board-6` | `b 6` | Open the board of recent project number 6 of the start screen. |
| `start-board-7` | `b 7` | Open the board of recent project number 7 of the start screen. |
| `start-board-8` | `b 8` | Open the board of recent project number 8 of the start screen. |
| `start-board-9` | `b 9` | Open the board of recent project number 9 of the start screen. |

## Bookmarks

See [bookmarks](bookmarks.md). The keys of the `bookmark-list-…` commands work in the
list that `C-x r l` shows.

| Command | Keys | Does |
|---|---|---|
| `bookmark-delete` |  | Take away a bookmark. |
| `bookmark-jump` | `C-x r b` | Go to the place of a bookmark. |
| `bookmark-list` | `C-x r l` | Show the bookmarks in a buffer, to go to one, rename it or take it away. |
| `bookmark-list-delete-flagged` | `x` | Take away the bookmarks flagged in the list. |
| `bookmark-list-flag` | `d` | Flag the bookmark on this line of the list to be taken away. |
| `bookmark-list-mode` |  | Show this buffer as a list of bookmarks. |
| `bookmark-list-open` | `RET`, `f` | Go to the place of the bookmark on this line of the list. |
| `bookmark-list-open-other-window` | `o` | Show the place of the bookmark on this line in another window. |
| `bookmark-list-refresh` | `g` | Read the list of bookmarks again. |
| `bookmark-list-rename` | `r` | Give the bookmark on this line of the list another name. |
| `bookmark-list-unflag` | `u` | Take away the flag of the bookmark on this line of the list. |
| `bookmark-rename` |  | Give a bookmark another name. |
| `bookmark-set` | `C-x r m` | Keep the cursor's place in this file or directory listing under a name, the file's own unless you type another, to come back to in this run of Vyne or a later one. |

## Projects

[Projects](projects.md) explains which files a project holds.

| Command | Keys | What it does |
|---|---|---|
| `project-find-file` | `C-x p f`, `SPC SPC`, `SPC p f` | Open a file of the current project, chosen from all that its .gitignore files do not leave out. |
| `project-find-matching-file` | `C-x p m` | Open this buffer's file as it is in another worktree of its repository or another known project, chosen from those that have it: its path from the root, at the same line if the file has it. |
| `project-find-dir` | `C-x p d`, `SPC p d` | List a directory chosen from those of the current project. |
| `project-switch-buffer` | `C-x p b`, `SPC p b` | Show a buffer chosen from those of the current project. |
| `project-dired` | `C-x p D` | List the root of the current project. |
| `project-kill-buffers` | `C-x p k` | Close every buffer of the current project but those with unsaved changes, once you agree. |
| `project-switch-project` | `C-x p p`, `SPC p p` | Choose a project that is known, or give the path of another, and then what to do in it, in the project's own workspace, made the first time; ssh:user@host or remote:NAME opens the home on that machine, in a workspace of that machine's. |
| `project-add` | `C-x p a` | Make a directory a project, even one with no version control or marker in it, and keep it among those known. |
| `project-forget-project` |  | Take a project out of those known, and trust its settings file no longer. |
| `project-reload-settings` |  | Read the current project's .vyne-settings file again, asking before applying one you have not agreed to. |
| `project-revoke-trust` |  | Stop trusting the current project to run what it configures, so that the next time asks again. |
| `project-find-regexp` |  | Search the files of the current project, once the search of projects is there. |
| `project-results-abort` | `C-c C-k` | Give up the changes to the results and read them again. |
| `project-results-applied` |  | Say what a replacement in the results made, and show the results as they are now. |
| `project-results-confirm` |  | Make what was shown, or leave it. |
| `project-results-edit` | `C-x C-q`, `e` | Change the lines of the results where they are, including with several cursors; C-c C-c then asks to make the changes in the files. |
| `project-results-edit-mode` |  | Change lines of the results, to be made in the files. |
| `project-results-finish` | `C-c C-c`, `C-x C-s` | Show what the changes to the results would do to the files, and ask before making them. |
| `project-results-hits` |  | Take in what a project search found, for the results buffer it fills. |
| `project-results-mode` |  | Read the matches of a project search, each file's under its name. |
| `project-results-next` | `n` | Move to the next match. |
| `project-results-open` | `RET` | Go to the file and line of this line of the results. |
| `project-results-open-other-window` | `o` | Show the file and line of this line of the results in another window. |
| `project-results-planned` |  | Show what a planned replacement of the results would do, and ask. |
| `project-results-previous` | `p` | Move to the previous match. |
| `project-results-refresh` | `g` | Search again, for what the files hold now. |
| `project-results-replace` | `r` | Replace the matches in the results with a text, in all of them, this file's, this match or one by one with a question each. You see what would change and answer before anything is. |
| `project-results-replace-in` |  | Replace in what was chosen. |
| `project-results-undo` | `u` | Undo the last replacement or edit made from the results, in every file at once. |
| `project-results-undone` |  | Show the results as they are after an undo. |
| `project-results-widen` | `w` | Show two more lines either side of each match. |
| `project-run-command` | `C-x p !` | Run a command line, by the compile-shell, in the root of the current project, with its output shown as a compilation's: M-x recompile runs it again. |
| `project-search` | `C-x p g`, `M-s g` | Search the files of the project for a text, listing the matches as you type. Begin with re: for a regular expression, and add ` -- *.rs !*.md` for files to search and leave out. RET goes to a match, C-o shows it beside the prompt and C-c e makes the matches a results buffer. |
| `project-search-export` | `C-c e` | Close the project search prompt and make what you typed a results buffer that can be edited, read again and replaced in. |
| `project-search-open` |  | Go to the match chosen in the project search prompt. |
| `project-search-preview` | `C-o` | Show the selected match of the project search beside the prompt, which stays open. C-n and C-p then choose another. |
| `project-shell` | `C-x p s` | Start a terminal in the root of the current project. |
| `project-vc-dir` | `C-x p v` | Show the version control status of the current project, once Vyne has it. |

## Version control

[Version control](vc.md) shows a repository's changes.

| Command | Keys | What it does |
|---|---|---|
| `vc-askpass-answered` |  | Hand the secret that was typed to Git or ssh, and ask the next question if there is one. |
| `vc-askpass-start` |  | Ask the user for the secret that `vyne askpass` asked for. |
| `vc-bisect` | `C-x v b` | Show the bisect going on in this repository: what is left to try, and the commits of the range with what is known of each. |
| `vc-bisect-bad` | `b` | Mark the commit checked out bad: it has the fault. In the log, the commit at point. |
| `vc-bisect-confirm` |  | Reset the bisect once the answer is yes. |
| `vc-bisect-done` |  | Draw the bisect a task has read, in its buffer. |
| `vc-bisect-good` | `g` | Mark the commit checked out good: it does not have the fault. In the log, the commit at point. |
| `vc-bisect-log` | `l` | Show the log of the repository. |
| `vc-bisect-menu` | `?`, `B` | Find the commit that broke something: mark commits good and bad and Git narrows the range. |
| `vc-bisect-mode` |  | Read the bisect going on and mark the commit checked out: g good, b bad, s skip, r runs a command at each step, x resets, l shows the log and RET shows the commit at point. |
| `vc-bisect-next` | `<down>`, `C-n`, `n` | Move to the next commit of the range. |
| `vc-bisect-previous` | `<up>`, `C-p`, `p` | Move to the previous commit of the range. |
| `vc-bisect-ref` |  | Mark the commit that was typed. |
| `vc-bisect-refresh` | `G` | Read the bisect again. |
| `vc-bisect-reset` | `x` | End the bisect and go back to where it was started, asking first if that moves off the commit checked out. |
| `vc-bisect-run` | `r` | Ask for a command and have Git run it at each step (git bisect run): it ends 0 for a good commit, 125 to skip one and 1 to 127 for a bad one. The command is yours: Vyne runs it as typed, in the repository, by the shell. |
| `vc-bisect-run-go` |  | Run the command that was typed at each step of the bisect. |
| `vc-bisect-show` | `RET` | Show the commit on this line, as the log does. |
| `vc-bisect-skip` | `s` | Skip the commit checked out: it cannot be tried. |
| `vc-bisect-start` | `C-x v B` | Open the bisect menu from any buffer of a repository: mark a commit bad or good to start finding the commit that broke something. |
| `vc-blame` | `C-x v g` | Show who last changed each line of this file: the commit, author and age in the margin, and under the cursor's line what the commit was. Lines changed in the buffer and not committed say so. RET shows the commit, b blames the line before it, and q leaves blame. |
| `vc-blame-before` | `b` | Blame the file as it was before the commit of the line at point, in a buffer of its own: another b goes further back, and B comes back. |
| `vc-blame-copy` | `c` | Copy the full hash of the commit of the line at point. |
| `vc-blame-done` |  | Draw the blame a task has read, in the buffer that asked. |
| `vc-blame-leave` | `q` | Leave blame: the margins go, and the older versions b opened with them. |
| `vc-blame-mode` |  | Each line of the file has the commit, author and age of its last change in the margin. RET shows the commit, p opens its pull request, b blames the line before it and B goes back to the newest, n and N move between authors, c copies the hash and q leaves blame. |
| `vc-blame-newest` | `B` | Go back to the file blamed as it is, closing the older versions that b opened. |
| `vc-blame-next-author` | `n` | Move to the next run of lines by an author other than this line's. |
| `vc-blame-previous-author` | `N` | Move to the previous run of lines by an author other than this line's. |
| `vc-blame-pull` | `p` | Open the pull request the commit of the line at point names in its subject, as a review. Nothing is asked of the forge until it opens. |
| `vc-blame-show` | `RET` | Show the commit of the line at point, as the log does. |
| `vc-branch-activate` |  | Check out the branch of the row that was chosen; a remote branch gets a local one that follows it. |
| `vc-branch-checkout` | `o` | Check out a branch: the one at point, or one that is asked for. |
| `vc-branch-create` | `c` | Make a branch and check it out. |
| `vc-branch-delete` | `k` | Delete the branch at point, after asking; a second question comes if it has commits no other branch has. |
| `vc-branch-force-delete` | `D` | Delete the branch at point even if it has commits no other branch has, after asking in plain words that they may be lost. |
| `vc-branch-log` | `l` | Show the log of the branch at point. |
| `vc-branch-menu` | `b` | Check out, create, rename and delete branches. |
| `vc-branch-rename` | `m` | Rename the branch at point. |
| `vc-branch-reset` | `x` | Move the branch at point to a commit, or reset it if it is checked out. |
| `vc-branch-spin-off` |  | Make a new branch of the commits this branch has beyond its upstream, check it out and put this branch back at its upstream. |
| `vc-branch-upstream` | `u` | Set the upstream of the branch at point. |
| `vc-branches` |  | Show the branches of the repository as a table: the upstream of each, how far ahead and behind it is, its last commit and when. RET checks one out. |
| `vc-branches-done` |  | Show the branches a task has read, in the branch list that asked. |
| `vc-branches-filter` | `/` | Show only the branches with the text that is typed in a cell. |
| `vc-branches-filtered` |  | Filter the branch list by the text typed. |
| `vc-branches-mode` |  | Read the branches of a repository. RET checks one out, and k, m, u and l delete it, rename it, set its upstream and show its log; b opens the branch menu. |
| `vc-branches-refresh` | `g` | Read the branches again. |
| `vc-cf-abort` | `A` | Abort the rebase or merge, after asking. |
| `vc-cf-acted` |  | Say what was done to a conflict, draw the files left, and offer to continue once none is. |
| `vc-cf-confirm` |  | Settle the conflict the buffer asked about, once the answer is yes. |
| `vc-cf-continue` | `C-c C-c` | Continue the rebase or merge, once no file is in conflict. |
| `vc-cf-diff` | `d` | Show what the side that has the file changed from the common ancestor. |
| `vc-cf-diffed` |  | Show the diff of a conflict's side once a task has made it. |
| `vc-cf-edit` | `e` | Keep the side that has the file, stage it and open it to edit. |
| `vc-cf-next` | `n` | Go to the next conflict. |
| `vc-cf-open` | `RET` | Open the conflict at point: in the merge editor if it is a conflict of text, else the file. |
| `vc-cf-ours` | `o` | Take ours for the conflict at point: keep our file, or delete it if we have none. |
| `vc-cf-previous` | `p` | Go to the previous conflict. |
| `vc-cf-read` |  | Draw the conflicts buffer once a task has read the files in conflict. |
| `vc-cf-refresh` | `g` | Read the files in conflict again. |
| `vc-cf-theirs` | `t` | Take theirs for the conflict at point: take their file, or delete it if they have none. |
| `vc-checks-browse` | `o` | Open the page of the check at point on its forge. |
| `vc-checks-done` |  | Show the log a task has read, under the checks that asked. |
| `vc-checks-log-mode` |  | Read the log of a check, errors first. RET on an error shows it in the diff, n and p go between errors and l shows the whole log. |
| `vc-checks-mode` |  | Read a pull request's checks, and the log of one of them, errors first. |
| `vc-checks-next` | `n` | Go to the next error of the log, going round at the end. |
| `vc-checks-open` | `RET` | Read the log of the check at point, or show the error at point in the diff. |
| `vc-checks-previous` | `p` | Go to the previous error of the log, going round at the start. |
| `vc-checks-rerun` | `R` | Ask the forge to run the failed checks again, once the answer is yes: GitHub re-runs the failed jobs of their Actions runs and GitLab retries each job; Forgejo and Gitea have no way to. no or C-g leaves them. |
| `vc-checks-rerun-confirm` |  | Run the failed checks again, once the answer is yes. |
| `vc-checks-rerun-done` |  | Say what the forge answered to running checks again. |
| `vc-checks-whole-log` | `l` | Show the whole of the log that is shown, or only its end. |
| `vc-commit-cancel` | `C-c C-k` | Leave writing a commit, keeping the text for the next commit. |
| `vc-commit-earlier` | `M-p` | Put the message of an earlier commit in place of the one written, going one commit further back each time. |
| `vc-commit-ended` |  | Look at how a commit ended: if it did, the message is closed and the status read again, and if not, its output is shown and the message kept. |
| `vc-commit-finish` | `C-c C-c` | Commit with the message of this buffer. Lines that start with # are left out. |
| `vc-commit-hooks` |  | Take the answer to whether this repository's hooks run when it is committed to: y, n (and keep them off) or v to see them. |
| `vc-commit-menu` | `c` | Make a commit from the status buffer. |
| `vc-commit-mode` |  | Write a commit message. C-c C-c commits, C-c C-k leaves it for later and M-p brings in an earlier message. |
| `vc-commit-pick` |  | Take the commit a fixup or squash is for. |
| `vc-commits-mode` |  | The commits of a pull request, beside the changes of the one the review shows. |
| `vc-conflict-menu` | `C-c m` | Choose what a conflict of the merge comes to, or go on with the rebase or merge. |
| `vc-conflicts` | `C` | Show the files in conflict of this repository, with what each side did and the keys to settle each. |
| `vc-conflicts-mode` |  | The files in conflict. RET opens one in the merge editor (a file that is text) or opens the file. o takes ours and t takes theirs (a side that has no file is a deletion), e keeps the side that has the file and opens it to edit, d shows what that side changed. n and p move between conflicts, C-c C-c continues the rebase or merge once none is left and A aborts it. To use Vyne as Git's merge tool: git config merge.tool vyne; git config mergetool.vyne.cmd 'vyne mergetool "$BASE" "$LOCAL" "$REMOTE" "$MERGED"'; git config mergetool.vyne.trustExitCode true. git mergetool then opens each conflict in this editor. Vyne never changes your Git config. |
| `vc-de-all-or-none` | `a` | Choose every line of every file, or none if every line is chosen. |
| `vc-de-applied` |  | Say that the choice is written, and close the diff editor; or why it could not be. |
| `vc-de-cancel` | `C-c C-k` | Give the choice up, after asking if something is chosen: jj stops and changes nothing. |
| `vc-de-cancelled` |  | Say why jj could not be told that the choice was given up. |
| `vc-de-choose-file` | `f` | Choose or unchoose the whole file at point. |
| `vc-de-choose-hunk` | `h` | Choose or unchoose the hunk at point. |
| `vc-de-choose-item` | `o` | Choose or unchoose the lines of the syntax item at point (a function, a type, a section). |
| `vc-de-choose-line` | `SPC` | Choose or unchoose the line at point; on an item, hunk or file it is all of its lines. |
| `vc-de-finish` | `C-c C-c` | Write what is chosen into the change and let jj go on: the lines chosen are the first change of a split, or move into the parent of a squash. |
| `vc-de-fold` | `RET` | Fold or unfold the file, item or hunk at point; on a line, choose or unchoose it. |
| `vc-de-next` | `n` | Move to the next item (or hunk, when choosing by lines). |
| `vc-de-opened` |  | Make the diff editor's buffer once a task has read the two trees, or say why it could not. |
| `vc-de-previous` | `p` | Move to the previous item (or hunk, when choosing by lines). |
| `vc-de-switch` | `TAB` | Switch between choosing by lines (grouped by hunk) and by syntax items. |
| `vc-de-widen` | `O` | Choose the item around the one at point (and the lines of everything inside it); again, the next one around, up to the whole file. |
| `vc-diff-commit` |  | Show a commit, chosen from the recent ones or typed. |
| `vc-diff-done` |  | Show the changes a task has read, in the diff buffer that asked. |
| `vc-diff-expanded` |  | Draw the file a task has read in the place of its heading in the diff buffer that asked. |
| `vc-diff-hunk-put` |  | Put the text of a reverted hunk in the file's buffer, as one change that undo takes back. |
| `vc-diff-keep-hunk` | `K` | Show only the hunk at the cursor, leaving out the others of its file. Nothing in the file changes; g shows every hunk again. |
| `vc-diff-menu` | `d` | Show changes in a diff buffer. |
| `vc-diff-mode` |  | Read what is staged, beside a commit message. |
| `vc-diff-next-file` | `M-n`, `N` | Go to the next file's heading, going round at the end. |
| `vc-diff-previous-file` | `M-p`, `P` | Go to the previous file's heading, going round at the start. |
| `vc-diff-range` |  | Show the changes between two commits, given as A..B. |
| `vc-diff-refresh` | `g` | Read the changes again and draw them. |
| `vc-diff-revert-hunk` | `u` | Put the old lines of the hunk at the cursor back in the file, after asking. The file is changed in its buffer, which is not saved, so undoing it there brings the hunk back. |
| `vc-diff-unintegrated` |  | Show what this branch has that its upstream lacks, or main when it has no upstream: the changes since they parted as a diff, and the commits that are its own as a log. |
| `vc-diff-visit` | `RET` | Open the file the cursor is in, at the line of its new text that the cursor is on. |
| `vc-diffedit-start` |  | Open the diff editor on the trees that `vyne diffedit` asked for. |
| `vc-discard` | `k` | Discard the hunk, file or section at point after asking: the changes are put back as the index or the last commit has them, and a file Git does not know is moved to the system's Trash (or, where there is none to use, deleted after asking twice). A staged section is discarded whole too: its new files leave with it. |
| `vc-fetch-menu` | `f` | Get the commits of a remote, changing none of your branches. |
| `vc-file-history` | `C-x v h` | Step through the versions of the file of this buffer, or of the row of a status buffer: each version's changes to the file, or the whole file, with the commits as a timeline. n and p go to a newer and an older, d shows the changes or the whole file, RET the commit and r puts the file back to the version. |
| `vc-file-history-commit` | `RET` | Show the commit of this version. |
| `vc-file-history-lines` |  | Show the lines of a version a task has read. |
| `vc-file-history-listed` |  | Show the versions of a file a task has read. |
| `vc-file-history-mode` |  | Step through the versions of a file, newest from: n shows a newer one and p an older, d switches between what the version changed and the whole file, RET shows the commit, r puts the file back to this version and q leaves. |
| `vc-file-history-newer` | `n` | Show the version of the file after this one. |
| `vc-file-history-older` | `p` | Show the version of the file before this one. |
| `vc-file-history-restore` | `r` | Put the file back to the version shown, in the working tree, after asking. Nothing is staged or committed, and a buffer that visits the file reads it again. |
| `vc-file-history-restored` |  | Say that a file was put back. |
| `vc-file-history-whole` | `d` | Switch between what the version changed in the file and the whole file as it was. |
| `vc-forge` | `N` | Show the repository's pull requests and issues from the local store, which opens with no network; g reads what changed from the forge. |
| `vc-forge-acted` |  | Say how a write to the forge went. |
| `vc-forge-activate` |  | Open the issue or pull request of the row. |
| `vc-forge-compose-cancel` | `C-c C-k` | Close what is being written and keep it as a draft. |
| `vc-forge-compose-finish` | `C-c C-c` | Send what was written to the forge; opening and merging a pull request ask first. A failure keeps the text as a draft. |
| `vc-forge-compose-mode` |  | Write for the forge. C-c C-c sends it, C-c C-k keeps it as a draft. |
| `vc-forge-filter` | `/` | Search the list: show only the rows with the text that is typed. |
| `vc-forge-filtered` |  | Filter the forge's list by the text typed. |
| `vc-forge-merge-menu` | `M` | Merge it on the forge; the message is shown to edit first. |
| `vc-forge-merge-read` |  | Show the commit message of the merge to edit. |
| `vc-forge-mine` | `m` | Show only yours: written by you, assigned to you or waiting for your review. |
| `vc-forge-mode` |  | The pull requests and issues of the repository's forge. |
| `vc-forge-new-issue` | `i` | Write a new issue. |
| `vc-forge-new-pull` | `c` | Write a pull request from the current branch, begun from its commits and the repository's template. C-c C-c asks, then opens it. |
| `vc-forge-note-activate` |  | Open what the notification is about. |
| `vc-forge-note-done` | `d` | Take the notification off your list on the forge. |
| `vc-forge-note-mute` | `m` | Hear no more of this thread. |
| `vc-forge-note-read` | `r` | Mark the notification read. |
| `vc-forge-notes-done` |  | Show the notifications a task read. |
| `vc-forge-notes-refresh` | `g` | Check the notifications now. |
| `vc-forge-notes-unread` | `u` | Show only the unread notifications, or all. |
| `vc-forge-notifications` | `N` | Show your notifications from the forge; they are read when you open this or press g. |
| `vc-forge-notifications-mode` |  | What your forge tells you of. |
| `vc-forge-refresh` | `g` | Read what changed on the forge. |
| `vc-forge-refreshed` |  | Show what a task read from the forge. |
| `vc-forge-state` | `f` | Show the open ones, the closed ones, or all. |
| `vc-forge-tab` | `TAB`, `t` | Switch between the pull requests and the issues. |
| `vc-forge-topic-mode` |  | One issue or pull request and its comments. |
| `vc-forge-words-given` |  | Set what was typed on the issue or pull request. |
| `vc-g7-acted` |  | Say what was done to a branch, or why Git would not, and read the lists again. |
| `vc-g7-confirm` |  | Do what was asked of a branch or a worktree, once the answer is yes. |
| `vc-g7-named` |  | Ask what the new branch starts from. |
| `vc-g7-picked` |  | Go on with the branch that was chosen. |
| `vc-g7-remote-picked` |  | Check out the remote branch that was chosen, as a local one. |
| `vc-g7-renamed` |  | Rename the branch to the name typed. |
| `vc-g7-reset-to` |  | Move the branch to the commit that was typed, or reset the branch checked out, asking how. |
| `vc-g7-spun-off` |  | Make a new branch of the commits beyond the upstream, and go back to the upstream. |
| `vc-g7-started` |  | Make the new branch from what was typed. |
| `vc-g7-tree-acted` |  | Say what was done to a worktree, or why Git would not, and read the lists again. |
| `vc-g7-tree-branch` |  | Ask where the worktree goes. |
| `vc-g7-tree-locked` |  | Lock the worktree, with the reason typed. |
| `vc-g7-tree-moved` |  | Move the worktree to the path typed. |
| `vc-g7-tree-path` |  | Add the worktree at the path typed. |
| `vc-g7-tree-picked` |  | Go on with the worktree that was chosen. |
| `vc-g7-upstream-chosen` |  | Set the upstream of the branch to the branch chosen. |
| `vc-g8-branch-chosen` |  | Pull or push the branch that was typed. |
| `vc-g8-confirm` |  | Do what was asked of Git, once the answer is yes. |
| `vc-g8-remote-chosen` |  | Go on with the remote that was chosen. |
| `vc-g8-target-chosen` |  | Merge or rebase onto the branch that was chosen. |
| `vc-jj-abandon` | `a` | Abandon the change at point, after asking: its changes are dropped and what is on it moves onto its parent. |
| `vc-jj-bookmark-chosen` |  | Do what was asked of the bookmark that was chosen. |
| `vc-jj-bookmark-create` |  | Create a bookmark at the change at point, or at the working copy, named by what is typed. |
| `vc-jj-bookmark-menu` | `b` | Create, move, delete and follow the bookmarks of a Jujutsu repository. |
| `vc-jj-bookmark-named` |  | Create the bookmark that was named. |
| `vc-jj-confirm` |  | Do what was asked of Jujutsu, once the answer is yes. |
| `vc-jj-describe` | `d` | Write the description of the change at point, or of the working copy, in a message buffer: C-c C-c runs jj describe with it. |
| `vc-jj-down` | `<down>`, `C-n` | Move to the next line, reading more of the log when the end of what is read is near. |
| `vc-jj-edit` | `e` | Make the change at point the working copy, to edit it. |
| `vc-jj-fetch` | `f` | Fetch the commits of a remote with jj git fetch: the one remote there is, or the one chosen, or all. |
| `vc-jj-list-next` | `n` | Move to the next line of the list. |
| `vc-jj-list-previous` | `p` | Move to the previous line of the list. |
| `vc-jj-list-refresh` | `g` | Read the list again. |
| `vc-jj-mark` | `m` | Mark or unmark the file at point for a split by files. |
| `vc-jj-menu` | `?` | Everything that can be done to a Jujutsu repository from its status buffer. |
| `vc-jj-mode` |  | Read the working-copy change of a Jujutsu repository, what it changes and the log around it. TAB folds, RET shows, d describes, n starts a new change, s squashes, S splits by files, i splits by lines, hunks, files or syntax items in a diff editor, e edits a change, a abandons one, b is bookmarks, f fetches, P pushes, u undoes an operation, g takes a snapshot and ? lists every action. |
| `vc-jj-new` | `n` | Start a new change on the change at point, or on the working copy. |
| `vc-jj-next` | `M-n` | Move to the next section, file, hunk or change. |
| `vc-jj-not-here` | `B`, `C`, `F`, `R`, `U`, `Z`, `c`, `k`, `l`, `z` | Say that a Git action does not apply in a Jujutsu repository. |
| `vc-jj-op-restore` | `r` | Restore the repository to the state after the operation at point, after asking. Later operations stay in the log. |
| `vc-jj-operations-open` | `o` | Show the operation log of the repository: what was done to it, newest first. |
| `vc-jj-ops-mode` |  | Read what was done to a Jujutsu repository, newest first. u undoes the last operation and r restores the repository to the state after the one at point; both ask first. |
| `vc-jj-previous` | `M-p` | Move to the previous section, file, hunk or change. |
| `vc-jj-push` | `P` | Push bookmarks with jj git push: choose the remote and the bookmarks, see what moves, and answer. |
| `vc-jj-push-chosen` |  | Ask Jujutsu what the push would move, once the bookmarks are chosen, and ask before it is done. |
| `vc-jj-read-done` |  | Show what a task read of a Jujutsu repository, in the status buffer that asked. |
| `vc-jj-rebase-chosen` |  | Ask before rebasing onto the change that was chosen. |
| `vc-jj-rebase-menu` | `r` | Move the change at point, or its descendants or branch, onto, after or before another change. |
| `vc-jj-remote-chosen` |  | Go on with the remote that was chosen. |
| `vc-jj-reread` | `G` | Read the status and the log again, without taking a snapshot: the working copy is as it was last snapshotted. |
| `vc-jj-show-mode` |  | Read one change of a Jujutsu repository: its description and what it changes. q leaves. |
| `vc-jj-shown` |  | Show the change that a task read, in a buffer of its own. |
| `vc-jj-snapshot` | `g` | Take a snapshot of the working copy, which is the one read that does not use --ignore-working-copy, and read again. |
| `vc-jj-snapshotted` |  | Say how a snapshot went and read the repository again. |
| `vc-jj-split` | `S` | Split the files marked (m), or the file at point, off the working copy into a change of their own: the message buffer is for it. |
| `vc-jj-split-interactive` | `i` | Split the change at point, or the working copy, in Vyne's diff editor: choose lines, hunks, whole syntax items or files for the first change (jj split -i). |
| `vc-jj-squash` | `s` | Squash the change at point, or the working copy, into its parent. |
| `vc-jj-squash-chosen` |  | Squash into the change that was chosen. |
| `vc-jj-squash-interactive` |  | Squash part of the change at point, or the working copy, into its parent, choosing lines, hunks, syntax items or files in Vyne's diff editor (jj squash -i). |
| `vc-jj-squash-into` | `t` | Squash the change at point, or the working copy, into a change chosen from the log. |
| `vc-jj-status-open` | `s` | Go to the status buffer of this repository. |
| `vc-jj-toggle-fold` | `TAB` | Fold or unfold the section on this line, or show or hide the changes of the file on it. |
| `vc-jj-undo` | `u` | Undo the last operation of the repository, after asking what it was. |
| `vc-jj-visit` | `RET` | Show the change on this line, open the file on it, or read more of the log: a 2-sided conflict is resolved in the merge editor (jj resolve, with Vyne as the merge tool); one with more sides is for jj resolve in a terminal. |
| `vc-jj-workspace-add` | `a` | Add a workspace in a folder that is asked for: it gets the name of the folder. |
| `vc-jj-workspace-forget` | `k` | Forget the workspace at point, after asking: its folder is left as it is. |
| `vc-jj-workspace-path` |  | Add the workspace in the folder that was typed. |
| `vc-jj-workspaces-mode` |  | Read the workspaces of a Jujutsu repository. a adds one and k forgets the one at point, after asking. |
| `vc-jj-workspaces-open` | `w` | List the workspaces of the repository. |
| `vc-keys-refresh` | `.` | Draw the key bar again for what is at point now, without waiting for its tick. |
| `vc-log-acted` |  | Say what a checkout, cherry-pick, revert or reset did, and read the log and the status again. |
| `vc-log-checkout` | `o` | Check out the commit at point, detached, after asking. |
| `vc-log-cherry-pick` | `A` | Cherry-pick the commit at point onto the branch, after asking. |
| `vc-log-confirm` |  | Do what was asked of a commit, once the answer is yes. |
| `vc-log-done` |  | Show the commits a task has read, in the log buffer that asked. |
| `vc-log-file` |  | Log the file that was typed, a path in the repository. |
| `vc-log-commit-follow` |  | Show the commit the cursor moved onto in the pane beside the log. |
| `vc-log-follow` |  | Read the next page of the log, as the cursor or the wheel brought the window near its end. |
| `vc-log-mainline` |  | Take the parent chosen as the mainline of a merge, and ask once more before cherry-picking or reverting it. |
| `vc-log-menu` | `l` | Read the history of the repository with its commit graph. |
| `vc-log-mode` |  | Read the history of a repository as a commit graph. RET shows a commit, and o, A, V and X check it out, cherry-pick it, revert it or reset to it. |
| `vc-log-next` | `<down>`, `C-n`, `n` | Move to the next commit, reading more of the log near its end. |
| `vc-log-previous` | `<up>`, `C-p`, `p` | Move to the previous commit. |
| `vc-log-range` |  | Log the range that was typed, as A..B. |
| `vc-log-ref` |  | Log the branch or ref that was typed. |
| `vc-log-refresh` | `g` | Read the log again from its first commit, keeping the commit the cursor is on. |
| `vc-log-reset` | `X` | Reset the branch to the commit at point, softly, mixed or hard, after asking. |
| `vc-log-reset-mode` |  | Take the kind of reset chosen for a commit, and ask once more before doing it. |
| `vc-log-revert` | `V` | Revert the commit at point with a new commit, after asking. |
| `vc-log-show` | `RET` | Show the commit on this line in a diff buffer, or read more of the log on the last line. |
| `vc-log-this-file` |  | Show the log of the file this buffer visits. |
| `vc-merge-menu` | `m` | Bring another branch into this one, or go on with a merge that stopped. |
| `vc-mergetool-start` |  | Open the merge editor on the files that `vyne mergetool` asked for. |
| `vc-mg-all-both` |  | Take both for every conflict left. |
| `vc-mg-all-neither` |  | Take neither for every conflict left. |
| `vc-mg-all-ours` |  | Take ours for every conflict left. |
| `vc-mg-all-theirs` |  | Take theirs for every conflict left. |
| `vc-mg-both` |  | Take both for the conflict at point, ours first. |
| `vc-mg-confirm` |  | Do what the merge editor asked about, once the answer is yes. |
| `vc-mg-counted` |  | Nothing to do: a task ended, and the mode line is asked again. |
| `vc-mg-finish` | `C-c C-c` | Mark the file resolved: write the result and stage it, asking first if conflict markers are left, then offer to continue the rebase or merge once no file is unmerged. |
| `vc-mg-leave` | `C-c C-k` | Leave the merge editor with the file unmerged and unchanged on disk. |
| `vc-mg-neither` |  | Take neither for the conflict at point. |
| `vc-mg-next` | `M-n` | Go to the next conflict left in the result. |
| `vc-mg-opened` |  | Open the merge editor once a task has read the conflict, or say why it is not one of text. |
| `vc-mg-ours` |  | Take ours for the conflict at point. |
| `vc-mg-panes-mode` |  | Ours, the common ancestor and theirs for one conflict of a merge. Work in the Result below: C-c C-c marks the file resolved and C-c C-k leaves it unmerged. |
| `vc-mg-previous` | `M-p` | Go to the previous conflict left in the result. |
| `vc-mg-redraw` | `C-c C-r` | Draw the panes for the conflict at point. |
| `vc-mg-resolved` |  | Say that a file is staged, and offer to continue the rebase or merge once no file is unmerged. |
| `vc-mg-result-mode` |  | Edit the result of a merge by hand, or choose a side for a conflict: M-n and M-p move between conflicts, C-c m chooses (o ours, t theirs, b both, n neither; capitals for the whole file), C-/ undoes a choice, C-c C-c marks the file resolved and C-c C-k leaves it unmerged. |
| `vc-mg-theirs` |  | Take theirs for the conflict at point. |
| `vc-mg-undo` | `C-/`, `C-_`, `C-x u` | Undo the last change to the result, a choice or an edit. |
| `vc-mt-left` |  | Say why Git's merge tool could not be told that its file was left. |
| `vc-mt-resolved` |  | Say that the file of Git's merge tool is written, and close the merge editor. |
| `vc-next` | `n` | Move to the next section, file or hunk. |
| `vc-previous` | `p` | Move to the previous section, file or hunk. |
| `vc-process` | `$` | Show the Git runs of this repository: each with its command, how it went, how long it took and a line saying what came of it. TAB folds one. |
| `vc-process-abort` | `A` | Abort the rebase or merge that stopped. |
| `vc-process-clear` | `k` | Forget the runs that have ended. |
| `vc-process-fold` | `TAB` | Show or hide the output of the run at point. |
| `vc-process-force` | `f` | After a rejected push: force with lease, after asking. |
| `vc-process-mode` |  | Read what Git was asked to run, fold each run's output, and settle what stopped. |
| `vc-process-next` | `n` | Move to the next run. |
| `vc-process-previous` | `p` | Move to the previous run. |
| `vc-process-pull-then-push` | `r` | After a rejected push: pull with rebase from the same place, then push again. |
| `vc-process-show-theirs` | `l` | After a rejected push: fetch, then show the commits that are there and not here. |
| `vc-process-skip` | `S` | Skip the commit a rebase stopped at. |
| `vc-process-status` | `g` | Go to the status buffer of this repository. |
| `vc-process-stop` | `C-c C-c` | End the run at point, if it is still going, after asking; on a run that stopped on a conflict, continue it. |
| `vc-process-visit` | `RET` | Open the merge editor for the file in conflict at point; on a run, fold it. |
| `vc-pull-menu` | `F` | Fetch, then merge or rebase what came into this branch. |
| `vc-push-hooks` |  | Take the answer to whether this repository's hooks run when it is pushed from: y, n (and keep them off) or v to see them. |
| `vc-push-menu` | `P` | Send the commits of this branch to a remote. |
| `vc-rebase-based` |  | Start an interactive rebase onto the branch or commit that was chosen. |
| `vc-rebase-down` | `M-n` | Move the commit on this line below the one after it. |
| `vc-rebase-drop` | `d` | Leave the commit on this line out of the rebase. |
| `vc-rebase-edit` | `e` | Stop at the commit on this line, so that it is changed. |
| `vc-rebase-fixup` | `f` | Fold the commit on this line into the one above it, keeping the upper message. |
| `vc-rebase-fixup-edit` | `c` | Fold the commit on this line into the one above it, with this commit's message opened to change (fixup -c). |
| `vc-rebase-fixup-message` | `F` | Fold the commit on this line into the one above it, keeping the message of this commit (fixup -C). |
| `vc-rebase-go` | `C-c C-c` | Check the todo and start the rebase with it; a line that is wrong is told, and nothing is run. |
| `vc-rebase-keys` | `C-c C-t` | Go back to the keys of the rebase todo, from typing in it. |
| `vc-rebase-leave` | `C-c C-k` | Leave the rebase todo, with nothing run. |
| `vc-rebase-left` |  | Nothing more to do once a todo is forgotten. |
| `vc-rebase-menu` | `r` | Move this branch's commits onto another, or go on with a rebase that stopped. |
| `vc-rebase-opened` |  | Show the todo of a rebase that a task has read. |
| `vc-rebase-pick` | `p` | Keep the commit on this line as it is. |
| `vc-rebase-reword` | `r` | Stop at the commit on this line, so that its message is changed (c w, then r c). |
| `vc-rebase-reword` | `r` | Stop at the commit on this line and open its message to change: C-c C-c amends it and goes on, C-c C-k goes on as it is. |
| `vc-rebase-saved` |  | Start the rebase once its todo is checked, or say which line is wrong. |
| `vc-rebase-show` | `RET` | Show the commit on this line, beside the todo. |
| `vc-rebase-squash` | `s` | Fold the commit on this line into the one above it, joining their messages. |
| `vc-rebase-text-mode` |  | Type in the rebase todo as in any text. C-c C-t goes back to the keys, C-c C-c starts the rebase and C-c C-k leaves it. |
| `vc-rebase-todo-mode` |  | Choose what the rebase does with each commit: p pick, r reword, e edit, s squash, f fixup, F fixup -C (keep the message of this commit), c fixup -c (the same, and edit it), d drop. M-p and M-n move a commit, RET shows it, u undoes a change and t lets you type. C-c C-c starts the rebase and C-c C-k leaves it. With --rebase-merges and --update-refs the todo also has label, reset, merge and update-ref lines, which keep the shape of the merges and move branches: leave them where they are, or move them with care. |
| `vc-rebase-type` | `t` | Let the todo be typed in as text, which is checked when the rebase starts. |
| `vc-rebase-undo` | `u` | Undo the last change made to the todo. |
| `vc-rebase-up` | `M-p` | Move the commit on this line above the one before it. |
| `vc-refresh` | `g` | Ask Git again and show the status as it is now, keeping the folds and the file the cursor is on. |
| `vc-review` | `R` | Review the pull request of the current branch: its header, checks and commits, then each file's changes with the review threads on their lines. It asks the forge, with a token from gh or the keychain, in a task, and sends only reads. If there is no pull request, @ asks for a number. |
| `vc-review-acted` |  | Say how a submission, a resolving or a viewed mark came out, and read the pull request again if it went through. |
| `vc-review-agent` | `i` | Ask an ACP agent to review this pull request: its changes are sent to the agent, which drafts comments into your pending review. The agent can only answer, and nothing is sent to the forge until you submit. |
| `vc-review-apply` | `a` | Apply the suggestion of the thread at point to the files of your working tree, stage it and open the commit message for it. It is refused, before any file is touched, unless HEAD is the pull request's head, the file has no changes of yours and still holds the lines the review shows. Nothing is pushed or sent to the forge. |
| `vc-review-apply-all` | `A` | Apply every suggestion of the threads that are open and not outdated, or of those on the lines of the region, as vc-review-apply does, in one commit message. |
| `vc-review-apply-batch` | `C-c C-a` | Apply the suggestions of the batch together, as vc-review-apply-all does: in one commit message, and refused before any file is touched unless every one fits. The batch is emptied when they are applied. |
| `vc-review-batch` | `B` | Put the suggestion of the thread at point in the batch, or take it out if it is in: C-c C-a applies the whole batch at once, as vc-review-apply-all does for every suggestion, with the same checks. Nothing is sent. |
| `vc-review-browse` | `o` | Open the pull request on its forge's page, in Vyne's browser or the system's, as you choose. |
| `vc-review-changes-done` |  | Show the changes a task has read, in the review buffer that asked. |
| `vc-review-checks` | `C`, `K` | Open the pull request's checks, those failing first, in a buffer of their own: RET on one reads its log, errors first, and RET on an error shows it in the diff. |
| `vc-review-comment` | `c` | Comment on the line of the changes at point, or on the lines of the region, in a buffer: C-c C-c adds the comment to your pending review, which sends nothing. |
| `vc-review-commits` | `m` | Step through the pull request one commit at a time, from its first: n and p go to the next and the previous commit, A shows the whole pull request again, and RET on a commit in the details shows that one. Comments and suggestions go on the lines of the whole pull request, so they are for A's view. |
| `vc-review-compose-cancel` | `C-c C-k` | Close what is being written without adding it. The text is kept, and comes back when you write at the same place again. |
| `vc-review-compose-finish` | `C-c C-c` | Add what was written to your pending review (a comment or a reply), or keep it as the summary of the review. Nothing is sent. |
| `vc-review-compose-mode` |  | Write a comment, a reply or a summary. C-c C-c adds it to your pending review, C-c C-k cancels and keeps the text. |
| `vc-review-discard` | `d` | Take the pending comment or reply at point out of your pending review, after asking. |
| `vc-review-done` |  | Show the pull request a task has read, in the review buffer that asked. |
| `vc-review-found` |  | Read the pull request a task found for the branch, in the review buffer that asked. |
| `vc-review-hide-resolved` | `h` | Hide the threads that are resolved, or show them again. |
| `vc-review-menu` | `?` | Everything you can do in a review: write, move and send. |
| `vc-review-mode` |  | Read a pull request: its header, then each file's changes with the review threads on their lines. |
| `vc-review-next-file` | `]` | Go to the next file's heading, going round at the end. |
| `vc-review-next-thread` | `n` | Go to the next thread or pending comment, going round at the end. When one commit is shown, go to the next commit. |
| `vc-review-number` | `@` | Review the pull request of a number, asked for. |
| `vc-review-number-go` |  | Open the review of the number that was asked for. |
| `vc-review-open` | `RET`, `TAB` | Open or shut what is at point: the changes of a file, a thread, or the details of the pull request. |
| `vc-review-previous-file` | `[` | Go to the previous file's heading, going round at the start. |
| `vc-review-previous-thread` | `p` | Go to the previous thread or pending comment, going round at the start. When one commit is shown, go to the previous commit. |
| `vc-review-refresh` | `g` | Read the pull request again, in a task, and draw it, keeping the line the cursor is on. |
| `vc-review-reply` | `r` | Reply to the thread at point, in a buffer: C-c C-c adds the reply to your pending review, which sends nothing. |
| `vc-review-resolve` | `R`, `x` | Resolve the thread at point, or reopen it if it is resolved, after asking. It is sent at once, as the forge has no pending form of it. |
| `vc-review-send-approve` | `a` | Send your pending review to the forge with your approval, with the summary if you wrote one. |
| `vc-review-send-comment` | `c` | Send your pending review to the forge as a comment, with the summary if you wrote one. |
| `vc-review-send-request-changes` | `x` | Send your pending review to the forge as a request for changes. GitLab has none: use u there. |
| `vc-review-send-unapprove` | `u` | On GitLab, send the summary as a note and remove your approval, which is as near to requesting changes as GitLab goes. |
| `vc-review-signin-done` |  | Show how to sign in, in a buffer of its own, after a task has asked what holds a token. |
| `vc-review-since` | `w` | Show what changed since the commit of your last review, or the whole pull request again if that is shown. It is the changes between that commit and the head, as the forge says them. |
| `vc-review-submit` | `C-c C-s` | Open the screen that sends your pending review as a comment, an approval or a request for changes: what is going, and the keys that send it. Nothing is sent until you choose one there. |
| `vc-review-submit-close` | `C-g`, `q` | Close the submit screen, keeping everything pending and sending nothing. |
| `vc-review-submit-drop` | `k` | Take the pending comment on this line out of your pending review, after asking. |
| `vc-review-submit-mode` |  | Look over your pending review and send it: c as a comment, a as an approval, x as a request for changes (u on GitLab, which unapproves), e writes the summary, RET goes to a pending comment and k drops it. C-g keeps it all pending and closes this. |
| `vc-review-submit-open` | `RET` | Go to the pending comment at point, in the review; on the summary, write it. |
| `vc-review-suggest` | `S` | Suggest a change to the line at point, or to the lines of the region, in a buffer: the lines come in a suggestion fence for you to edit into the code you propose, and C-c C-c adds it to your pending review as a comment, which sends nothing. Only added and unchanged lines can be suggested on. |
| `vc-review-summary-edit` | `e` | Write the summary of the review in a buffer: C-c C-c keeps it for the submission, which sends nothing. |
| `vc-review-viewed` | `v` | Mark the file at point viewed, or not viewed if it is, on the forge, at once. |
| `vc-run-built` |  | Start the Git command that was built, in a buffer of its own, or say why it was refused. |
| `vc-run-ended` |  | Show the progress of a Git command as it comes, and settle what it came to when it ends. |
| `vc-run-summarized` |  | Say what a Git command came to, read the status again, and go on with what was to follow. |
| `vc-signin-again` | `l` | From a pull request that could not be read, show how to sign in to its forge again. |
| `vc-signin-close` | `C-g`, `n`, `q` | Leave the sign-in screen: the review stays unread, and g reads it again. |
| `vc-signin-mode` |  | Choose how Vyne signs in to a forge. r reads the pull request again, q leaves. |
| `vc-signin-retry` | `r` | Read the pull request again, after signing in. |
| `vc-signin-token` | `t` | Ask for a token, try it on the forge and keep it in the system keychain: it is read as it is typed and shown nowhere. |
| `vc-signin-token-given` |  | Try the token that was typed and keep it in the keychain. |
| `vc-signin-token-tried` |  | Say whether the token was kept. |
| `vc-signin-tool` | `g` | Say the command that signs in with the forge's own tool: run it in a terminal, then r reads the pull request again. |
| `vc-split-mode` |  | Choose what goes into the first change of a jj split, or what a jj squash moves into the parent, by line, hunk, Tree-sitter item or file. SPC chooses the line, item, hunk or file at point, o the item at point, O widens the choice to the item around it, h the hunk, f the file, a all or none, TAB switches between lines and syntax items, RET folds, n and p move, C-c C-c does it and C-c C-k cancels. |
| `vc-stage` | `s` | Stage the hunk, file or section at point: the whole file, new or deleted ones too, or just the hunk. |
| `vc-stage-all` | `S` | Stage every unstaged and untracked change. |
| `vc-stash-apply` | `a` | Apply the stash at point, or one that is asked for, keeping it. |
| `vc-stash-branch` | `b` | Make a branch from the stash at point, with the changes in it. |
| `vc-stash-branched` |  | Make a branch from the stash, with the name that was typed. |
| `vc-stash-chosen` |  | Go on with the stash that was chosen. |
| `vc-stash-drop` | `k` | Drop the stash at point, after asking; it cannot be undone. |
| `vc-stash-menu` | `z` | Put changes away for later, and bring them back. |
| `vc-stash-pane-mode` |  | Read what a stash holds. |
| `vc-stash-pop` | `p` | Apply the stash at point and drop it; if it conflicts it is kept. |
| `vc-stash-pushed` |  | Stash the changes, with the message that was typed. |
| `vc-stashes` |  | Show the stashes of the repository with what the one at point holds: its files and their changes. a applies, p pops, k drops and b makes a branch. |
| `vc-stashes-follow` |  | Show what the stash the cursor moved onto holds. |
| `vc-stashes-listed` |  | Show the stashes a task has read, and read what the one shown holds. |
| `vc-stashes-mode` |  | Read the stashes of a repository and what one holds. a applies it, p pops it, k drops it, b makes a branch from it, z stashes the changes now, RET shows what a stash holds and q leaves. |
| `vc-stashes-next` | `<down>`, `C-n`, `M-n` | Go to the next stash and show what it holds. |
| `vc-stashes-previewed` |  | Show what a stash holds, below the list, once a task has read it. |
| `vc-stashes-previous` | `<up>`, `C-p`, `M-p` | Go to the previous stash and show what it holds. |
| `vc-stashes-refresh` | `g` | Read the stashes again. |
| `vc-stashes-show` | `RET` | Show what the stash on this line holds. |
| `vc-status` | `C-x g` | Show what has changed in the repository of this buffer: its head, then the untracked, unstaged, staged and unmerged files. TAB folds a section or shows a file's changes, n and p move, RET visits, g reads again and q leaves. |
| `vc-status-mode` |  | Read what has changed in a repository, and open its files. |
| `vc-status-read` |  | Show the status a task has read, in the status buffer that asked for it. |
| `vc-toggle-fold` | `TAB` | Fold or unfold the section on this line, or show or hide the changes of the file on it. |
| `vc-topic-assign` | `a` | Set who it is assigned to. |
| `vc-topic-browse` | `o` | Open the issue or pull request on its forge's page. |
| `vc-topic-checked-out` |  | Say how a check out went. |
| `vc-topic-checkout` | `b`, `o` | Fetch the pull request's head into the branch pr-N and switch to it. A branch of yours is never replaced. |
| `vc-topic-close` | `x` | Close the issue or pull request, or reopen it, after asking. |
| `vc-topic-comment` | `c` | Write a comment on the issue or pull request. |
| `vc-topic-done` |  | Show the topic a task read. |
| `vc-topic-edit` | `e` | Edit the title and text of the issue or pull request. |
| `vc-topic-labels` | `l` | Set the labels, separated by commas. |
| `vc-topic-refresh` | `g` | Read the issue or pull request again. |
| `vc-topic-review` | `R` | Review the pull request in the diff view. |
| `vc-topic-reviewers` | `v` | Ask people to review the pull request. |
| `vc-unstage` | `u` | Unstage the staged hunk, file or section at point, leaving the working files as they are. |
| `vc-unstage-all` | `U` | Unstage everything that is staged, leaving the working files as they are. |
| `vc-visit` | `RET` | Open the file on this line, at the first changed line of the hunk if the cursor is in one; a file in conflict opens in the merge editor. |
| `vc-worktree-activate` |  | Open the status of the worktree of the row that was chosen. |
| `vc-worktree-force-remove` | `K` | Remove the worktree at point even though it has changes, after asking in plain words that they are lost. |
| `vc-worktree-lock` | `L` | Lock the worktree at point, so that Git does not remove or prune it. |
| `vc-worktree-menu` | `Z` | Add, visit and remove the worktrees of a repository. |
| `vc-worktree-move` | `m` | Move the worktree at point to another path. |
| `vc-worktree-prune` | `P` | Forget the worktrees whose directories are gone, after asking. |
| `vc-worktree-remove` | `k` | Remove the worktree at point, after asking. |
| `vc-worktree-unlock` | `U` | Unlock the worktree at point. |
| `vc-worktrees` |  | Show the worktrees of the repository as a table: where each is, its branch, and whether it has changes or is locked. RET opens its status. |
| `vc-worktrees-done` |  | Show the worktrees a task has read, in the worktree list that asked. |
| `vc-worktrees-mode` |  | Read the worktrees of a repository. RET opens the status of one, k removes it, and Z opens the worktree menu. |
| `vc-worktrees-refresh` | `g` | Read the worktrees again. |

## Buffers

| Command | Keys | What it does |
|---|---|---|
| `view-echo-area-messages` | `C-h e` | Show the messages buffer, which keeps what the message area has said. |
| `next-buffer` | `<right>`, `C-x <right>`, `SPC b n`, `] b` | Show the buffer opened after this one, or the first after the last. |
| `previous-buffer` | `<left>`, `C-x <left>`, `SPC b p`, `[ b` | Show the buffer opened before this one, or the last before the first. |
| `alternate-buffer` | `C-^` | Show the buffer this window showed before, with a file or not. Run again, it goes back. |
| `kill-buffer` | `C-x k`, `SPC b d` | Close a buffer chosen by name, the current one by default, asking before unsaved changes are lost. |

[Killing and saving buffers](buffers.md) explains the questions asked.

## Windows

[Windows](windows.md) explains them.

| Command | Keys | What it does |
|---|---|---|
| `balance-windows` | `C-w =`, `C-x +`, `SPC w =` | Give every window the room its split was made with again. |
| `delete-other-windows` | `C-w C-o`, `C-w o`, `C-x 1`, `SPC w o` | Close every window but this one. |
| `delete-window` | `C-w c`, `C-x 0` | Close this window, giving its room to its neighbour. |
| `dock-popup` | `C-w D`, `C-x w d` | Put the popup back where its window was popped up from. One that was always a popup becomes a panel. |
| `enlarge-window` | `C-x ^`, `^` | Make this window a line taller, or as many lines as the argument says; shorter if it is negative. |
| `enlarge-window-horizontally` | `C-x }`, `}` | Make this window wider by a percent of the width it shares, or as many as the argument says. |
| `find-file-other-window` | `C-x 4 C-f`, `C-x 4 f` | Show a file chosen by its path in another window, and move the keyboard there. |
| `maximize-window` |  | Give this window all the room it can have, in height and width. |
| `maximize-window-horizontally` | `C-w \|` | Make this window as wide as it can be. |
| `maximize-window-vertically` | `C-w _` | Make this window as tall as it can be. |
| `minimize-window` |  | Leave this window the least room, in height and width. |
| `minimize-window-horizontally` |  | Make this window as narrow as it can be. |
| `minimize-window-vertically` |  | Make this window as short as it can be. |
| `next-popup` | `C-x w n` | Bring up the next of the buffers that have been popups. |
| `other-window` | `C-w C-w`, `C-w w`, `C-x o`, `SPC w w`, `o` | Move the keyboard to the next window, or as many windows on as the argument says. |
| `other-window-backward` | `C-x O`, `O` | Move the keyboard to the window before this one, or as many windows back as the argument says. |
| `popup-to-bottom` | `C-w J`, `C-x w J` | Have the popup come up at the bottom, or with no popup up, move this window there, beside the whole of the others. |
| `popup-to-left` | `C-w H`, `C-x w H` | Have the popup come up at the left edge, or with no popup up, move this window there, beside the whole of the others. |
| `popup-to-right` | `C-w L`, `C-x w L` | Have the popup come up at the right edge, or with no popup up, move this window there, beside the whole of the others. |
| `popup-to-top` | `C-w K`, `C-x w K` | Have the popup come up at the top, or with no popup up, move this window there, beside the whole of the others. |
| `popup-window` | `C-w u`, `C-x w u` | Make this window a floating popup, or float the popup it is. A panel or window leaves its place until it is docked. |
| `quit-window` | `C-x 4 q`, `q` | Put away what this window shows: close a window made for it, or show what it showed before. |
| `set-window-width` |  | Give this window a width in columns of text: as the argument says, or ask for it. |
| `shrink-window` | `v` | Make this window a line shorter, or as many lines as the argument says; taller if it is negative. |
| `shrink-window-horizontally` | `C-x {`, `{` | Make this window narrower by a percent of the width it shares, or as many as the argument says. |
| `split-window-below` | `C-w C-s`, `C-w s`, `C-x 2`, `SPC w s` | Split the window in two, one above the other. |
| `split-window-right` | `C-w C-v`, `C-w v`, `C-x 3`, `SPC w v` | Split the window in two, side by side. |
| `switch-to-buffer-other-window` | `C-x 4 b` | Show a buffer chosen by name in another window, and move the keyboard there. |
| `toggle-popup` | `C-x w p` | Put the popup away, or bring back the one up last. Its buffer is kept. |

## Tabs

[Tabs](tabs.md) explains the line above each window.

| Command | Keys | What it does |
|---|---|---|
| `tab-next` | `C-<next>`, `C-x w <right>`, `g t` | Show the buffer of the next tab of this window, going round at the end. |
| `tab-previous` | `C-<prior>`, `C-x w <left>`, `g T` | Show the buffer of the tab before this one, going round at the start. |
| `tab-move-right` | `C-x w f` | Move the tab shown to the right. |
| `tab-move-left` | `C-x w b` | Move the tab shown to the left. |
| `tab-close` | `C-x w k` | Take the tab shown off the line, and show its neighbour. The buffer stays open. |
| `tab-move-to-other-window` | `C-x w o` | Move the tab shown to the next window, and go there with it. |
| `tab-keep` | `C-x w RET` | Make a preview tab one that stays. |
| `toggle-tab-line` |  | Hide the line of tabs of every window, or show it again. The setting tab-line says which as Vyne starts. |

## Workspaces

[Workspaces](workspaces.md) keep windows and buffers for separate tasks.

| Command | Keys | What it does |
|---|---|---|
| `workspace-new` | `C-x t 2` | Make a workspace and go to it. It begins with what the window shows. An empty name numbers it. |
| `workspace-switch` | `C-x t RET` | Go to a workspace chosen by name. |
| `workspace-next` | `C-x t o` | Go to the next workspace, going round at the end. A number given first goes that many on. |
| `workspace-previous` | `C-x t O` | Go to the workspace before, going round at the start. |
| `workspace-rename` | `C-x t r` | Give this workspace another name. |
| `workspace-move` | `C-x t m` | Move this workspace along the bar: one place right, or as many as a number given first, left if negative. |
| `workspace-close` | `C-x t 0` | Do away with this workspace and go to its neighbour. Its buffers stay open. |
| `workspace-move-buffer` | `C-x t M` | Move the buffer the window shows to another workspace, which may be a new one. |
| `workspace-for-project` | `C-x t P` | Go to the workspace of the current project, making one if it has none, and then open one of its files. |
| `session-save` | `C-x t S` | Keep the workspaces, with their windows, files, cursors and tabs, as the session to restore, now. Vyne keeps them as it stops and after you pause; this does it at once. |
| `session-restore` | `C-x t R` | Bring back the session of the last run: its workspaces, windows, files, cursors and tabs. What this window shows stays in front. |
| `session-forget` | `C-x t F` | Forget the session of the last run, so that the start screen does not offer it. |
| `toggle-workspace-line` |  | Hide the bar of workspaces, or show it again once there are two or more. The setting workspace-line says which as Vyne starts. |

## Language servers

[Language servers](language-servers.md) check and understand your code.

| Command | Keys | What it does |
|---|---|---|
| `next-diagnostic` | `M-g n`, `] d` | Go to the next thing a language server says is wrong in this buffer, going round at the end, and show it. |
| `previous-diagnostic` | `M-g p`, `[ d` | Go to what a language server says is wrong before the cursor, going round at the start, and show it. |
| `run-code-lens` | `C-c c l`, `g r x` | Run what the language server offers on the cursor's line, such as listing where something is used, choosing if there are several. |
| `answer-language-server` | `C-c c A` | Choose among what a language server offers with a question it asks. One asked while carrying out something of yours comes to you by itself; run this for one asked at another time, or one you left. |
| `signature-help` | `C-c c s`, `C-s` | Show the signature of the function being called at the cursor. Again, where the name has several, show the next. |
| `rename-symbol` | `C-c c r`, `SPC c r`, `g r n` | Give what is at the cursor another name everywhere the language server finds it. The files changed are left unsaved; undo is for each by itself. |
| `%diagnostics-listed` |  | Show the list of diagnostics. |
| `%diagnostics-refreshed` |  | Fill the list of diagnostics again with what is wrong now. |
| `%format-answered` |  | Put what a formatter made in its buffer. |
| `%format-applied` |  | Say what came of formatting. |
| `%language-health-read` |  | Show what language-health found. |
| `%lint-answered` |  | Keep what linters found. |
| `diagnostics-fix` | `.` | Go to the diagnostic of the row the cursor is on and choose from what the language server offers there. |
| `diagnostics-format` | `f` | Go to the diagnostic of the row the cursor is on and format its buffer. |
| `diagnostics-mode` |  | Show this buffer as the list of diagnostics. |
| `diagnostics-next` | `n` | Move the cursor of the list of diagnostics to the next one. |
| `diagnostics-open` |  | Go to the place of the diagnostic of the row the cursor is on, in another window. |
| `diagnostics-previous` | `p` | Move the cursor of the list of diagnostics to the one before. |
| `distrust-project-tools` |  | Run no formatter or linter in this project until it is trusted again. |
| `format-buffer` | `C-c c f`, `SPC c f` | Lay out this buffer, or the lines selected, with the formatters of its mode, or else as its language server says, or with the mode's default formatter. |
| `lint-buffer` |  | Run the linters of this buffer's mode over its text. |
| `lint-fix` |  | Mend this buffer with what the linters of its mode can fix by themselves. |
| `list-diagnostics` | `C-c !`, `g` | List everything language servers and linters say is wrong, in the open buffers and in files a server reports that are not open, to go to. The list follows what they say while it is open. |
| `trust-project-tools` |  | Let formatters and linters run in this project, where their configuration may run the project's own code. Remembered between runs. |
| `code-actions` | `C-c c a`, `SPC c a`, `g r a` | Choose from what the language server offers to do at the cursor, such as fixing what is wrong there. Files it changes are left unsaved. |
| `toggle-code-lenses` | `C-c c L` | Show what language servers offer beside this buffer's lines, or stop. |
| `toggle-inlay-hints` | `C-c c h` | Write what the language server would say of this buffer's code at the ends of its lines, such as the types of names, or stop. |
| `list-project-diagnostics` | `P` | Ask the language servers for what is wrong in the whole project, not only in the files open, and list it with the rest, a file after another. A server that cannot give it says so; the list fills as the others answer. |
| `toggle-inline-diagnostics` | `C-c c e` | Change how what language servers say is written in this buffer's text: at the end of lines, then on rows of their own under the lines pointing at their columns, then not at all. Margin symbols and underlines stay. |
| `go-to-definition` | `M-.` | Go to where what is at the cursor is defined, as the language server says, choosing if there are several. go-back returns. |
| `find-references` | `M-?`, `g r r` | List the places the language server finds what is at the cursor used, in a buffer like project search's results, to go to one or to edit and change in every file at once (C-c C-c asks first). Without that package, choose one from a menu. go-back returns. |
| `project-references-list` |  | List the places a language server gave, each file's under its name, to read and to edit: e changes the lines, and C-c C-c shows what would change and asks. |
| `go-to-declaration` | `C-c c d` | Go to where what is at the cursor is declared, as the language server says. |
| `go-to-type-definition` | `C-c c t`, `g r t` | Go to where the type of what is at the cursor is defined, as the language server says. |
| `go-to-implementation` | `C-c c i`, `g r i` | Go to what implements what is at the cursor, as the language server says. |
| `find-callers` | `C-c c c` | List where what is at the cursor is called from, as the language server says, and go to the one chosen. go-back returns. |
| `find-callees` | `C-c c C` | List what the function at the cursor calls, as the language server says, and go to the one chosen. go-back returns. |
| `find-supertypes` | `C-c c p` | List the types that the type at the cursor is a kind of, as the language server says, and go to the one chosen. |
| `find-subtypes` | `C-c c P` | List the types that are a kind of the type at the cursor, as the language server says, and go to the one chosen. |
| `follow-document-link` | `C-c c o` | Go to the file that the link at the cursor leads to, as the language server says. A link that leads elsewhere is only shown. |
| `show-moniker` | `C-c c m` | Show the name that what is at the cursor goes by between projects, as the language server says. |
| `select-linked-names` | `C-c c n` | Select the name at the cursor together with those the language server says are edited with it, such as the two tags of an element, so that typing changes them all. |
| `go-back` | `M-,` | Return to where you were before the last go-to-definition, find-references or other going to a place a language server named. |
| `view-language-server-log` | `C-c c g` | Show what language servers have logged, the latest at the end. |
| `language-health` |  | List each language with its Tree-sitter grammar, its language servers and its debuggers, and whether each is installed, those of your own first. vyne health says the same in a terminal. |
| `list-language-servers` |  | List the language servers declared as alternatives for a language, which of them run, and why. |
| `lsp-restart` | `C-c c R` | Stop the language servers of this buffer and start them again, as after one has been left stopped. |

## Completion

The [list of completions](completion.md) at the cursor. Its keys apply while it is open.

| Command | Keys | What it does |
|---|---|---|
| `complete` | `C-M-i`, `C-n`, `C-p` | Offer what can complete the word or file name before the cursor. |
| `completion-next` | `<down>`, `C-n` | Choose the next completion. |
| `completion-previous` | `<up>`, `C-p` | Choose the completion before. |
| `completion-accept` | `TAB` | Put the chosen completion in place of what was typed. |
| `completion-accept-chosen` | `RET` | Take the chosen completion, which is the first until you move to another; where it is what you have typed already, do what the key always does. |
| `completion-close` | `C-g` | Stop offering completions. |

## Prompts

| Command | Keys | What it does |
|---|---|---|
| `execute-extended-command` | `M-x`, `SPC :` | Run a command chosen by name, from a list that shows each one's key, category and description, with those chosen lately first and, while Evil is off, its commands last; or connect to a machine typed as ssh:user@host[:port] or chosen as remote:NAME. |
| `find-file` | `C-x C-f`, `SPC f f` | Show a file chosen by its path, creating it when first saved if it is not there; ssh:user@host and remote:NAME typed after the directory open the home there. |
| `forget-history` |  | Forget the answers given to prompts, those saved between runs too. |
| `history-order-mode` |  | Turn on or off listing recently used choices first in every prompt. |
| `minibuffer-cycle-matching` | `C-c C-s` | Match the input in the next way: words, prefix, substring, regexp, flex, then each style you define. |
| `minibuffer-export` | `C-c C-e` | Close the prompt and show the candidates that match in a buffer, one to a line. |
| `minibuffer-toggle-history-order` | `C-c C-o` | List the choices you made before first, latest first, or return to the usual order. |
| `switch-to-buffer` | `C-x b`, `SPC ,`, `SPC b b` | Show a buffer chosen by name. |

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
| `minibuffer-previous-answer` | `<up>`, `M-p` | Replace the input with the answer given before it to the same command. |
| `minibuffer-next-answer` | `<down>`, `M-n` | Replace an earlier answer in the input with the one given after it, or with what had been typed. |

## Scheme

| Command | Keys | What it does |
|---|---|---|
| `eval-expression` | `M-:` | Evaluate Scheme typed in a prompt, and show its value. The code may use cx to work on the buffer. What you evaluated before is listed, the latest first. |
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
| `c++-mode` |  | Edit this buffer as C++. |
| `c-mode` |  | Edit this buffer as C. |
| `css-mode` |  | Edit this buffer as CSS. |
| `dart-mode` |  | Edit this buffer as Dart. |
| `html-mode` |  | Edit this buffer as HTML. |
| `toml-mode` |  | Edit this buffer as TOML. |
| `vue-mode` |  | Edit this buffer as Vue. |
| `diff-mode` |  | Edit this buffer as Diff. |
| `env-mode` |  | Edit this buffer as Environment. |
| `git-commit-mode` |  | Edit this buffer as Git Commit. |
| `go-mod-mode` |  | Edit this buffer as Go Module. |
| `go-mode` |  | Edit this buffer as Go. |
| `go-work-mode` |  | Edit this buffer as Go Workspace. |
| `javascript-mode` |  | Edit this buffer as JavaScript. |
| `jsdoc-mode` |  | Edit this buffer as JSDoc. |
| `json-mode` |  | Edit this buffer as JSON. |
| `jsonc-mode` |  | Edit this buffer as JSON with Comments. |
| `markdown-mode` |  | Edit this buffer as Markdown. |
| `image-mode` |  | Show this buffer as a picture. |
| `python-mode` |  | Edit this buffer as Python. |
| `regex-mode` |  | Edit this buffer as Regular Expression. |
| `sh-mode` |  | Edit this buffer as Shell. |
| `tsx-mode` |  | Edit this buffer as TSX. |
| `typescript-mode` |  | Edit this buffer as TypeScript. |
| `yaml-mode` |  | Edit this buffer as YAML. |
| `server-changes-mode` |  | Edit this buffer as Changes. |
| `dired-mode` |  | Show this buffer as a directory listing. |
| `wdired-mode` |  | Show this buffer as a directory listing whose names are being edited. |
| `explorer-mode` |  | Show this buffer as the directory explorer. |

## Helix's languages

The other languages Helix knows each have a mode, whose grammar is built the first time
it is wanted: see [syntax](syntax.md#helixs-languages).

<!-- helix-catalogue: start -->
| Command | Keys | What it does |
|---|---|---|
| `sway-mode` |  | Edit this buffer as Sway. |
| `awk-mode` |  | Edit this buffer as AWK. |
| `protobuf-mode` |  | Edit this buffer as Protobuf. |
| `textproto-mode` |  | Edit this buffer as Textproto. |
| `eiffel-mode` |  | Edit this buffer as Eiffel. |
| `elixir-mode` |  | Edit this buffer as Elixir. |
| `fennel-mode` |  | Edit this buffer as Fennel. |
| `fish-mode` |  | Edit this buffer as Fish. |
| `flatbuffers-mode` |  | Edit this buffer as Flatbuffers. |
| `mint-mode` |  | Edit this buffer as Mint. |
| `mojo-mode` |  | Edit this buffer as Mojo. |
| `janet-mode` |  | Edit this buffer as Janet. |
| `json-ld-mode` |  | Edit this buffer as Json Ld. |
| `json5-mode` |  | Edit this buffer as Json5. |
| `crystal-mode` |  | Edit this buffer as Crystal. |
| `c-sharp-mode` |  | Edit this buffer as C Sharp. |
| `c3-mode` |  | Edit this buffer as C3. |
| `cel-mode` |  | Edit this buffer as CEL. |
| `spicedb-mode` |  | Edit this buffer as Spicedb. |
| `gotmpl-mode` |  | Edit this buffer as Gotmpl. |
| `go-format-string-mode` |  | Edit this buffer as Go Format String. |
| `jsx-mode` |  | Edit this buffer as JSX. |
| `typespec-mode` |  | Edit this buffer as Typespec. |
| `scss-mode` |  | Edit this buffer as SCSS. |
| `less-mode` |  | Edit this buffer as Less. |
| `htmldjango-mode` |  | Edit this buffer as Htmldjango. |
| `nickel-mode` |  | Edit this buffer as Nickel. |
| `nix-mode` |  | Edit this buffer as Nix. |
| `ruby-mode` |  | Edit this buffer as Ruby. |
| `rshtml-mode` |  | Edit this buffer as Rshtml. |
| `php-mode` |  | Edit this buffer as PHP. |
| `php-only-mode` |  | Edit this buffer as Php Only. |
| `blade-mode` |  | Edit this buffer as Blade. |
| `twig-mode` |  | Edit this buffer as Twig. |
| `latex-mode` |  | Edit this buffer as Latex. |
| `bibtex-mode` |  | Edit this buffer as Bibtex. |
| `lean-mode` |  | Edit this buffer as Lean. |
| `lpf-mode` |  | Edit this buffer as LPF. |
| `julia-mode` |  | Edit this buffer as Julia. |
| `java-mode` |  | Edit this buffer as Java. |
| `smali-mode` |  | Edit this buffer as Smali. |
| `ledger-mode` |  | Edit this buffer as Ledger. |
| `beancount-mode` |  | Edit this buffer as Beancount. |
| `ocaml-mode` |  | Edit this buffer as Ocaml. |
| `ocaml-interface-mode` |  | Edit this buffer as Ocaml Interface. |
| `dune-mode` |  | Edit this buffer as Dune. |
| `lua-mode` |  | Edit this buffer as Lua. |
| `luap-mode` |  | Edit this buffer as Luap. |
| `lua-format-string-mode` |  | Edit this buffer as Lua Format String. |
| `teal-mode` |  | Edit this buffer as Teal. |
| `svelte-mode` |  | Edit this buffer as Svelte. |
| `nestedtext-mode` |  | Edit this buffer as Nestedtext. |
| `haskell-mode` |  | Edit this buffer as Haskell. |
| `haskell-persistent-mode` |  | Edit this buffer as Haskell Persistent. |
| `haskell-literate-mode` |  | Edit this buffer as Haskell Literate. |
| `purescript-mode` |  | Edit this buffer as Purescript. |
| `zig-mode` |  | Edit this buffer as Zig. |
| `picat-mode` |  | Edit this buffer as Picat. |
| `prolog-mode` |  | Edit this buffer as Prolog. |
| `tsq-mode` |  | Edit this buffer as TSQ. |
| `cmake-mode` |  | Edit this buffer as Cmake. |
| `make-mode` |  | Edit this buffer as Make. |
| `glsl-mode` |  | Edit this buffer as GLSL. |
| `penrose-mode` |  | Edit this buffer as Penrose. |
| `perl-mode` |  | Edit this buffer as Perl. |
| `embedded-perl-mode` |  | Edit this buffer as Embedded Perl. |
| `pod-mode` |  | Edit this buffer as Pod. |
| `racket-mode` |  | Edit this buffer as Racket. |
| `common-lisp-mode` |  | Edit this buffer as Common Lisp. |
| `wesl-mode` |  | Edit this buffer as Wesl. |
| `wgsl-mode` |  | Edit this buffer as WGSL. |
| `llvm-mode` |  | Edit this buffer as LLVM. |
| `llvm-mir-mode` |  | Edit this buffer as Llvm Mir. |
| `llvm-mir-yaml-mode` |  | Edit this buffer as Llvm Mir Yaml. |
| `tablegen-mode` |  | Edit this buffer as Tablegen. |
| `mail-mode` |  | Edit this buffer as Mail. |
| `markdown-rustdoc-mode` |  | Edit this buffer as Markdown Rustdoc. |
| `djot-mode` |  | Edit this buffer as Djot. |
| `scala-mode` |  | Edit this buffer as Scala. |
| `dockerfile-mode` |  | Edit this buffer as Dockerfile. |
| `docker-compose-mode` |  | Edit this buffer as Docker Compose. |
| `git-notes-mode` |  | Edit this buffer as Git Notes. |
| `github-action-mode` |  | Edit this buffer as Github Action. |
| `git-rebase-mode` |  | Edit this buffer as Git Rebase. |
| `git-config-mode` |  | Edit this buffer as Git Config. |
| `git-attributes-mode` |  | Edit this buffer as Git Attributes. |
| `git-ignore-mode` |  | Edit this buffer as Git Ignore. |
| `graphql-mode` |  | Edit this buffer as Graphql. |
| `elm-mode` |  | Edit this buffer as ELM. |
| `iex-mode` |  | Edit this buffer as Iex. |
| `rescript-mode` |  | Edit this buffer as Rescript. |
| `erlang-mode` |  | Edit this buffer as Erlang. |
| `kotlin-mode` |  | Edit this buffer as Kotlin. |
| `hcl-mode` |  | Edit this buffer as HCL. |
| `tfvars-mode` |  | Edit this buffer as Tfvars. |
| `org-mode` |  | Edit this buffer as Org. |
| `solidity-mode` |  | Edit this buffer as Solidity. |
| `gleam-mode` |  | Edit this buffer as Gleam. |
| `quarto-mode` |  | Edit this buffer as Quarto. |
| `ron-mode` |  | Edit this buffer as RON. |
| `robot-mode` |  | Edit this buffer as Robot. |
| `r-mode` |  | Edit this buffer as R. |
| `rmarkdown-mode` |  | Edit this buffer as Rmarkdown. |
| `swift-mode` |  | Edit this buffer as Swift. |
| `erb-mode` |  | Edit this buffer as Erb. |
| `ejs-mode` |  | Edit this buffer as Ejs. |
| `eex-mode` |  | Edit this buffer as Eex. |
| `heex-mode` |  | Edit this buffer as Heex. |
| `sql-mode` |  | Edit this buffer as SQL. |
| `gdscript-mode` |  | Edit this buffer as Gdscript. |
| `godot-resource-mode` |  | Edit this buffer as Godot Resource. |
| `nu-mode` |  | Edit this buffer as Nu. |
| `vala-mode` |  | Edit this buffer as Vala. |
| `hare-mode` |  | Edit this buffer as Hare. |
| `devicetree-mode` |  | Edit this buffer as Devicetree. |
| `cairo-mode` |  | Edit this buffer as Cairo. |
| `cpon-mode` |  | Edit this buffer as Cpon. |
| `odin-mode` |  | Edit this buffer as Odin. |
| `meson-mode` |  | Edit this buffer as Meson. |
| `ssh_client_config-mode` |  | Edit this buffer as Ssh Client Config. |
| `v-mode` |  | Edit this buffer as V. |
| `verilog-mode` |  | Edit this buffer as Verilog. |
| `systemverilog-mode` |  | Edit this buffer as Systemverilog. |
| `edoc-mode` |  | Edit this buffer as Edoc. |
| `openscad-mode` |  | Edit this buffer as Openscad. |
| `prisma-mode` |  | Edit this buffer as Prisma. |
| `clojure-mode` |  | Edit this buffer as Clojure. |
| `starlark-mode` |  | Edit this buffer as Starlark. |
| `elvish-mode` |  | Edit this buffer as Elvish. |
| `idris-mode` |  | Edit this buffer as Idris. |
| `fortran-mode` |  | Edit this buffer as Fortran. |
| `ungrammar-mode` |  | Edit this buffer as Ungrammar. |
| `dot-mode` |  | Edit this buffer as Dot. |
| `cue-mode` |  | Edit this buffer as CUE. |
| `slang-mode` |  | Edit this buffer as Slang. |
| `slint-mode` |  | Edit this buffer as Slint. |
| `task-mode` |  | Edit this buffer as Task. |
| `xit-mode` |  | Edit this buffer as Xit. |
| `esdl-mode` |  | Edit this buffer as Esdl. |
| `pascal-mode` |  | Edit this buffer as Pascal. |
| `sml-mode` |  | Edit this buffer as SML. |
| `jsonnet-mode` |  | Edit this buffer as Jsonnet. |
| `ada-mode` |  | Edit this buffer as Ada. |
| `astro-mode` |  | Edit this buffer as Astro. |
| `bass-mode` |  | Edit this buffer as Bass. |
| `wat-mode` |  | Edit this buffer as WAT. |
| `wast-mode` |  | Edit this buffer as WAST. |
| `d-mode` |  | Edit this buffer as D. |
| `vhs-mode` |  | Edit this buffer as Vhs. |
| `kdl-mode` |  | Edit this buffer as KDL. |
| `xml-mode` |  | Edit this buffer as XML. |
| `dtd-mode` |  | Edit this buffer as DTD. |
| `wit-mode` |  | Edit this buffer as WIT. |
| `systemd-mode` |  | Edit this buffer as Systemd. |
| `ini-mode` |  | Edit this buffer as INI. |
| `inko-mode` |  | Edit this buffer as Inko. |
| `bicep-mode` |  | Edit this buffer as Bicep. |
| `qml-mode` |  | Edit this buffer as QML. |
| `mermaid-mode` |  | Edit this buffer as Mermaid. |
| `matlab-mode` |  | Edit this buffer as Matlab. |
| `ponylang-mode` |  | Edit this buffer as Ponylang. |
| `dhall-mode` |  | Edit this buffer as Dhall. |
| `sage-mode` |  | Edit this buffer as Sage. |
| `msbuild-mode` |  | Edit this buffer as Msbuild. |
| `pem-mode` |  | Edit this buffer as PEM. |
| `passwd-mode` |  | Edit this buffer as Passwd. |
| `hosts-mode` |  | Edit this buffer as Hosts. |
| `uxntal-mode` |  | Edit this buffer as Uxntal. |
| `yuck-mode` |  | Edit this buffer as Yuck. |
| `prql-mode` |  | Edit this buffer as PRQL. |
| `po-mode` |  | Edit this buffer as PO. |
| `nasm-mode` |  | Edit this buffer as NASM. |
| `gas-mode` |  | Edit this buffer as Gas. |
| `rst-mode` |  | Edit this buffer as RST. |
| `capnp-mode` |  | Edit this buffer as Capnp. |
| `smithy-mode` |  | Edit this buffer as Smithy. |
| `hdl-mode` |  | Edit this buffer as Hdl. |
| `vhdl-mode` |  | Edit this buffer as Vhdl. |
| `rego-mode` |  | Edit this buffer as Rego. |
| `nim-mode` |  | Edit this buffer as Nim. |
| `cabal-mode` |  | Edit this buffer as Cabal. |
| `hurl-mode` |  | Edit this buffer as Hurl. |
| `markdoc-mode` |  | Edit this buffer as Markdoc. |
| `opencl-mode` |  | Edit this buffer as Opencl. |
| `just-mode` |  | Edit this buffer as Just. |
| `gn-mode` |  | Edit this buffer as GN. |
| `blueprint-mode` |  | Edit this buffer as Blueprint. |
| `forth-mode` |  | Edit this buffer as Forth. |
| `fsharp-mode` |  | Edit this buffer as Fsharp. |
| `t32-mode` |  | Edit this buffer as T32. |
| `webc-mode` |  | Edit this buffer as Webc. |
| `typst-mode` |  | Edit this buffer as Typst. |
| `nunjucks-mode` |  | Edit this buffer as Nunjucks. |
| `jinja-mode` |  | Edit this buffer as Jinja. |
| `jjconfig-mode` |  | Edit this buffer as Jjconfig. |
| `jjdescription-mode` |  | Edit this buffer as Jjdescription. |
| `jjrevset-mode` |  | Edit this buffer as Jjrevset. |
| `jjtemplate-mode` |  | Edit this buffer as Jjtemplate. |
| `miseconfig-mode` |  | Edit this buffer as Miseconfig. |
| `jq-mode` |  | Edit this buffer as JQ. |
| `wren-mode` |  | Edit this buffer as Wren. |
| `unison-mode` |  | Edit this buffer as Unison. |
| `todotxt-mode` |  | Edit this buffer as Todotxt. |
| `strace-mode` |  | Edit this buffer as Strace. |
| `gemini-mode` |  | Edit this buffer as Gemini. |
| `agda-mode` |  | Edit this buffer as Agda. |
| `templ-mode` |  | Edit this buffer as Templ. |
| `dbml-mode` |  | Edit this buffer as DBML. |
| `bitbake-mode` |  | Edit this buffer as Bitbake. |
| `log-mode` |  | Edit this buffer as Log. |
| `hoon-mode` |  | Edit this buffer as Hoon. |
| `hocon-mode` |  | Edit this buffer as Hocon. |
| `koka-mode` |  | Edit this buffer as Koka. |
| `tolk-mode` |  | Edit this buffer as Tolk. |
| `tact-mode` |  | Edit this buffer as Tact. |
| `pkl-mode` |  | Edit this buffer as Pkl. |
| `groovy-mode` |  | Edit this buffer as Groovy. |
| `fidl-mode` |  | Edit this buffer as Fidl. |
| `powershell-mode` |  | Edit this buffer as Powershell. |
| `ld-mode` |  | Edit this buffer as LD. |
| `hy-mode` |  | Edit this buffer as Hy. |
| `hyprlang-mode` |  | Edit this buffer as Hyprlang. |
| `tcl-mode` |  | Edit this buffer as TCL. |
| `supercollider-mode` |  | Edit this buffer as Supercollider. |
| `rpmspec-mode` |  | Edit this buffer as Rpmspec. |
| `pkgbuild-mode` |  | Edit this buffer as Pkgbuild. |
| `helm-mode` |  | Edit this buffer as Helm. |
| `glimmer-mode` |  | Edit this buffer as Glimmer. |
| `ohm-mode` |  | Edit this buffer as Ohm. |
| `earthfile-mode` |  | Edit this buffer as Earthfile. |
| `adl-mode` |  | Edit this buffer as Adl. |
| `ldif-mode` |  | Edit this buffer as Ldif. |
| `xtc-mode` |  | Edit this buffer as XTC. |
| `move-mode` |  | Edit this buffer as Move. |
| `pest-mode` |  | Edit this buffer as Pest. |
| `elisp-mode` |  | Edit this buffer as Elisp. |
| `gjs-mode` |  | Edit this buffer as Gjs. |
| `gts-mode` |  | Edit this buffer as Gts. |
| `gherkin-mode` |  | Edit this buffer as Gherkin. |
| `thrift-mode` |  | Edit this buffer as Thrift. |
| `circom-mode` |  | Edit this buffer as Circom. |
| `snakemake-mode` |  | Edit this buffer as Snakemake. |
| `cylc-mode` |  | Edit this buffer as Cylc. |
| `quint-mode` |  | Edit this buffer as Quint. |
| `spade-mode` |  | Edit this buffer as Spade. |
| `amber-mode` |  | Edit this buffer as Amber. |
| `koto-mode` |  | Edit this buffer as Koto. |
| `gpr-mode` |  | Edit this buffer as Gpr. |
| `vento-mode` |  | Edit this buffer as Vento. |
| `nginx-mode` |  | Edit this buffer as Nginx. |
| `codeql-mode` |  | Edit this buffer as Codeql. |
| `gren-mode` |  | Edit this buffer as Gren. |
| `ghostty-mode` |  | Edit this buffer as Ghostty. |
| `tera-mode` |  | Edit this buffer as Tera. |
| `fga-mode` |  | Edit this buffer as Fga. |
| `csv-mode` |  | Edit this buffer as CSV. |
| `yara-mode` |  | Edit this buffer as Yara. |
| `ink-mode` |  | Edit this buffer as Ink. |
| `sourcepawn-mode` |  | Edit this buffer as Sourcepawn. |
| `vim-mode` |  | Edit this buffer as Vim. |
| `tlaplus-mode` |  | Edit this buffer as Tlaplus. |
| `werk-mode` |  | Edit this buffer as Werk. |
| `debian-mode` |  | Edit this buffer as Debian. |
| `pug-mode` |  | Edit this buffer as Pug. |
| `dunstrc-mode` |  | Edit this buffer as Dunstrc. |
| `rust-format-args-mode` |  | Edit this buffer as Rust Format Args. |
| `rust-format-args-macro-mode` |  | Edit this buffer as Rust Format Args Macro. |
| `clarity-mode` |  | Edit this buffer as Clarity. |
| `alloy-mode` |  | Edit this buffer as Alloy. |
| `luau-mode` |  | Edit this buffer as Luau. |
| `caddyfile-mode` |  | Edit this buffer as Caddyfile. |
| `properties-mode` |  | Edit this buffer as Properties. |
| `robots.txt-mode` |  | Edit this buffer as Robots Txt. |
| `pip-requirements-mode` |  | Edit this buffer as Pip Requirements. |
| `kconfig-mode` |  | Edit this buffer as Kconfig. |
| `doxyfile-mode` |  | Edit this buffer as Doxyfile. |
| `cross-config-mode` |  | Edit this buffer as Cross Config. |
| `git-cliff-config-mode` |  | Edit this buffer as Git Cliff Config. |
| `cython-mode` |  | Edit this buffer as Cython. |
| `shellcheckrc-mode` |  | Edit this buffer as Shellcheckrc. |
| `strictdoc-mode` |  | Edit this buffer as Strictdoc. |
| `docker-bake-mode` |  | Edit this buffer as Docker Bake. |
| `gitlab-ci-mode` |  | Edit this buffer as Gitlab Ci. |
| `wikitext-mode` |  | Edit this buffer as Wikitext. |
| `slisp-mode` |  | Edit this buffer as Slisp. |
| `nearley-mode` |  | Edit this buffer as Nearley. |
| `kcl-mode` |  | Edit this buffer as Kcl. |
| `bovex-mode` |  | Edit this buffer as Bovex. |
| `haxe-mode` |  | Edit this buffer as Haxe. |
| `basic-mode` |  | Edit this buffer as Basic. |
| `freebasic-mode` |  | Edit this buffer as Freebasic. |
| `scfg-mode` |  | Edit this buffer as Scfg. |
| `sgf-mode` |  | Edit this buffer as Sgf. |
| `ripple-mode` |  | Edit this buffer as Ripple. |
| `woodpecker-ci-mode` |  | Edit this buffer as Woodpecker Ci. |
| `chuck-mode` |  | Edit this buffer as Chuck. |
| `qmv-mode` |  | Edit this buffer as Qmv. |
| `klog-mode` |  | Edit this buffer as Klog. |
| `styx-mode` |  | Edit this buffer as Styx. |
| `tilt-mode` |  | Edit this buffer as Tilt. |
| `gnuplot-mode` |  | Edit this buffer as Gnuplot. |
| `ebnf-mode` |  | Edit this buffer as Ebnf. |
| `drools-mode` |  | Edit this buffer as Drools. |
| `proverif-mode` |  | Edit this buffer as Proverif. |
| `ptx-mode` |  | Edit this buffer as Ptx. |
| `tql-mode` |  | Edit this buffer as Tql. |
| `moonbit-mode` |  | Edit this buffer as Moonbit. |
| `concerto-mode` |  | Edit this buffer as Concerto. |
| `puppet-mode` |  | Edit this buffer as Puppet. |
| `p-mode` |  | Edit this buffer as P. |
| `xwiki-mode` |  | Edit this buffer as Xwiki. |
| `varlink-mode` |  | Edit this buffer as Varlink. |
| `metamath-mode` |  | Edit this buffer as Metamath. |
| `batch-mode` |  | Edit this buffer as Batch. |
<!-- helix-catalogue: end -->

## Help

[Help](help.md) opens in the `*help*` buffer; `C-h C-h` opens its [menu](menus.md). The keys from `RET` on work only there, except `C-c C-d`, which is for Scheme buffers.

| Command | Keys | What it does |
|---|---|---|
| `describe-function` | `C-h f`, `SPC h f` | Describe a function or command chosen by name: what it takes and does, and an example. |
| `describe-command` | `C-h x`, `SPC h x` | Describe a command chosen by name: what it does, its keys and an example. |
| `describe-key` | `C-h k`, `SPC h k` | Describe the command that a key sequence runs, typed after this one. |
| `apropos` | `C-h a` | List the commands and functions whose name or description mentions what is typed. |
| `apropos-command` |  | List the commands whose name or description mentions what is typed. |
| `help-menu` | `C-h C-h` | Choose from a menu what to ask help about. |
| `help-open-source` | `o` | In help, open the file where the command or function whose name is at the cursor is defined, at that line. Vyne's own files open as copies that cannot be changed. |
| `describe-mode` | `?`, `C-h m`, `SPC h m` | Describe the modes on in the buffer and list the keys each binds. After C-u, describe a mode chosen by name. |
| `describe-bindings` | `C-h b`, `SPC h b` | List the keys in effect in the buffer and the commands they run, except those of prompts and searches. |
| `describe-variable` | `C-h v`, `SPC h v` | Describe a setting chosen by name: what it is, its value and how to change it. |
| `describe-at-cursor` | `C-c c k`, `C-h p`, `K` | Show what is at the cursor in a box beside it, until the next key: what a language server says of it, or else what help says of the name. |
| `describe-symbol-at-point` | `C-h .` | Describe the command or function whose name is at the cursor. In a buffer a language server serves, show what the server says of what is at the cursor. |
| `help-mode` |  | Read what help says. |
| `follow-text-link` |  | Run the command of the link at the cursor, in a text written with set-linked-text!. |
| `help-follow` | `RET` | In help, describe the command or function whose name is at the cursor. |
| `help-source` | `s` | In help, show the source of the command or function whose name is at the cursor. |
| `help-back` | `l` | Go back to the page help showed before this one. |
| `help-forward` | `r` | Go forward again to the page gone back from. |
| `help-quit` | `q` | Leave help: close a window made for it, or show what the window showed before. |
| `apply-server-changes` | `C-c C-c` | Make the changes of a language server that were shown to you, in the buffer *server changes*, if the text is still as it was. |
| `discard-server-changes` | `C-c C-k` | Drop the changes of a language server that were shown to you. |
| `next-diff` | `M-n`, `n` | Go to the heading of the next changed part of a diff, going round at the end. M-n in the buffer *server changes* and in a .diff file. |
| `previous-diff` | `M-p`, `p` | Go to the changed part of a diff before the cursor, going round at the start. M-p in the buffer *server changes* and in a .diff file. |
| `recent-keys-mode` |  | Read the keys pressed lately and the commands they ran. |
| `toggle-diff-section` | `TAB` | Fold away what is under the heading of a diff at or above the cursor, or show it again: one changed part, or on a file's heading the whole file. TAB in the buffer *server changes*, where a click on a heading does the same. |
| `toggle-diff-compact` | `C-c C-f` | Make a diff compact, by folding away every changed part under its heading, or if anything is folded show all of it again. C-c C-f in the buffer *server changes*. |
| `describe-call` | `C-c C-d` | Describe the function whose call is being typed at the cursor. |
| `markdown-preview` | `C-c C-p` | Show the Markdown of this buffer formatted, in another window, and again each time the buffer is saved. |
| `markdown-preview-mode` |  | Read Markdown formatted. |
| `view-recent-keys` | `C-h l` | Show the last three hundred keys pressed and the commands they ran, as they are pressed. Keys typed into a password prompt are left out. |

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
| `query-replace` | `M-%` | Replace the matches of some text with another, asking about each: y or SPC replaces it, n or DEL leaves it, ! replaces this and all the rest, . replaces this and stops, ^ goes back to the match before, u takes back the last replacement, q or RET stops. With a region, only in it. C-g stops with nothing changed. |
| `query-replace-begin` |  | Start stepping through the matches. |
| `query-replace-key` |  | Take the answer to a question of query-replace. |
| `query-replace-pattern` |  | Take the text to replace. |
| `query-replace-regexp` | `C-M-%` | Replace the matches of a regular expression with a text in which \& is what was matched and \1 to \9 are its groups, asking about each as query-replace does. |
| `occur` | `M-s o` | List the lines of the buffer that a regular expression you type matches; with text selected, that text is there to begin with. Capitals count only if you type one. |
| `occur-mode` |  | Show this buffer as a list of the lines of another that match. |
| `occur-open` | `RET` | Go to this line of the list in its buffer. |
| `occur-open-other-window` | `o` | Show this line of the list in its buffer, in another window. |
| `occur-refresh` | `g` | List again the lines that match, as the buffer is now. |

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

## Spelling

[Spelling](spelling.md) underlines the words in sight that a dictionary lacks.

| Command | Keys | What it does |
|---|---|---|
| `next-misspelling` | `M-g w`, `] s` | Go to the next word the dictionary lacks in this buffer, going round at the end, and say it. |
| `previous-misspelling` | `M-g W`, `[ s` | Go to the misspelled word before the cursor, going round at the start, and say it. |
| `spell-add-word` | `z g` | Keep the misspelled word at the cursor, or the next on its line, in your dictionary, which is a file in Vyne's state directory, so that it is right from now on in every buffer and run. |
| `spell-correct` | `M-$`, `z =` | Choose what to put in place of the misspelled word at the cursor, or the next on its line, or add it to the dictionary, or ignore it. |
| `spell-ignore-word` | `z G` | Accept the misspelled word at the cursor, or the next on its line, until Vyne stops, without keeping it. |
| `toggle-spell-check` |  | Check the spelling of this buffer as you pause, or stop. What is checked and in which language are the settings spell-scopes and spell-language. |

## Notes

[Notes](notes.md) are a folder of Markdown files linked by `[[wiki links]]`; [the agenda](agenda.md) lists their dated headings.

| Command | Keys | What it does |
|---|---|---|
| `backlinks-mode` |  | Show this buffer as the list of the notes that link to the note beside it. |
| `notes-backlink-open` |  | Open the note the cursor is on in the list of backlinks, at the line that links, in another window. |
| `notes-backlinks` | `C-c n b` | Show the notes that link to the note in this buffer in a panel at the right, which follows the note you go to; RET opens the one the cursor is on, at the line that links. |
| `notes-bracket` | `[` | Type [ as usual; typing a second one, making [[, asks which note to link to and completes the link. |
| `notes-enter` | `RET` | In a Markdown buffer drawn as it reads, follow the link at the cursor as notes-follow does, and else break the line. |
| `notes-find` | `C-c n f` | Choose a note by its title or alias to open it; a name that is no note's makes the note, with its name as its first line. |
| `notes-follow` | `C-c C-o` | Open the note the `[[link]]` at the cursor names, at its heading if it names one, and make the note if there is none; a `[text](file.md)` link opens that file. |
| `%notes-found` |  | Open the note chosen, or make the one named. |
| `notes-insert-link` | `C-c n l` | Choose a note, or name a new one, and write a [[link]] to it at the cursor. |
| `%notes-linked` |  | Write the link to the note chosen. |
| `notes-rebuild-index` |  | Throw the index of the notes away and build it again from the files, which is what a machine that has only the folder does by itself. |
| `%notes-rebuilt` |  | Say how many notes the index has. |
| `%notes-reindexed` |  | Show the backlinks as the index of the notes now has them. |
| `notes-search` | `C-c n s` | Search the text of every note as you type, to open the note at the line that matches. |
| `%notes-searched` |  | Open the note at the line that matches. |
| `%agenda-dated` |  | Set the date typed. |
| `%agenda-edit` |  | Make the edit the agenda asked for in this buffer, and save it. |
| `agenda` | `C-c n a` | Show the agenda: the headings of your notes and Org files that have a state or a SCHEDULED or DEADLINE date, by day for a week, with deadlines near and late and scheduled items missed on today's list, and the outline of the file of the one at the cursor beside them. t changes its state, s its schedule, d its deadline, TAB folds its heading in the outline, f and b go to the next and the earlier week, . to today, RET opens the heading, g reads again and q closes. It follows changes of the files. |
| `agenda-deadline` | `d` | Ask for the date the heading of the item the cursor is on is due, as notes-deadline does, and write it in its file, which is saved. |
| `agenda-fold` | `TAB` | Open or fold the heading of the item the cursor is on in the outline beside the list. |
| `agenda-mode` |  | Show this buffer as the agenda. |
| `agenda-next-week` | `f` | Show the next week in the agenda. |
| `agenda-open` |  | Open the heading of the item the cursor is on in its file, in another window. |
| `agenda-previous-week` | `b` | Show the week before in the agenda. |
| `agenda-refresh` | `g` | Read the files of the agenda again. |
| `agenda-schedule` | `s` | Ask for the date the heading of the item the cursor is on is scheduled on, as notes-schedule does, and write it in its file, which is saved. |
| `agenda-select` |  | Show the outline of the file of the item the cursor moved to. |
| `agenda-state` | `t` | Change the state of the heading of the item the cursor is on to the next of todo-keywords, in its file, which is saved. |
| `agenda-today` | `.` | Show the week of today in the agenda. |
| `notes-deadline` | `C-c C-d` | Ask for the date a heading is due and write it under the heading as DEADLINE: <2026-12-10 Thu>; if it has a date, an empty answer removes it. The date is read as notes-schedule reads it. |
| `notes-schedule` | `C-c C-s` | Ask for the date a heading is scheduled on and write it under the heading as SCHEDULED: <2026-12-10 Thu>; if it has a date, an empty answer removes it. The date is read as you type it and shown as it will be written: 6pm monday, 06:00 21/12, 12/12, tomorrow noon, in 2 weeks, next friday, 21 dec, +3d or 2026-12-10, with a time, a span of time (9-10:30am) and a repeater (+1w) where you want them. |
| `notes-todo-cycle` | `C-c C-t` | Change the state of the heading the cursor is in to the next of todo-keywords: none, TODO, NEXT, DONE and none again. It works in notes and in Org files. |

## HTTP client

The [HTTP client](http-client.md) sends the requests of `.http` and `.rest` files and shows the response in a panel.

| Command | Keys | What it does |
|---|---|---|
| `%http-add-variable-named` |  | Ask where the variable being added goes. |
| `%http-add-variable-replace` |  | Replace the variable's value, if it was said yes. |
| `%http-add-variable-to` |  | Add the variable to the place chosen. |
| `%http-device-code` |  | Show the code to sign in with on another device, and wait for that sign-in. |
| `%http-done` |  | Show the response of a request that was sent. |
| `%http-environment-set` |  | Use the environment that was chosen for this .http file. |
| `%http-response-overwrite` |  | Replace the file the body was to be saved to, if it was said yes. |
| `%http-response-saved` |  | Write the response's body to the file that was asked for. |
| `%http-signed-in` |  | Send the request that waited for a sign-in, once the sign-in has ended. |
| `http-add-variable` | `C-c C-v` | Make the selected value, or with none the value of the header or @name = value on the cursor's line, a variable: name it, choose where it goes (a .env file, which most projects leave out of Git, or an environment of http-client.env.json, made if missing), and {{name}} takes its place. A name that has a value there is replaced only if you say so. |
| `http-copy-as-curl` | `C-c C-k` | Copy the request the cursor is in as a curl command, with its variables filled in and its secrets in it. |
| `http-environment` | `C-c C-e` | Choose the environment of this .http file: one of those in the http-client.env.json beside it, or a .env.NAME file beside it, whose variables fill {{name}} (those of $shared and of .env are always there, and the .env files win over the JSON). Variables the file defines with @name = value win over the environment's. |
| `http-environment-file` | `C-c C-n` | Open the http-client.env.json beside this .http file, first writing one with $shared, dev and prod if there is none. Keep secrets in .env files beside it instead, which most projects leave out of Git. |
| `http-history` |  | List the requests sent from .http files, newest first, with their status and time: RET shows the response kept of one in the panel, d compares it with the one before, o opens the request in its file. The list keeps the method, the URL as written without its query, the status and the time, never a header, a body or the value of a variable; the responses are kept, masked, beside their files (see http-keep-responses). |
| `http-history-compare` | `d` | Compare the response kept of the request the cursor is on in the history with the one kept before it of the same request (the same method, URL as written and file), as a diff. |
| `http-history-mode` |  | The requests sent from .http files, newest first: RET shows the response kept of one, d compares it with the one kept before it of the same request, o opens the request in its file, g lists them again, q leaves. |
| `http-history-open` | `o` | Open the request the cursor is on in the history in its file, in another window. |
| `http-history-refresh` | `g` | List the requests sent from .http files again, with those sent since. |
| `http-history-show` | `RET` | Show in the response panel the response kept of the request the cursor is on in the history, as it came, its secrets masked. |
| `http-mode` |  | Write requests to send: a request line, headers, a blank line and a body, with ### between requests. C-c C-c sends the one at the cursor. |
| `http-next-request` | `M-n` | Move to the request line of the next request in this .http file. |
| `http-previous-request` | `M-p` | Move to the request line of the request before the cursor in this .http file. |
| `http-response-copy-as-curl` | `c` | Copy the request of the response in the panel as a curl command, with its secrets in it. |
| `http-response-copy-line` | `y` | Copy the line of the response panel at the cursor, as it is shown: what is masked stays masked unless v has shown it. |
| `http-response-fold` | `TAB` | Fold the headers of the response in the panel, or open them. |
| `http-response-mode` |  | Keys of the response panel: TAB folds the headers, w saves the body, r sends the request again, c copies it as curl, v shows what is masked, y copies the line at the cursor, o opens the response as text, j and k move, q leaves. |
| `http-response-next-line` | `j` | Move the cursor of the response panel down a line; j with Evil on. |
| `http-response-open` | `o` | Open the last response as text in a buffer, the whole body and every header, to search, select and copy in as in any buffer; masked as the panel is, unless v has shown it. |
| `http-response-panel` | `C-c C-r` | Go to the response panel, showing the last response; its keys are TAB, w, r, c, v, y, o, j, k and q. |
| `http-response-previous-line` | `k` | Move the cursor of the response panel up a line; k with Evil on. |
| `http-response-resend` | `r` | Send the request of the response in the panel again, as it was sent. |
| `http-response-reveal` | `v` | Show what the response panel masks (the values of Authorization and Cookie headers, and of your environment) as it is, or mask it again. |
| `http-response-save` | `w` | Ask for a file and write the body of the response in the panel to it, exactly as it came; one that exists is replaced only after you say yes. |
| `http-response-text-mode` |  | The last response as text, to search, select and copy in: q leaves. |
| `http-send` | `C-c C-c` | Send the request the cursor is in, in an .http file, and show the response in a panel. The editor does not wait: the request is given up after http-timeout seconds. Only https URLs, and http to this machine, are asked. |
| `http-send-all` | `C-c C-a` | Send every request of this .http file one after another, showing each response in the panel in turn; one that fails is shown and the others still go. |
| `http-sign-out` |  | Forget the OAuth tokens of .http files, which are kept in memory only, and stop waiting for a sign-in: the next request that uses one signs in again. |

## Git

See [Git](git.md).

| Command | Keys | What it does |
|---|---|---|
| `next-change` | `C-x v ]`, `SPC g n`, `] c` | Go to the next lines changed since the last commit, going round at the end. In a diff, to its next changed part. |
| `previous-change` | `C-x v [`, `SPC g p`, `[ c` | Go to the changed lines before the cursor, going round at the start. In a diff, to the part before. |
| `show-change` | `C-x v =`, `SPC g d` | Show what the change on the cursor's line replaced, as a diff of the file in the last commit and that text with this change. |
| `revert-change` | `C-x v u`, `SPC g u` | Put back what the change on the cursor's line replaced. One undo takes it away again. |
| `git-change-mode` |  | Read what a change replaced. |
| `change-quit` | `q` | Close the window showing what a change replaced, or show what it showed before. |

## Compiling

[Compiling](processes.md) runs a command and goes to the errors it names.

| Command | Keys | What it does |
|---|---|---|
| `compile` | `C-x p c`, `SPC p c` | Ask for a command line and run it, in the project of this buffer or else its directory, showing its output in *compilation*, or in *2 compilation* and so on while one runs there; from a compilation's output, where it ran and in its place. With C-u, what is typed with i in the output is given it to read. Errors it names can be gone to with next-error. |
| `recompile` | `g` | Run a compilation again, in the directory and the buffer it ran in: the one whose output this is, or else the last. |
| `kill-compilation` | `k` | End the command running in this compilation's output, or else in the last one's, and everything it started. |
| `next-error` | `M-g e`, `] q` | Go to the place the next error of a compilation names: the one whose output this is, or else the last one run. |
| `previous-error` | `M-g E`, `[ q` | Go to the place the error before in a compilation names: the one whose output this is, or else the last one run. |
| `compilation-next-error` | `n` | Move to the next line of a compilation's output that names a place. |
| `compilation-previous-error` | `p` | Move to the line before that names a place in a compilation's output. |
| `compile-goto-error` | `RET` | Go to the place named on this line of a compilation's output, or on the first line after it that names one, in another window. |
| `compilation-mode` |  | Show this buffer as the output of a command, with its errors to go to. |

## Testing

[Testing](testing.md) runs the test at the cursor, a file's tests or the project's, and shows how each went.

| Command | Keys | What it does |
|---|---|---|
| `test-at-point` | `C-c t t` | Run the test the cursor is in, with the test runner of the project, and show how it went. |
| `test-file` | `C-c t f` | Run the tests of the file of this buffer, with the test runner of the project. |
| `test-go` |  | In the results of tests, go to the place a failure names, or else show the output of the run. |
| `test-next-failure` | `n` | In the results of tests, move to the next failure. |
| `test-output` | `o` | Show the output of the last run of tests, whose places next-error goes to. |
| `test-panel-mode` |  | Keys of the results of tests: RET goes to a failure, TAB shows or hides what it printed, n and p go to the next and previous failure, r runs again, R runs the failures again, o shows the output, q leaves. |
| `test-previous-failure` | `p` | In the results of tests, move to the failure before. |
| `test-project` | `C-c t p` | Run every test of the project, with its test runner: cargo test, pytest, npm test, vitest or jest, go test, dart test or flutter test, or one defined with define-test-runner!. |
| `test-rerun` | `C-c t r`, `r` | Run the last run of tests again, as it ran. |
| `test-rerun-failed` | `C-c t R`, `R` | Run only the tests that failed in the last run, where the test runner can. |
| `test-results` | `C-c t v` | Show the results of the last run of tests: a count of those that passed, failed and were ignored, and each with a mark, the failures with the place to go to and what they printed. |
| `test-toggle-output` |  | In the results of tests, show what a failure printed, or hide it again. TAB does it in the results. |

## Debugging

[Debugging](debugging.md) runs debug adapters, several at once.

| Command | Keys | What it does |
|---|---|---|
| `debug-start` | `C-c d d` | Choose a launch or attach configuration of this project and start debugging with it: the project's .vyne-launch.json and .vscode/launch.json, those declared with define-debug-configuration!, and one for each adapter of the buffer's major mode. |
| `debug-connect` | `C-c d c` | Attach to a debug adapter already listening on a host and port, on this machine or another, asking for host:port and the adapter it is. |
| `debug-restart` | `C-c d R`, `r` | Stop the debug session in focus and start the configuration this project ran last again. |
| `debug-stop` | `C-c d q`, `q` | End the debug session in focus. |
| `debug-continue` | `C-c d SPC`, `c` | Let the program in the session in focus run on. |
| `debug-pause` | `C-c d P` | Pause the program in the session in focus. |
| `debug-next` | `C-c d n`, `n` | Step over the line the session in focus stopped at. |
| `debug-step-in` | `C-c d i`, `i` | Step into what the line the session stopped at calls. |
| `debug-step-out` | `C-c d u`, `o` | Run until the function the session stopped in returns. |
| `debug-toggle-breakpoint` | `C-c d b` | Put a breakpoint on the cursor's line, or take away the one there. |
| `debug-conditional-breakpoint` | `C-c d B` | Put a breakpoint on the cursor's line that stops only where an expression holds. |
| `debug-log-point` | `C-c d l` | Put a log point on the cursor's line: a message, with expressions in braces, printed each time it is passed, without stopping. |
| `debug-exception-breakpoints` | `C-c d e` | Choose the exceptions to stop at in this project, as filters the adapter names, such as raised or uncaught, separated by spaces. |
| `debug-switch-session` | `C-c d s` | Choose the debug session of this project that commands act on. |
| `debug-switch-thread` | `C-c d t` | Choose the thread of the session in focus whose stack is shown and which steps act on, until the session stops again. |
| `debug-add-watch` | `C-c d w`, `w` | Watch an expression in this project: it is evaluated each time the session in focus stops, and shown in the debugging panel. |
| `debug-console` | `C-c d C` | Type expressions to the session in focus, one after another, as its debug console takes them: each is evaluated in the frame it stopped in, and it and what it came to are kept in the buffer *debug console name*. C-g ends the typing. |
| `debug-evaluate` | `C-c d :` | Evaluate an expression in the frame the session in focus stopped in, as its debug console does, and say what it came to. |
| `debug-panel` | `C-c d p` | Go to the debugging panel of this project, showing it if it is not: its sessions, the stack and variables of the one in focus, watches and breakpoints. |
| `debug-panel-mode` |  | Keys of the debugging panel: c continue, n over, i into, o out, r restart, q stop, w watch, 1 to 5 go to a section, C-g goes back to the code. |
| `debug-panel-sessions` | `1` | In the debugging panel, go to the sessions. |
| `debug-panel-stack` | `2` | In the debugging panel, go to the call stack. |
| `debug-panel-variables` | `3` | In the debugging panel, go to the variables. |
| `debug-panel-watches` | `4` | In the debugging panel, go to the watches. |
| `debug-panel-breakpoints` | `5` | In the debugging panel, go to the breakpoints. |
| `debug-panel-leave` | `C-g` | Go from the debugging panel back to the window of code you came from. |
| `debug-toggle-console` | `C-c d O` | Show the output of the debug session in focus in a panel at the bottom, or put that panel away if it shows it or the session's console. It comes back at the size it was closed with. |
| `debug-toggle-follow` | `C-c d f` | Turn following the output on or off, for this buffer of a session's output or console, or else the output of the session in focus: while on, as at first, its windows go to the end as text arrives; while off they stay where you are reading. |
| `debug-output` | `C-c d o` | Show the output of the debug session in focus: what the program and the adapter printed. |
| `flutter-hot-reload` | `C-c d r` | Hot reload the Flutter apps being debugged in this project. |
| `flutter-hot-restart` | `C-c d S` | Hot restart the Flutter apps being debugged in this project, losing their state. |
| `debug-focus-session` |  | In the debugging panel, put in focus the session of the row chosen. |
| `debug-thread-chosen` |  | Show the stack of the thread chosen, and step it. |
| `debug-go-to-frame` |  | In the debugging panel, go to the place of the frame of the row chosen, and show its variables. |
| `debug-go-to-breakpoint` |  | In the debugging panel, go to the breakpoint of the row chosen. |
| `debug-expand-variable` |  | In the debugging panel, ask the session in focus for the variables under the row opened. |
| `debug--stack` |  | Take the stack of a session that stopped. |
| `debug--trust` |  | Answer whether a project may run what it configures, then start the configuration. |
| `debug--scopes` |  | Take the scopes of a frame. |
| `debug--variables` |  | Take the variables under a row. |
| `debug--watch` |  | Take what a watch came to. |
| `debug--console` |  | Put what an expression came to in the console, and ask for the next. |
| `debug--threads` |  | Ask which of the threads a session listed to choose. |
| `debug--values` |  | Show the values of the locals of a stop at the ends of the lines near it. |

## Packages

See [packages](packages.md).

| Command | Keys | Does |
|---|---|---|
| `package-checked` |  | Show the packages that have a newer commit, or one that wants another API: what the task that asks the remotes runs. |
| `package-continue` |  | Fetch what a package being installed requires, after asking, and then install them together. |
| `package-disable` |  | Turn a package off in packages.lock, unless one that is on requires it, and take back its commands, keys and hooks at once; its functions and settings stay until Vyne restarts. Works in safe start, to get past a broken package. |
| `package-enable` |  | Turn a package on again, and load it. |
| `package-fetched` |  | Write down the packages a fetch brought: what the task that fetches them runs. |
| `package-install` |  | Fetch a package from a Git repository and add it to packages.lock, after asking. Give its name and address, then if wanted a branch or tag. It is loaded as soon as it is fetched. |
| `package-list` |  | Show every package: whether it is on, its commit, how it stands and where it is from. |
| `package-remove` |  | Take a package out of packages.lock, unless one that is on requires it, and take back its commands, keys and hooks at once; its functions and settings stay until Vyne restarts. package-rollback brings it back. |
| `package-rollback` |  | Put packages.lock back as it was before the last change to it. Doing it again redoes the change. |
| `package-sync` |  | Fetch the commits packages.lock names that are not here, after asking, and pin the lines that name none: how another machine gets the same packages. |
| `package-update` |  | Move a package, or all of them, to the newest commit of the branch or tag followed, after asking. package-rollback brings the old commits back. |
| `packages-mode` |  | Show this buffer as the list of packages. |

## Evil

These work while [Vim's way of editing](evil.md) is on, each in the states that page
names. `evil-mode` turns it on and off.

| Command | Keys | What it does |
|---|---|---|
| `compilation-end-input` | `C-c C-d` | Tell the command running in this compilation's output, or else in the last one's, that there is nothing more for it to read. |
| `compilation-send-input` | `i` | Ask for a line and give it, with a line break, to the command running in this compilation's output, or else in the last one's, showing it there too. The command must have been started with C-u C-x p c. |
| `evil-append` | `a` | Type after the cursor. |
| `evil-append-line` | `A` | Type at the end of the line. |
| `evil-arrive` |  | Go to the place a jump into another buffer was for. |
| `evil-backward-big-word` | `B` | Move back to the start of a word, where only blanks part words. |
| `evil-backward-big-word-end` | `g E` | Move back to the end of the word before, where only blanks part words. |
| `evil-backward-char` | `<left>`, `DEL`, `h` | Move left, no further than the start of the line. |
| `evil-backward-paragraph` | `{` | Move back to the empty line before a paragraph. |
| `evil-backward-sentence` | `(` | Move back to the start of a sentence. |
| `evil-backward-word` | `b` | Move back to the start of a word. |
| `evil-backward-word-end` | `g e` | Move back to the end of the word before. |
| `evil-big-word-end` | `E` | Move to the end of a word, where only blanks part words. |
| `evil-blank-above` | `[ SPC` | Put an empty line above the cursor's. |
| `evil-blank-below` | `] SPC` | Put an empty line below the cursor's. |
| `evil-block-append` | `A` | Type after the block on each of its lines. |
| `evil-block-insert` | `I` | Type before the block on each of its lines. |
| `evil-cancel` | `"`, `&`, `.`, `:`, `@`, `A`, `C-g`, `C`, `D`, `I`, `J`, `K`, `O`, `P`, `Q`, `R`, `S`, `V`, `X`, `Y`, `Z`, `\`, `m`, `o`, `p`, `r`, `s`, `v`, `x`, `z` | Give up the operator waiting, as a key it cannot take does. |
| `evil-change` | `c` | Delete what the motion after it covers and type in its place. |
| `evil-change-lines` | `C`, `R`, `S` | Delete the lines that are selected and type in their place. |
| `evil-change-to-end` | `C` | Delete to the end of the line and type there. |
| `evil-character-code` | `g a` | Say what the character at the cursor is by number. |
| `evil-close-brace` | `] }` | Move on to the } that holds the cursor. |
| `evil-close-fold` | `z c` | Fold away the part of the syntax or the fold made by hand at the cursor's line. |
| `evil-close-paren` | `] )` | Move on to the ) that holds the cursor. |
| `evil-column` | `\|` | Move to the column of a number on the line. |
| `evil-command-window-close` | `q` | Leave the command-line window for the buffer shown before. |
| `evil-command-window-mode` |  | Run again a command line or a search entered before, with RET. |
| `evil-command-window-run` | `RET` | Run the line of the command-line window in the buffer shown before. |
| `evil-comment` | `g c` | Make the lines the motion after it covers comments, or take their comments off. |
| `evil-cursor-on-each-line` | `C-x c l` | Put a cursor on every line that is selected, in the column of the cursor. |
| `evil-copy-above` | `C-y` | Type the character above the cursor. |
| `evil-copy-below` | `C-e` | Type the character below the cursor. |
| `evil-delete` | `d` | Delete what the motion after it covers, or the line if pressed again. |
| `evil-delete-char` | `<delete>`, `x` | Delete the character at the cursor. |
| `evil-delete-char-backward` | `X` | Delete the character before the cursor. |
| `evil-delete-line-before` | `C-u` | Delete what is before the cursor on its line, its indentation last. |
| `evil-delete-lines` | `D`, `X` | Delete the lines that are selected. |
| `evil-delete-to-end` | `D` | Delete to the end of the line. |
| `evil-delete-word-before` | `C-w` | Delete the word before the cursor. |
| `evil-emacs-mode` |  | Emacs's keys until C-z. |
| `evil-escape` | `C-g`, `C-k`, `C-l`, `ESC` | Give up an operator or a selection, and with nothing to give up leave only the main one of several cursors. |
| `evil-ex` | `:` | Type a command line, as after : in Vim, with what it may be offered as you type. |
| `evil-ex-again` |  | Run the last command line again. |
| `evil-ex-clear` | `C-u` | Empty the command line. |
| `evil-ex-complete` | `TAB` | Write on the command line what is offered next after what is there. |
| `evil-ex-delete` | `DEL` | Delete the character before the cursor, or close an empty command line. |
| `evil-ex-delete-word` | `C-w` | Delete the word at the end of the command line. |
| `evil-ex-leave` | `C-[`, `ESC` | Close the command line or the search. |
| `evil-exchange-corners` | `O` | Move the cursor to the other corner on its line of a block, or to the other end of what is selected. |
| `evil-exchange-ends` | `o` | Move the cursor to the other end of what is selected. |
| `evil-filter` | `!` | Ask for a command and put what it prints in place of the lines the motion after it covers. |
| `evil-filter-run` |  | Run the lines ! took through the command typed, putting what it prints in their place. |
| `evil-filtered` |  | Take what a program Evil ran has printed. |
| `evil-final-buffer` | `] B` | Show the buffer opened last. |
| `evil-final-diagnostic` | `] D` | Go to the last diagnostic of the buffer. |
| `evil-final-error` | `] Q` | Go to the last place the compilation names. |
| `evil-final-file` | `] A` | Open the last file of the argument list. |
| `evil-find-char` | `f` | Move to a character further along the line. |
| `evil-find-char-backward` | `F` | Move back to a character on the line. |
| `evil-first-buffer` | `[ B` | Show the buffer opened first. |
| `evil-first-diagnostic` | `[ D` | Go to the first diagnostic of the buffer. |
| `evil-first-error` | `[ Q` | Go to the first place the compilation names. |
| `evil-first-file` | `[ A` | Open the first file of the argument list. |
| `evil-first-line` | `g g` | Move to the first line, or to the line of a number. |
| `evil-first-nonblank` | `^`, `g ^` | Move to the first character of the line that is not blank. |
| `evil-first-to-bottom` | `z -` | Scroll the cursor's line to the bottom, and go to its first character. |
| `evil-first-to-middle` | `z .` | Scroll the cursor's line to the middle, and go to its first character. |
| `evil-first-to-top` | `z RET` | Scroll the cursor's line to the top, and go to its first character. |
| `evil-fold` | `z f` | Fold away the lines the motion after it covers, or the selection, under the first, as a fold made by hand. |
| `evil-fold-lines` | `z F` | Fold away so many lines from the cursor's, as a fold made by hand. |
| `evil-format` | `g q` | Fill the paragraphs the motion after it covers to the window's width. |
| `evil-format-again` | `q` | Fill the line, as the second q of g q q. |
| `evil-format-keep` | `g w` | Fill as g q does, leaving the cursor where it was. |
| `evil-forward-big-word` | `W` | Move to the start of the next word, where only blanks part words. |
| `evil-forward-char` | `<right>`, `SPC`, `l` | Move right, no further than the end of the line. |
| `evil-forward-paragraph` | `}` | Move on to the empty line after a paragraph. |
| `evil-forward-sentence` | `)` | Move on to the start of the next sentence. |
| `evil-forward-word` | `w` | Move to the start of the next word. |
| `evil-go-to-declaration` | `g D` | Go to the declaration of what is at the cursor, or without a language server the first place the word is. |
| `evil-go-to-definition` | `g d` | Go to the definition of what is at the cursor, or without a language server the first place the word is. |
| `evil-goto-mark` | ``` | Go to the place of the mark named next; ` goes back to where the cursor jumped from. |
| `evil-goto-mark-line` | `'` | Go to the line of the mark named next; ' goes back to where the cursor jumped from. |
| `evil-half-page-down` | `C-d` | Move down half a window of lines. |
| `evil-half-page-up` | `C-u` | Move up half a window of lines. |
| `evil-increment` | `C-a` | Add one, or as much as a number says, to the number at or after the cursor. |
| `evil-indent` | `>` | Indent the lines the motion after it covers by one step. |
| `evil-inner-object` | `i` | Take what is within the word, quotes, brackets, paragraph, function or class named next. |
| `evil-insert` | `i` | Type before the cursor. |
| `evil-insert-indent` | `C-t` | Indent the line by one step as you type. |
| `evil-insert-last` | `C-a` | Type again what was typed last. |
| `evil-insert-line` | `I` | Type before the line's first character that is not blank. |
| `evil-insert-mode` |  | Keys type, until ESC. |
| `evil-insert-once` | `C-o` | Give normal state one command, then type again. |
| `evil-insert-outdent` | `C-d` | Take a step of indentation from the line as you type. |
| `evil-insert-register` | `C-r` | Type what the register named next holds. |
| `evil-insert-resume` | `g i` | Type again where typing last ended. |
| `evil-insert-start` | `g I` | Type at the very start of the line. |
| `evil-invert-char` | `~` | Change the case of the character at the cursor and move on. |
| `evil-join` | `J` | Join the line below onto this one, with one space between. |
| `evil-join-bare` | `g J` | Join the line below onto this one as it is. |
| `evil-jump-newer` | `C-i`, `TAB` | Go on again after C-o went back. |
| `evil-jump-older` | `C-o` | Go back to where the cursor jumped from. |
| `evil-last-buffer` | `C-^` | Show the buffer this window showed before. |
| `evil-last-line` | `G` | Move to the last line, or to the line of a number. |
| `evil-last-nonblank` | `g _` | Move to the last character of the line that is not blank. |
| `evil-leave-insert` | `C-[`, `ESC` | Leave insert state for normal state. |
| `evil-line-diagnostics` | `C-w C-d`, `C-w d` | Say what is wrong on the cursor's line. |
| `evil-line-down` | `_` | Move to the first character of this line, or of one so many below. |
| `evil-line-end` | `$`, `<end>`, `g $` | Move to the last character of the line, or of one so many below. |
| `evil-line-start` | `0`, `<home>`, `g 0` | Move to the start of the line. |
| `evil-line-to-bottom` | `z b` | Scroll so that the cursor's line is at the bottom. |
| `evil-line-to-middle` | `z z` | Scroll so that the cursor's line is in the middle. |
| `evil-line-to-top` | `z t` | Scroll so that the cursor's line is at the top. |
| `evil-location-first` | `[ L` | Go to the first place of the window's location list. |
| `evil-location-last` | `] L` | Go to the last place of the window's location list. |
| `evil-location-next` | `] l` | Go to the next place of the window's location list. |
| `evil-location-open` | `RET` | Go to the place the line of the location list names. |
| `evil-location-previous` | `[ l` | Go to the place before in the window's location list. |
| `evil-lowercase` | `g u`, `u` | Make what the motion after it covers small letters. |
| `evil-matching-bracket` | `%` | Move to the bracket that matches the next one on the line, or as many hundredths down the file as a number says. |
| `evil-mode` |  | Turn Vim's way of editing on everywhere, or off again for Emacs's keys. |
| `evil-motion-mode` |  | Vim's motions in a buffer that has keys of its own, such as a directory listing. |
| `evil-newer-change` | `g ,` | Go on again after g; went back. |
| `evil-next-conflict` | `] n` | Move to the next marker line of a merge conflict. |
| `evil-next-file` | `] a` | Open the next file of the argument list. |
| `evil-next-line` | `<down>`, `C-j`, `C-n`, `j` | Move down, keeping to the column. |
| `evil-next-line-start` | `+`, `RET` | Move to the first character of the next line that is not blank. |
| `evil-next-match` | `g n` | Select the match of the last search at or after the cursor. |
| `evil-next-row` | `g j` | Move down a row of a wrapped line. |
| `evil-next-section` | `] ]` | Move to the next line that starts with {. |
| `evil-next-section-end` | `] [` | Move to the next line that starts with }. |
| `evil-normal-mode` |  | Vim's keys move and operate on the text. |
| `evil-older-change` | `g ;` | Go to where the change before was made. |
| `evil-open-above` | `O` | Start a line above this one and type on it. |
| `evil-open-below` | `o` | Start a line below this one and type on it. |
| `evil-open-brace` | `[ {` | Move back to the { that holds the cursor. |
| `evil-open-file` | `g f` | Show the file named at the cursor. |
| `evil-open-fold` | `z o` | Show what is folded at the cursor's line. |
| `evil-open-paren` | `[ (` | Move back to the ( that holds the cursor. |
| `evil-operator-mode` |  | An operator waits for the motion or text object it is to work on. |
| `evil-outdent` | `<` | Take a step of indentation from the lines the motion after it covers. |
| `evil-outer-object` | `a` | Take the whole of the word, quotes, brackets, paragraph, function or class named next. |
| `evil-page-down` | `<next>`, `C-f` | Move down a window of lines. |
| `evil-page-up` | `<prior>`, `C-b` | Move up a window of lines. |
| `evil-paste-after` | `p` | Put in what was last deleted or copied, after the cursor. |
| `evil-paste-after-past` | `g p` | Put in what was last deleted or copied after the cursor, which goes after it. |
| `evil-paste-before` | `P` | Put in what was last deleted or copied, before the cursor. |
| `evil-paste-before-past` | `g P` | Put in what was last deleted or copied before the cursor, which goes after it. |
| `evil-play-macro` | `@` | Type again the keys recorded in the register named next; @ plays the last one again. |
| `evil-previous-conflict` | `[ n` | Move back to the marker line of a merge conflict before the cursor. |
| `evil-previous-file` | `[ a` | Open the file before in the argument list. |
| `evil-previous-line` | `<up>`, `C-p`, `k` | Move up, keeping to the column. |
| `evil-previous-line-start` | `-` | Move to the first character of the line before that is not blank. |
| `evil-previous-match` | `g N` | Select the match of the last search at or before the cursor. |
| `evil-previous-row` | `g k` | Move up a row of a wrapped line. |
| `evil-previous-section` | `[ [` | Move back to a line that starts with {. |
| `evil-previous-section-end` | `[ ]` | Move back to a line that starts with }. |
| `evil-quit-without-saving` | `Z Q` | Close the window without saving. |
| `evil-record-macro` | `q` | Record the keys typed into the register named next, or stop recording. |
| `evil-refresh` | `g r` | Read the listing the buffer shows again. |
| `evil-reindent` | `=` | Indent the lines the motion after it covers as the syntax says. |
| `evil-repeat` | `.` | Make the last change again, as often as a number given first says. |
| `evil-repeat-find` | `;` | Find the same character again. |
| `evil-replace-char` | `r` | Put the character typed next in place of the one at the cursor. |
| `evil-replace-mode` |  | Keys type over the text, until ESC. |
| `evil-replace-selection` | `r` | Put the character typed next in place of each that is selected. |
| `evil-replace-state` | `R` | Type over the text, until ESC. |
| `evil-replay-macro` | `Q` | Play again the macro played or recorded last. |
| `evil-reselect` | `g v` | Select again what was selected last. |
| `evil-reverse-find` | `,` | Find the same character again, the other way. |
| `evil-rot13` | `g ?` | Turn each letter the motion after it covers thirteen places on (ROT13). |
| `evil-scroll-down` | `C-e` | Scroll a line further down the text. |
| `evil-scroll-up` | `C-y` | Scroll a line back up the text. |
| `evil-search-backward` | `?` | Search back for a regular expression. |
| `evil-search-forward` | `/` | Search onward for a regular expression. |
| `evil-search-next` | `n` | Go to the next match of the last search. |
| `evil-search-part-backward` | `g #` | Search back for the word at the cursor, within other words too. |
| `evil-search-part-forward` | `g *` | Search onward for the word at the cursor, within other words too. |
| `evil-search-previous` | `N` | Go to the match before of the last search. |
| `evil-search-selection-backward` | `#` | Search back for what is selected. |
| `evil-search-selection-forward` | `*` | Search onward for what is selected. |
| `evil-search-word-backward` | `#` | Search back for the word at the cursor. |
| `evil-search-word-forward` | `*` | Search onward for the word at the cursor. |
| `evil-set-mark` | `m` | Mark the cursor's place by the letter typed next. |
| `evil-substitute` | `s` | Delete the character at the cursor and type in its place. |
| `evil-substitute-again` | `&` | Replace on this line what was last replaced. |
| `evil-substitute-everywhere` | `g &` | Replace on every line what was last replaced. |
| `evil-substitute-line` | `S` | Delete the line's text and type in its place. |
| `evil-switch-case` | `g ~`, `~` | Change the case of what the motion after it covers. |
| `evil-tag-answered` |  | Go to what a language server answered C-] with. |
| `evil-tag-choose` |  | Choose among the places that match a tag. |
| `evil-tag-first` | `[ T` | Go to the first place that matches the latest tag. |
| `evil-tag-jump` | `C-]` | Go to the definition of what is at the cursor, as the language server says or a tags file does, and keep where you were for C-t. |
| `evil-tag-last` | `] T` | Go to the last place that matches the latest tag. |
| `evil-tag-next` | `] t` | Go to the next place that matches the latest tag. |
| `evil-tag-pop` | `C-t` | Go back to where the latest tag was jumped to from. |
| `evil-tag-previous` | `[ t` | Go to the place before that matches the latest tag. |
| `evil-take-key` |  | Take the key a command of Evil's asked for. |
| `evil-till-char` | `t` | Move to just before a character further along the line. |
| `evil-till-char-backward` | `T` | Move back to just after a character on the line. |
| `evil-undo-line` | `U` | Put the line changed last back as it was; U again undoes that. |
| `evil-uppercase` | `U`, `g U` | Make what the motion after it covers capitals. |
| `evil-use-emacs-keys` | `C-z` | Use Emacs's keys in this buffer, or Evil's again. |
| `evil-use-register` | `"` | Name the register the next deletion, copy or paste is to use. |
| `evil-visual` | `v` | Select character by character, or stop selecting. |
| `evil-visual-block` | `C-v` | Select a block of columns, or stop selecting. |
| `evil-visual-line` | `V` | Select whole lines, or stop selecting. |
| `evil-visual-mode` |  | Motions select, and an operator takes what is selected. |
| `evil-window-bottom` | `L` | Move to the last line the window shows. |
| `evil-window-down` | `C-w <down>`, `C-w C-j`, `C-w j`, `SPC w j` | Go to the window below this one. |
| `evil-window-left` | `C-w <left>`, `C-w C-h`, `C-w h`, `SPC w h` | Go to the window to the left. |
| `evil-window-middle` | `M` | Move to the line in the middle of the window. |
| `evil-window-narrower` | `C-w <` | Make the window narrower. |
| `evil-window-previous` | `C-w W` | Go to the window before this one. |
| `evil-window-quit` | `C-w C-q`, `C-w q`, `SPC w q` | Close the window, or leave from the last. |
| `evil-window-right` | `C-w <right>`, `C-w C-l`, `C-w l`, `SPC w l` | Go to the window to the right. |
| `evil-window-shorter` | `C-w -` | Make the window a line shorter. |
| `evil-window-taller` | `C-w +` | Make the window a line taller. |
| `evil-window-top` | `H` | Move to the first line the window shows. |
| `evil-window-up` | `C-w <up>`, `C-w C-k`, `C-w k`, `SPC w k` | Go to the window above this one. |
| `evil-window-wider` | `C-w >` | Make the window wider. |
| `evil-word-end` | `e` | Move to the end of a word. |
| `evil-write-quit` | `Z Z` | Save the buffer if it changed, and close the window. |
| `evil-yank` | `y` | Copy what the motion after it covers. |
| `evil-yank-line` |  | Copy the line. |
| `evil-yank-lines` | `Y` | Copy the lines that are selected. |
| `evil-yank-to-end` | `Y` | Copy to the end of the line. |
| `location-list-mode` |  | Show this buffer as a list of places, gone to with RET. |

## Panels from plugins

Keys inside a panel (arrows, `TAB`, `RET`, `SPC` and the rest) are described in
[Panels and charts from Scheme](plugin-ui.md); these commands are run for you or from `M-x`.

| Command | Keys | What it does |
|---|---|---|
| `context-menu` | `C-c C-SPC` | List the entries of the context menu that apply here, in the completion interface, and run the one chosen. A right click runs it too. |
| `context-menu-run` |  | Run the context menu entry context-menu had chosen. |
| `status-item-chosen` |  | Run the status item that status-items had chosen. |
| `status-item-run` |  | Run the command of the clickable status item of the name it is given. Vyne runs it for a click; to use it from the keyboard use status-items. |
| `status-items` |  | Choose one of the status items that can be clicked and run what a click would, so that nothing needs the mouse. |
| `ui-event` |  | Give the handler of a component an event of one of its surface's elements: a row activated, a node opened or closed. Vyne runs it for what the user does; it does nothing for a component with no handler. |

## Session

| Command | Keys | What it does |
|---|---|---|
| `keyboard-quit` | `C-g` | Cancel: drop extra cursors and selections. |
| `save-buffers-kill-client` | `C-x C-c`, `SPC q q` | Disconnect this client. The server then quits, unless it is kept or others are connected; with files unsaved, you are asked first. |
| `%ask-to-leave` |  | Ask what to do with unsaved files before leaving. |

## Links and the browser

| Command | Keys | What it does |
|---|---|---|
| `browse-url` | `C-c B` | Ask for a web address, offering those visited, the latest first, and open it in Vyne's browser or the system's, as you choose. |
| `browse-url-open` |  | Open the address chosen in the browse-url prompt. |
| `browser-link` |  | Ask where to open a link chosen in the page in *browser*, by a click, a right click or Enter, as open-link does. |
| `browser-navigated` |  | Note the address the page in *browser* has gone to, so that the surface is not sent back to the one it had. |
| `follow-link` | `g x` | Ask where to open the web address under the cursor; with none on the line, follow the language server's document link. |
| `newline-or-open-link` | `RET` | In a read-only buffer with a web address under the cursor, ask where to open it (open-link); otherwise break the line as newline-and-indent does. |
| `open-link` | `C-c RET` | Ask whether to open the web address under the cursor, else the first on this line, in Vyne's browser or in the browser of the system, and open it there. |
| `open-link-clicked` |  | Ask where to open the web address a click in a read-only buffer landed on, if it landed on one. The editor runs it after such a click. |
| `open-link-run` |  | Open the link open-link asked about, where it was told. |

## Terminals and processes

| Command | Keys | What it does |
|---|---|---|
| `process-monitor` |  | Show every process Vyne has started, and what each uses, with a short history of the totals. Figures are read only while the view is shown. |
| `process-monitor-close` |  | Close the process monitor, which stops it reading figures. |
| `process-monitor-details` |  | Say what the process of the row the cursor is on in the process monitor is, what started it and what it uses, and what stopping it would take away from the interface. |
| `process-monitor-force` | `K` | Ask whether to force the process the process monitor asked to end, which did not end. |
| `process-monitor-forced` |  | Force the process that did not end when asked, if the answer was yes. |
| `process-monitor-mode` |  | Show this buffer as the process monitor. |
| `process-monitor-read` | `g` | Read the figures of the process monitor now, without waiting for its next turn. |
| `process-monitor-stop` | `k` | Ask whether to stop the process of the row the cursor is on in the process monitor, saying what stopping it would take away from the interface. Only a process Vyne started can be stopped, and some never. |
| `process-monitor-stopped` |  | Stop the process the process monitor asked about, if the answer was yes: it is asked to end, and if it does not, the view offers to force it. |
| `rex-session-chosen` |  | Ask what to do with the Rex session chosen. |
| `rex-session-run` |  | Do with the Rex session chosen what was told. |
| `rex-session-shown` |  | Say whether the Rex app showed the session, or what it said. |
| `rex-sessions` |  | List the sessions of an installed Rex and ask what to do with the one chosen: show it in the Rex app, or copy the screen of its focused pane into a buffer. |
| `rex-sessions-listed` |  | Ask which of the Rex sessions rex-sessions listed to use. |
| `terminal` |  | Start a shell in a terminal window, in the directory file names are asked in. Every key goes to the program but C-]: C-] C-] sends it, C-] [ is copy mode (move a cursor as in Vim: h j k l, w b e, 0 ^ $, gg G, H M L, C-u C-d C-b C-f and a count; v and V select, y copies, / ? n N search, q leaves), C-] 1 to 3 answer a question about a port, C-] k ends the program, C-] C-y pastes the latest kill, and any other key after it is an editor key. |
| `terminal-previous-prompt` |  | Scroll this terminal's view to the previous shell prompt, as marked by the shell with OSC 133 (see the terminal's page for which shells do). C-] p; in copy mode `[[` moves the copy cursor there. |
| `terminal-yank` |  | Give the program in this terminal the latest kill as a paste, taking first what the system's clipboard holds, as yank does. |
| `terminal-next-prompt` |  | Scroll this terminal's view to the next shell prompt, or to the live screen past the last; C-] n; in copy mode `]]`. |
| `terminal-open-link` |  | Ask whether to open the web address clicked in a terminal in Vyne's browser or in the browser of the system. |
| `terminal-port-embedded` |  | Open the port a program in a terminal listens on in Vyne's browser. |
| `terminal-port-external` |  | Open the port a program in a terminal listens on in the browser of the system. |
| `terminal-mode` |  | Show this buffer as a terminal. |

## How keys behave

- A key with no command types its character, except where the `self-insert` setting is
  off, as in [Evil's](evil.md) states whose keys are commands. `self-insert-command` is
  what typing runs.
- An unfinished sequence such as `C-x` waits for the next key. `C-g` gets out of it.
- A sequence with no command is reported as undefined and does nothing else.
- Commands act at [every cursor](editing.md#several-cursors), as one undo step. Completion
  and renaming work at one.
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

## Other programs

See [Other programs](outside.md).

| Command | Keys | What it does |
|---|---|---|
| `%outside-eval` |  | Evaluate what a program sent. |
| `%outside-granting` |  | Make the grant asked for. |
| `%outside-undo` |  | Undo a program's own edits. |
| `%outside-undone` |  | Say what came of undoing a program's edits. |
| `grant-outside-access` |  | Let a program use the editor's API: give it a name and what it may do (read, edit, run, eval). Its token is copied, for you to give to it. |
| `list-outside-access` |  | Say which programs were granted access to the editor, and what each may do. |
| `review-outside-edits` |  | Show what programs have edited, each edit with the text it took out and put in. |
| `revoke-outside-access` |  | Take back what a program was granted, so that its token is refused. |
| `undo-outside-edits` |  | Undo everything a program has edited in the open buffers, as one. |
