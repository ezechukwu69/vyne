# Editing

Editing can be tried in the [window](gui.md) or through the
[command-line client](running.md). This page describes how it behaves; see also
[commands and keys](keys.md) and [Scheme](scheme.md).

## Files

- Files must be UTF-8. Vyne refuses to open anything else instead of damaging it.
- Line endings and a byte order mark are kept. A file that mixes LF and CRLF is left
  exactly as it is.

## Reverting

`C-x x g` (`revert-buffer`) reads the buffer's file again and puts what it holds in
place of the text: for a file another program has changed, or to drop your changes. With
unsaved changes it asks first; `C-u C-x x g` does not ask. The cursor keeps its line
and column.

Reverting is an ordinary change: undo brings back what there was, as unsaved changes,
and saving then writes it over the file. A file that is gone leaves the buffer as it is,
as does a text that changes while the file is being read. Vyne does not notice by itself
that a file has changed; it tells you when you [save](write-file.md) over one.

`C-x x G` (`reload-all-views`) reads every buffer again at once: a listing such as
dired's, the explorer, the bookmark list or search results is read by its own command,
and any other file is read as `revert-buffer` does. It never asks: a file with unsaved
changes is left alone and counted in the message, such as "Reloaded 4 views and 2 files;
1 file has unsaved changes". The window shows each listing in turn, then comes back.
`reload-view` does the same for the buffer you are in, and says "Nothing to reload here"
when there is nothing to read again. A package teaches both about its own mode with
`(define-reload! "my-mode" "my-refresh")`.

## Recovery

While the server runs, it keeps a copy of each file's unsaved changes, made every five
seconds and once more as it stops. This is not saving: your file changes only when you
save. If the server crashes or the machine stops, at most the last few seconds are lost.

When you open such a file again, Vyne says that it has unsaved changes from an earlier
run, which includes one that ended because its [last client left](running.md#coming-back).
Files that are opened by themselves, because a [workspace](workspaces.md) had them open,
are told of when you attach: by name if there is one, and how many there are if more
(`C-x b` goes to each). Nothing changes until you choose:

| To | Press, or `run` in the command-line client |
|---|---|
| Put the changes back | `C-x M-r`, `recover-this-file` |
| Throw them away | `C-x M-k`, `discard-recovery-data` |

Putting them back is an ordinary change: undo reverses it, and the copy is removed once
you save. If you save without recovering, Vyne says that the copy is still kept, and offers
it again after the server's next start. If several runs left changes of one file, only the
newest is offered; once it is recovered and saved, the one before it is offered next.

Copies are kept in `~/.local/state/vyne/recovery`, which only you can read; set
`VYNE_STATE_DIR` or `XDG_STATE_HOME` before starting the server to keep them elsewhere.
They are plain files with your file's name, so you can also look at them yourself.

Limits:

- The `*scratch*` buffer is not copied.
- Nothing lists which files have copies. You are told when you open one, or when you
  attach for those a workspace opens.
- The offer does not say how old the copy is. If the file may have changed since, look
  at the result before saving, or undo.
- If you run two servers at once, each may offer the other's copies. Do not discard them.

## Several cursors

A window can have several selections at once. Selections that overlap are merged, and
all of them move correctly when text changes elsewhere, including changes made by other
people. The status line says how many there are (`3 sel`). The main one, which the window
follows, is drawn solid and the others hollow or fainter.

To change a name in three places: put the cursor on it, press `M-n` twice, and type the
new one.

| Keys | Does |
|---|---|
| `M-n` | Select the word at the cursor and the next place that has it; again for one more |
| `M-p` | The same, going back |
| `M-'` | Leave out the one selected last, and take the next |
| `C-x c a` | Every place in the buffer that has it |
| `C-x c r` | Ask for a text, and select it everywhere in the region, or in the buffer |
| `C-M-n` `C-M-p` | Add a cursor on the line below, or above, in the same column |
| `C-x c l` | A cursor on every line of the region |
| Alt-click | Add a cursor, or take away the one there |
| `C-g` | Back to the main cursor alone |

With something selected, `M-n`, `M-p` and `C-x c a` look for that text. A whole word is
found only as a whole word, and capitals count. The search goes round the end of the
buffer. At most 10,000 places are selected at once.

Typing, deleting, new lines, indentation, pairs, comments, killing, yanking, changing
case and moving all act at every cursor, and one undo takes back what they did
everywhere. Cursors that come to the same place become one. Moving to a place that is
the same for all of them, such as the start of the buffer, a searched match or a line
number, leaves one cursor. Completion and renaming work at one cursor only; asked for
with several, completion says so.

Each cursor has its own mark, and keeps its own piece of what is killed: see
[killing and yanking](killing.md).

## Keyboard macros

`C-x (` starts recording the keys you type and `C-x )` stops. `C-x e` plays them, and then
`e` alone plays them again for as long as you press nothing else. `C-u 10 C-x e` plays them
ten times, at most 1,000. `C-x e` while recording stops and plays at once.

`C-x C-k n` makes a command of the macro under a name you type, to run with `M-x` or bind.
It says the line that keeps it in your `init.scm`:

```scheme
(define-kbd-macro! "end-with-semicolon" "C-e ; C-n")
```

A macro is what was typed, not what it did: it does not stop by itself where a search finds
nothing. Up to 2,048 keys are recorded; the mouse and text pasted by the system are not.
Evil's `q`, `@` and `Q` share the last macro with these keys.

## Filling paragraphs

`M-q` (`fill-paragraph`) breaks the lines of the paragraph at the cursor anew, so that none
goes past the column the setting `fill-column` says, 80 unless you change it. With text
selected it does so to every paragraph of those lines.

Comment marks (`//`, `///`, `#`, `;;` and the `*` of a block comment), quotation marks and
the indentation of a list's items are kept on every line. Headings, tables and fenced code
in Markdown are left alone. In code only comments, and strings over several lines, are
filled; to fill other lines, select them.

`(set-setting-for! (list 'mode 'git-commit-mode) 'fill-column 72)` gives one mode its own.

`M-x fill-paragraph-sentences` does not look at the width: it puts each sentence of the
paragraph on a line of its own, which keeps changes to one sentence from moving the rest
(Emacs 31's `fill-paragraph-semlf`). A sentence ends in a full stop, `!` or `?` before a word
that does not begin in a small letter; initials and abbreviations such as `e.g.` and `Dr.`
do not end one. `M-x unfill-paragraph` is the other way: it joins the paragraph into one line.
Both keep comment marks and lists as `M-q` does, and work on the region or on the paragraph at
each cursor.

## Removing repeated lines

`M-x delete-duplicate-lines` removes the lines of the region, or of the whole buffer when
nothing is selected, that an earlier line repeats, keeping the first of each in order. One
undo brings them back.

## Sorting lines

`M-x sort-lines` puts the lines of the region in order, by their characters; `C-u` first
turns the order round.

## Brackets and quotes in pairs

Typing `(`, `[`, `{` or `"` adds the closing one after the cursor. Then:

- Typing the closing one where it already stands goes over it. Typed first on a line
  above one that is already there, with every bracket matched, it goes to that one
  and takes the empty line with it (with `smart-indent` on).
- `DEL` between the two, with nothing in them, takes both.
- With text selected, or a region marked, the pair goes around it and it stays
  selected.
- No second one is added before a word, and no second quote after a letter, a digit,
  `_`, a backslash or another such quote, so an apostrophe or a closing quote is typed
  alone.

The setting `auto-pairs` holds the pairs, each opening character followed by its
closing one. Python, JavaScript, TypeScript, TSX and Shell add `''`; JavaScript,
TypeScript, TSX, Shell and Markdown add a pair of backquotes. To change a mode's, or to
turn pairs off:

`(set-setting-for! (list 'mode 'rust-mode) 'auto-pairs "()[]{}")`, or
`(set-setting! 'auto-pairs "")`.

Pairs are not made in prompts, nor with an argument (`C-u 3 (` types three), nor by
pasting. Brackets are counted as text, so one in a string or a comment counts too.

## Reading Markdown

In a Markdown file, `C-c C-p` (`markdown-preview`) shows the text formatted in another
window, in the buffer `*markdown preview*`, and writes it again each time the file is
saved. There is one preview: it follows the file it was last asked for.

Headings, lists, quotations, emphasis, links, rules and code are formatted. Tables are
shown as written, emphasis is found only within one line, and the file itself is shown
as it is: nothing in it is hidden while you edit.

## Undo and redo

Undo is yours. It reverses your own changes, including those made by commands you ran,
and leaves alone what other people and agents did. Their work never discards what you
can redo. Your history follows you, not the window you typed in.

Sometimes undo is refused, naming who is in the way: they have since changed the same
text, for example by deleting it or typing inside it. After they undo that change, you
can undo yours. Changes in other places never get in the way.

Redo works the same way: it is refused if someone has since changed the same place.

### Text you typed over

When you undo and then type something else, `undo-redo` can no longer bring back what you
undid. Vyne keeps it all the same, as another branch of your history.

- `M-_` goes to the state the text was in before this one was made, and `M-+` on again.
  They follow the order you made the states in, whichever branch each is on, so pressing
  `M-_` goes through everything the text has been. A number first goes so many states.
- `C-x U` lists the states, the newest first: when each was made, how undo reaches it
  (`undo 2`, `redo 1`, `other branch`), and what its change took out and put in. The one you
  are in is marked `●`, and one that is as the file was saved says so. Beside the list is
  the text about the change of the state at the cursor. `n` and `p` (or `j` and
  `k`) move in the list. `RET` takes the text there, `g` reads the list again, and `q`
  leaves the text as it is.

Plain undo and redo work as before from wherever you go: undo goes back along that branch,
and redo forward along it. A state that is what was saved leaves the buffer unmodified, on
every branch.

Only your own changes go back and forth. What others have done stays, and if a change of
theirs is in the way, the text stays where it is and you are told whose.

Limits:

- Undo does not skip a refused change to reach your older ones.
- Each author's history holds 10,000 changes, and beside them 10,000 on branches that undo
  does not reach. Beyond that the oldest branch is forgotten, but never the one left last.
- The history lasts until the buffer is closed. The list shows the newest 1,000 states.
- An agent's changes are undone only on request, separately from yours.
