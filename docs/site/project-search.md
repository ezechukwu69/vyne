# Searching a project

`C-x p g` (or `M-s g`) searches every file of the project, as you type. The `search`
package, which comes with Vyne and is loaded unless `packages.lock` turns it off, does the
asking and showing; Vyne searches and makes the changes. With the package off, Scheme can
still call [the primitives](reference/searching.md).

## The prompt

Type a text of two letters or more. The matches are listed as `file:line: text`, found
beside the editor, so typing never waits; what is found is at most 200 matches or what 0.4
seconds finds. Capitals count only if you type one. Files that `.gitignore` leaves out,
large files and files that are not text are not searched.

| Type | Does |
|---|---|
| `re:TEXT` | A regular expression |
| `TEXT -- *.rs !*.md` | Only the files `*.rs` and none of `*.md`, written as in a `.gitignore` |

| Key | Does |
|---|---|
| `RET` | Go to the match |
| `C-n`, `C-p` | Choose the next or previous match |
| `C-o` | Show the chosen match in another window, leaving the prompt open |
| `C-c e` | Make the matches a results buffer |

The prompt does not look in buffers with changes not saved; the results buffer does.

## The results buffer

`C-c e` closes the prompt and searches again, with the lines that open the functions,
types and blocks around each match and a line either side. They appear as they come, in a
buffer named `*search*` (`*search<2>*` and so on for others, up to nine):

```text
Search "needle" in ~/work/src · 2 files · 3 matches
▾ src/a.rs  2 matches
     2    impl A {
     3        fn one() {
     4    needle(1);
       ⋯
    40    needle
▾ src/b.txt  1 match
     2  needle here
```

Each file is a heading with its name and how many matches it holds, over stretches of its
lines. A line starts with its number; the lines that are only context are quieter, and the
matches are lit. Stretches that meet are joined; `⋯` marks a gap. It is text in a buffer,
so a terminal shows it as it is, and it is the same in the window.

| Key | Does |
|---|---|
| `RET`, `o` | Go to the file and line, in this window or another |
| `n`, `p` | Next and previous match |
| `g` | Search again |
| `w` | Two more lines either side of each match |
| `e` or `C-x C-q` | Edit |
| `r` | Replace |
| `u` | Undo the last replacement or edit |
| `q` | Put the buffer away |

## Editing

`e` makes the buffer editable, with all the usual editing, several cursors included. Only
the text of a line after its number can change: a line cannot be added or removed, and
a header or number cannot change. `C-c C-c` (or `C-x C-s`) lists what would change in
`*search changes*` and asks. `yes` changes those lines in the files' buffers, which are
left unsaved: a line that is no longer as the search found it, unsaved changes included, is
left alone and reported. `no` goes on editing, and `C-c C-k` gives up the changes.

### Editing references

`M-?` (`find-references`) lists the places a language server finds a name used as a buffer of
this kind, each file under its name with its lines, headed `References in …`. `RET`, `o`,
`n` and `p` go to a place and between them, and `e` edits the lines exactly as above: `C-c C-c`
shows what would change in `*search changes*` and asks, `yes` changes them in the files'
buffers (left unsaved) as one step that `u` undoes, a header or line number cannot change, and
a line that is no longer as it was listed is left alone and reported. A place that is the only
one is gone to at once. `r` and `w` do not apply to references, and `g` shows the lines
again; the list is not asked of the server again. Without the search package, `M-?` offers the
places as a menu.

## Replacing

`r` asks for the text to put in place of the matches (`$1` and `${name}` for groups of a
regular expression), then which: all matches, those in the file the cursor is in, the
match it is on, or one by one with a question for each (`yes`, `no`, `all the rest`,
`stop`). The changes to be made are shown in `*search changes*` and asked about before
anything is changed.

## Undoing

Everything one replacement or one edit changed, in every file, is undone together with
`u` in the results buffer, unless one of the files has had other changes since, when
nothing is undone and you are told. Nothing is saved to disk by any of this; saving a
file still refuses to overwrite a file someone else changed.

## Limits

Matching is one line at a time. A line over 2,000 bytes is cut and cannot be replaced in.
At most 20,000 matches are kept. Stretches are not highlighted by syntax, and the results
are not folded.
