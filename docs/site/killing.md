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

## Yanking

`C-y` inserts the latest kill. Straight afterwards, `M-y` replaces it with the one before,
and again to go further back.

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

Each session keeps its own kills, up to 120.
