# Diffs

How diffs are written. What it does for the user is in [the user page](../site/diffs.md).

`vyne-core/src/diff.rs` writes them as text with faces (`markdown::Rendered`), for a
buffer or anything else that shows such text.

- `render` takes a text, changes to it, how many lines of context to show and a grammar.
  The preview of a language server's changes uses it (`Editor::hold`).
- `between` takes two texts. It first turns them into changes of whole lines
  (`line_edits`, a longest common subsequence), and then does the same. `set-diff-text!`
  uses it.

Colours come from parsing both texts where the diff is made, on the editor's thread, so
size and time bound it. A line is coloured from the new text, or from the old one if it
is removed. Faces are in the order drawn: the line's, its gutter's and numbers', its
syntax, then the words that differ.

Folding is [the editor's own](syntax.md), kept for each window. `%diff-folds` in
`vyne-script/src/syntax.scm` finds the headings in the text, so it works in any buffer
holding what these write. A click reaches it as a click on a code lens does
(`Event::Lens`, then `run-code-lens`): the graphical client sends one for a mark of the
face `diff-heading`, and the command folds if the line is a heading with nothing offered
beside it. `Row`s of `vyne-client` turn the `▾` of a folded heading to `▸`; the buffer's
text is unchanged.

The window draws `diff-added`, `diff-removed` and `diff-heading` across itself where one
covers a whole row (`Row::filled` in `vyne-client/src/layout.rs`).

`set-diff-files!` (vyne-script) draws the rows `vc-git-diff` gives, many files, as `between` writes each
one, one after another in a buffer; see [vc](vc.md#diff-views-g5).
