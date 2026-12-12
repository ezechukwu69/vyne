# Transposing and changing case

For how they look to a user, see [commands and keys](../site/keys.md#reordering-and-changing-case).

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | What each command swaps or changes, the cursors, upper and lower case (Steel's `string-upcase` and `string-downcase`) |
| Rust helper (`capitalized`) | Title case, which neither Steel nor Rust's standard library gives |
| Core | Word and grapheme boundaries, the edits and undo |

## Several cursors

Cursors act in order on the text as the command was given it. One whose swap or word
would overlap an earlier cursor's is moved to where that one ends, so the two become one.
A command's edits are one undo step.

## Filling and sorting

`fill.rs` in the core finds paragraphs and fills them. What comes before a line's words
(blanks, the buffer's comment mark with `!` or repeats of its last character, `*` inside a
block comment, `>`) parts paragraphs where it differs, and starts each line made; a list's
item, and a comment that `/*` opens, is indented under its first word. Scheme says which
mark counts (`%comment-mark`): one that another has to close is never repeated. `Filling::edits` changes only what is between words,
so cursors and marks keep to theirs, and what others see move is little. The
script functions are `paragraph-lines` and `fill-lines!`; `fill-paragraph` (`lines.scm`)
and Evil's `gq` use them. In a buffer with a grammar, `fill-paragraph` asks the syntax for
the comment or string over several lines that holds the cursor, and leaves other code be.

`sort-lines` sorts in Scheme. The lines take as much room as before, so every place in the
buffer is still there.

A wide character counts as one column, and a comment that shares its line with code is not
filled.

## Differences from Emacs

- Characters are grapheme clusters, so an accent stays with its letter. In a file that
  mixes line endings, a carriage return before a line feed is a character of its own at
  the end of its line.
- A word is a run of letters and digits in every buffer, and does not end where one
  script gives way to another.
- A failed `M-t` leaves the cursor where it was; Emacs moves it.
- `upcase-region` and `downcase-region` are not disabled until confirmed.
- Upper case of a dotless i is I, as Unicode has it.
- Case commands end selecting even if they change nothing.

## Cost

Only the text a command works on is copied: two characters for `C-t`, two words for `M-t`,
the word or the region for case commands, and again by the edit and by undo. A very long
word or a large region is therefore copied several times for one key. Finding words costs
as in [words and pages](killing.md#words-and-pages), growing with the distance crossed.

On a line of 1 MiB, in a release build on one machine, from key to result:

| Case | Time |
|---|---|
| `C-t`; `M-t` and case commands on short words | under 0.1 ms |
| `C-x C-u` over the whole line | 1.4 ms |
| `M-t` or `M-u` next to blanks that fill the line | 42 ms |
| `M-u` or `M-c` on a line that is one word | 121 ms |
| `M-t` on a line that is one word | 156 ms |

Many cursors were not timed. The region commands, like `kill-region`, take time that grows
with the number of cursors times the number of regions.

## Testing

`vyne-script/tests/words.rs`; `text.rs` beside it for filling and sorting, and the tests
of `fill.rs`. An ignored test there times the commands on a line of 1 MiB.
