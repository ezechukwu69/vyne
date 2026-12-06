# Diffs

Where Vyne shows what differs between two texts, it writes it like this:

```text
▾ src/main.rs  ▎1  ┆1
▾ lines 4–6   fn main() {
     4    4      let total = 0;
┆    5               print(total);
▎         5          print(sum);
     6    6  }
```

- The first line names the file and counts the lines that come (`▎`) and go (`┆`).
- Each changed part has a heading with the lines of the new text it shows, and after
  them the line they are part of, such as the function: the nearest line above that
  begins with a letter, `_` or `$`.
- A line starts with a mark in a gutter, `▎` if it is added and `┆` if it is removed,
  then its number in the old text and in the new one.
- Lines are coloured by their [grammar](syntax.md), unchanged ones too. Lines that go
  and come also have the faces `diff-removed` and `diff-added` behind them, across the
  window; headings have `diff-heading`.
- Where lines are replaced, each is paired in order with the one in its place and the words that differ are marked, in
  `diff-removed-word` and `diff-added-word`.

[Changes a language server asks for](language-servers.md#seeing-changes-first) are shown
this way, with three lines around them.

## Moving between changes

In [the changes a server asks for](language-servers.md#seeing-changes-first) and in
`.diff` and `.patch` files, `M-n` goes to the heading of the next changed part
(`next-diff`) and `M-p` to the one before (`previous-diff`), going round at either end.
The commands work in any buffer that holds a diff.

## Folding a diff

The `▾` of a heading says that what is under it can be folded away; it turns to `▸` while
it is. Click a heading, or in the buffer `*server changes*` press `TAB` on it or on a
line under it (`toggle-diff-section`):

| Heading | Folds |
|---|---|
| A changed part's, `▾ lines 4–9` | The lines of that part |
| A file's | Everything of that file |

`C-c C-f` (`toggle-diff-compact`) folds every changed part, leaving the headings, and
shows all of it again if anything is folded. Folding changes nothing that `C-c C-c` makes.
Each window folds for itself.

In a diff of your own, such as one `set-diff-text!` writes, a click works the same. Run
the commands with `M-x`, or give them keys. They are for diffs Vyne writes: in a
`.diff` file written by `diff -u` or Git there is nothing for them to fold.

## From Scheme

`set-diff-text!` writes the diff of two texts into a buffer. After the buffer and the
file's name come the old text, the new one, a grammar (empty for none) and how many
unchanged lines to show around what differs:

```scheme
(begin
  (set-diff-text! cx "*diff*" "main.rs" "fn a() {}\n" "fn b() {}\n" "rust" 3)
  (display-buffer cx "*diff*"))
```

The buffer's own line numbers are beside those of the diff unless you turn them off
for it with `(set-setting-for! (list 'buffer "*diff*") 'line-numbers 'off)`; the
buffer `*server changes*` has them off.

## Limits

- The marks and numbers are text of the buffer, so what you copy from a diff has them.
- The terminal client shows diffs in the colours the terminal has, as text with faces; with `NO_COLOR` they are marks and bold only.
- A text longer than 1 MiB, or one that takes over 50 ms to parse, is not coloured. Of
  many files shown at once, those past the first fifth of a second are not either.
- A theme's own `syntax.` faces are not used in a diff.
- `set-diff-text!` compares texts line by line. Where both differ by thousands of lines,
  everything between the first and last difference is shown as one change.
