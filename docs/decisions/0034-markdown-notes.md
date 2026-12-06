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
machine, a `git pull` and edits from other programs; walking stats only. A watcher (see the
consequences) follows changes while Vyne runs.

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

- Changes made outside Vyne are followed: a `notify` watcher on the notes folder, started when
  notes are first used and restarted when `notes-directory` changes, debounced on its own
  thread, ignoring dot-folders, reconciles the index; a one-second hidden timer then redraws
  link faces and the backlinks panel. Commands still reconcile before answering.
- Reconciling walks the whole folder each time; fine for thousands of notes, to be
  revisited for far more.
- The index is per machine and per folder path; moving the folder rebuilds it.
- Deadlines on headings and the agenda (planned beside this in M26 and M11) will read
  this index.

## Notes from building

The decision held. Where the building differed or settled what it left open:

- **Missing links.** Live Markdown cannot see the index, which is per folder and not the
  core's. It draws every `[[link]]` in the `link` face and records where each is; when the
  window's conceals are made, the editor asks `vyne_core::notes::current()`, the index the
  notes commands last brought up to date, and gives a link to no note
  `markdown-live-link-missing`. A note opened has its index read in a task (`file-opened-hook`)
  so that this holds at once; with no index yet every link shows as a link. A link is a single
  conceal of the whole `[[…]]`, with the drawn words as its text, not hidden brackets.
- **Reconciling.** The index is read, built or brought up to date in a task before a prompt's
  candidates are given (at most every two seconds, so each key of a prompt does not walk the
  folder) and when a note is saved. The commands that open a file (follow, and making a note)
  cannot wait for a task, so they use the index in memory, which the first one of a run reads
  from the state directory or builds, and a name not found is looked for again after the folder
  is walked, so that a note that came with a `git pull` is not made a second time.
- **Pickers.** `prompt!` answers only with a candidate, so the source filters the notes by the
  words typed (a title or alias holding each) and offers the typed name last as a new note.
  Two notes that have one title are told apart by their paths in the list.
- **Typing `[[`.** A hook beside typing may not ask, so `[` in `markdown-mode` is a command,
  `notes-bracket`, which types a `[` as usual (and its pair, by `auto-pairs`) and, after a `[`,
  completes `[[]]` and asks which note. `RET` in `markdown-mode` is `notes-enter` likewise.
- **Search.** `notes-search` is a prompt over `%project-grep`, which lists matches as the
  input changes, where `project-search!` would need a results buffer.
- **Tables.** The conceals that pad and draw a table are marked with the table they belong to,
  so that a table a cursor is in is laid out again, with the cursor's lines as written, each
  time the window is made, and the rest of the table is kept as it was worked out. The boxes
  above and below are not conceals but notes, rows of their own, added by the server from
  `Editor::table_borders`; the client's layout draws them as it draws any note above or below
  a line, with wrapping on or off.
- **The index file** is JSON, as decided, in `vyne-core` (which gained `serde` and
  `serde_json`, both already in the lock file).
- **Symbolic links.** A notes folder reached through a link is the same folder by its real
  path, so the note shown is found in it.
- **Watching.** The watcher is a `RecommendedWatcher` (recursive on macOS, per directory
  elsewhere) with a debounce thread; it sets a flag the Scheme side polls, since the script
  runtime has no way to be woken from a thread.
- **Backlinks.** Each row shows the linking line trimmed around the link, with `…`, in a table
  whose link is drawn in the link face; wrapping was not chosen, as one row per link reads
  better in a narrow panel.
- **Box-drawing.** The GUI paints box-drawing characters (light, heavy and double, with
  rounded corners as light) as lines over the whole cell and row, leaving the glyph clear, so
  that tables have no gaps and their border rows sit flush against them.
