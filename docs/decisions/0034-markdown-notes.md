# 0034: Notes are a folder of Markdown files with Obsidian's links, indexed in Vyne's state; tables stay drawn while edited

Date: 2026-12-06. Status: accepted (the owner asked for a Markdown knowledge base linked as
Org-roam and Obsidian link one, in a folder that can be committed to a VCS with its links
rebuilt on any machine, and for tables drawn better, on 2026-12-06).

## Context

Live Markdown ([0033](0033-markdown-live.md)) draws a note as it reads. The owner asked
for notes that link to one another, as Org-roam and Obsidian do, kept in one folder that
can be committed and carried to another machine, where the links are found again.

What exists: `state_directory()` for Vyne's own files; JSON stores (the forge's local
store); `prompt!` pickers with a source run on each input; `define-completion-source!`
(word only, stops at spaces and brackets); `start-task!` for work off the main thread;
`project-search!`; panels beside the text with `display-rule!` `'panel-right` and
`ui-list` (the diagnostics list, the explorer); `watch-directories!`, which polls a
directory's own entries only and misses edits to files. The Markdown grammar does not
parse `[[wiki links]]`.

## Decision

**The folder.** The setting `notes-directory` names it; empty means `~/notes`. It holds
plain `.md` files, in subfolders too; folders whose names start with `.` are skipped. It
is the user's to commit: Vyne writes nothing into it but the notes the user makes.

**The index**, in Rust (`vyne-core/src/notes.rs`), kept as JSON in
`state_directory()/notes/<hash of the folder's whole path>.json`, never in the folder.
For each note: its path relative to the folder, modified time and size, title (the first
`#` heading, else the file's name), aliases (front matter `aliases:`, a list or one
value), headings, and links (target, heading, alias, line). Backlinks are worked out from
the links. Links are found by scanning the text for `[[…]]`, outside fenced code and code
spans. The index is brought up to date by **reconciling**: walk the folder, compare each
file's time and size with the index, read again only those that changed, drop the
missing. A missing or unreadable index file is a full rebuild. Reconciling runs, in a
task, before every notes command answers, and when a note is saved. That covers a new
machine, a `git pull` and edits from other programs, with no watcher; walking stats only.

**Names.** A link names a note as Obsidian does: by file name without `.md`, matched
without regard to case, or by a path within the folder (`folder/Note`); then by alias.
Several notes of one name: the one nearest the root, then the first by path.

**Commands** (Scheme, `notes.scm`, over Rust helpers):
- `notes-find` (`C-c n f`): a picker of every note by title and aliases, with its path as
  the note; a name that is no note makes one, `# Name` as its first line.
- `notes-insert-link` (`C-c n l`), and typing `[[` in a note: the same picker, which
  inserts `[[Name]]` (or completes the `[[` typed) for the note chosen or made.
- `notes-follow` (`C-c C-o` in `markdown-mode`, and `RET` on a link while it is drawn):
  opens the note a `[[link]]` at the cursor names, at its heading if it names one; makes
  the note if there is none. A `[text](file.md)` link to a file is followed too.
- `notes-backlinks` (`C-c n b`): a panel at the right listing the notes that link to the
  current one, each with the line that links; `RET` opens it there. It follows the note
  shown as the buffer changes. Laid out as the Explorer canvas lays out its list.
- `notes-search` (`C-c n s`): `project-search!` over the folder.
- `notes-rebuild-index`: throw the index away and build it again.

**Drawn links.** Live Markdown draws `[[Note]]` as `Note`, `[[Note|alias]]` as `alias`
and `[[Note#Heading]]` as `Note › Heading`, in the `link` face, with the brackets
hidden; a link to no note is drawn in `markdown-live-link-missing`. Found by scanning
inline text, as the grammar has no node for them.

**Tables.**
- Alignment is honoured: `:---` left, `---:` right, `:---:` centred, padding put to the
  side the colons say.
- The header row is in `markdown-live-table-header` (bold).
- A border is drawn above and below a table, `┌───┬───┐` and `└───┴───┘`, as rows of
  their own (notes above the first row and below the last), so the table is boxed.
- A table stays drawn while a cell is edited: on the lines holding a cursor only the
  inline marks show, and the columns are measured with those cells as written, so the
  borders stay aligned as the cell grows. Only with a cursor on the delimiter row is the
  table shown as written, to change its alignment.

**Usage** is documented in a guide, `docs/site/notes.md`, and the tables in
[Markdown as it reads](../site/syntax.md#markdown-as-it-reads).

## Consequences

- No watcher: a change made outside Vyne shows at the next notes command, not at once.
- Reconciling walks the whole folder each time; fine for thousands of notes, to be
  revisited for far more.
- The index is per machine and per folder path; moving the folder rebuilds it.
- Deadlines on headings and the agenda (planned beside this in M26 and M11) will read
  this index.
