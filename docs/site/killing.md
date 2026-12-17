# Killing and yanking

These keys work in the [window](gui.md), which shows what is selected, and
through the [command-line client](running.md), which does not. In the window, what you kill
goes to [the system's clipboard](#the-systems-clipboard) too.

## Selecting

`C-SPC` marks where the cursor is. Move, and the text from the mark to the cursor is
selected. `C-g`, a change to the text or switching buffers ends it; pressing `C-SPC` again in
the same place does too. The mark stays: `C-x C-x` swaps it with the cursor and selects
again. `C-x h` selects everything.

`C-u C-SPC` goes back to the mark, and each time after to the one marked before it. Sixteen
earlier marks are kept in each buffer. Ending a [search](search.md) and jumping with `M-<`
or `M->` mark where you were.

## Killing

Killing removes text and keeps it.

| Press | To kill |
|---|---|
| `C-k` | The rest of the line; on a line with nothing left, the line break |
| `M-d`, `M-DEL` | The word after, or before, the cursor |
| `C-w` | The region: what is selected, or else the text between mark and cursor |
| `M-w` | Nothing: it keeps a copy of the region |

Kills made one straight after another are kept as one. `C-w` adds the region to the start
of it if the cursor is before the mark, and to the end otherwise. Deleting with `DEL` or
`C-d` keeps nothing.

With an [argument](keys.md#arguments), `C-u 3 C-k` kills three lines, `C-u 0 C-k` back to
the start of the line, and `M-3 M-d` three words.

## Killing with no region

`C-w` with nothing selected removes the word before the cursor, as `M-DEL` does, at every
cursor (Emacs 31's `kill-region-dwim`). `(set-setting! 'kill-region-dwim #f)` brings back the
message that the mark is not set. Evil's keys are not changed: `C-w` there is the window
prefix, or deletes a word in Insert state as it did.

## Yanking

`C-y` inserts the latest kill. Straight afterwards, `M-y` replaces it with the one before,
and again to go further back.

`M-x yank-reindented` inserts it and then gives its lines the indentation the syntax gives
them where they landed, as Neovim's `:iput` does: code killed from deep inside one function
fits another. A first line with text before it on its line is left as it is. With
`(set-setting! 'yank-reindent #t)` every `C-y` does this; it needs a buffer whose grammar has
indentation rules, and says so otherwise.

## Rectangles

A rectangle is the columns between the mark and the cursor, on every line from one to the
other. Put the mark at one corner with `C-SPC`, move to the opposite one, and press:

| Press | To |
|---|---|
| `C-x r k` | Remove the rectangle and keep it |
| `C-x r M-w` | Keep it without removing it |
| `C-x r y` | Insert the one kept, with its corner at the cursor |
| `C-x r d` | Remove it without keeping it |
| `C-x r o` | Put blanks there, moving what is there to the right |
| `C-x r c` | Put blanks over it |
| `C-x r t` | Put a text you type on every line in its place; with both corners in one column, insert it there |

`C-x r y` makes the lines and the blanks that are wanting. The rectangle kept is apart from
the kills, and a block copied or deleted in [Evil](evil.md) is kept as one too. Columns
count characters, so a tab or a wide character before the rectangle puts it out of line.

## Registers

A register holds a text or a place under one character, for as long as Vyne runs.

| Press | To |
|---|---|
| `C-x r s a` | Keep the region in register `a`; after `C-u`, remove it from the buffer too |
| `C-x r i a` | Insert what register `a` holds |
| `C-x r SPC a` | Keep the cursor's place in register `a` |
| `C-x r j a` | Go back to that place, in whichever buffer it is |

With several cursors a register keeps what each took, and as many cursors each get their
own back. They are the registers [Evil](evil.md#registers) uses. If the buffer of a place
was closed, its file is opened again at the line the place was on when it was kept.

## Choosing a kill

After anything but a yank, `M-y` lists all the kills, the latest first, as `M-x
yank-from-kill-ring` does. Move to one or type part of it, and `RET` inserts it; the
whole of the selected one is shown beside the list. `M-y` then goes on back from the one
you chose. In the list a line break shows as `⏎`, and only the beginning of a long kill
is matched. What you cut, copied or [yanked in Evil](evil.md) is there, and what you
copied last in another program.

With several cursors, each keeps its own piece, and gets it back if you yank with as many
cursors; otherwise each gets all the pieces, one to a line.

## The system's clipboard

In the window, what you kill or copy goes to the system's clipboard, and `C-y` yanks what
the clipboard holds, so text goes between Vyne and other programs with the same keys. What
you copied elsewhere joins the kills, and `M-y` reaches those before it. If the clipboard
holds no text or does not answer, `C-y` says so and yanks your latest kill.

To keep Vyne's kills apart from the clipboard, put this in your
[init file](configuration.md); Command-V still pastes:

```scheme
(set-setting! 'clipboard #f)
```

In the command-line client, use your terminal's own copy and paste.

## Words and pages

`M-f` and `M-b` move by words, which are runs of letters and digits. `C-v` and `M-v` (or Page
Down and Page Up) move by a window's height, keeping two lines in view.

## Limits

Each session keeps its own kills, up to 120. They are not written to disk, as what is
copied is often secret, so they end with the session.
