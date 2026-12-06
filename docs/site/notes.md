# Notes

Notes are a folder of Markdown files that link to one another, as Obsidian's and Org-roam's
do. You write `[[Another note]]` and the link is drawn as the words it shows; you follow it
with a key, see which notes link back to the one you are in, and search them all. The folder
is plain files: put it under Git or any version control and it comes with its links to every
machine you carry it to.

## The folder

The setting `notes-directory` names it, as a full path or one beginning with `~/`. Left
empty it is `~/notes`.

```scheme
(set-setting! 'notes-directory "~/Documents/notes")
```

The folder holds ordinary `.md` files, in folders too; a folder whose name begins with a dot
(`.git`, `.obsidian`) is left out. Vyne writes nothing into it except the notes you make, and
keeps what it knows about it, the index, in its own state directory, never in the folder. So
the folder is clean to commit: no index files, no caches.

## On a new machine

Clone the folder, set `notes-directory` to where it is, and use the notes. The first notes
command finds that Vyne has no index of the folder and builds it by reading every note once;
after that Vyne only walks the folder, compares each file's time and size with what it
knows, and reads again those that changed. A `git pull`, or an edit made with another
program, is found the next time you ask for a note, search or follow a link, and also within
a moment of the change while you work: once notes are in use, the folder is watched, and the
index, the faces of links to notes that are missing and the backlinks panel follow it. The
watcher stops, and starts again on the new folder, when `notes-directory` changes. `M-x notes-rebuild-index` throws the index away and builds it
again, which is also the cure for any doubt about it. Moving the folder, or giving it
another path, builds a new index for it.

## Links

Links are written as Obsidian writes them:

| You write | It is drawn as | It goes to |
|---|---|---|
| `[[Plan]]` | `Plan` | the note `Plan.md` |
| `[[Plan\|the plan]]` | `the plan` | the same note |
| `[[Plan#Goals]]` | `Plan › Goals` | the note, at its heading `Goals` |
| `[[#Goals]]` | `Goals` | the heading in this note |
| `[[projects/Plan]]` | `projects/Plan` | the note in the folder `projects` |
| `[Plan](Plan.md)` | `Plan` | the file, as any Markdown link to a file |

(In a table, write the bar of `[[Plan|the plan]]` as `\|`, as Obsidian asks.)

A name finds a note by its file's name without `.md`, capitals not counting, or by a path
within the folder, and failing both by an alias: the `aliases:` of the note's front matter,
a list or one value.

```markdown
---
aliases: [Roadmap, "Next steps"]
---
# Plan
```

When several notes have a name, the one nearest the folder's top wins, then the first by
path. A link to no note is drawn in the face `markdown-live-link-missing`, red and
underlined; following it makes the note. Links inside code, fenced or in backticks, are not
links. The title of a note is its first `#` heading, else its file's name.

Links are drawn as the words they show in a buffer in `markdown-mode` with `markdown-live`
on (see [Markdown as it reads](syntax.md#markdown-as-it-reads)); on the line the cursor is
on they show as written, so that you can edit them.

## Commands

| Keys | Command | What it does |
|---|---|---|
| `C-c n f` | `notes-find` | Choose a note by its title or alias, narrowing as you type, and open it. A name that is no note's is offered last, and makes the note, with `# Name` as its first line. |
| `C-c n l` | `notes-insert-link` | Choose or name a note and write `[[Name]]` at the cursor. |
| `[` `[` | `notes-bracket` | Typing a second `[` in a Markdown buffer, making `[[`, asks which note and completes the link; the first is typed as usual. |
| `C-c C-o` | `notes-follow` | Open the note the `[[link]]` at the cursor names, at its heading if it has one; if there is none, make it. A `[text](file.md)` link opens that file. |
| `RET` | `notes-enter` | On a link in a Markdown buffer drawn as it reads, the same; elsewhere it breaks the line as usual. |
| `C-c n b` | `notes-backlinks` | Show the notes that link to this one. |
| `C-c n s` | `notes-search` | Search the text of every note as you type, to open the note at the line. |
| | `notes-rebuild-index` | Build the index again from the files. |

[Every command and its keys](keys.md#notes) lists them. `C-c n f`, `C-c n l`, `C-c n b` and
`C-c n s` work in any buffer; `C-c C-o`, `RET` and `[` are the keys of `markdown-mode`.

The names of notes are found by a task, beside typing, which first brings the index up to
date. A note is brought up to date in the index again each time it is saved.

## Backlinks

`C-c n b` opens a panel at the right of the window, laid out as the explorer is: the title
of the note, a list of the notes that link to it, each with the line that holds the link, and
a line of keys below. `RET` opens a row's note in another window at that line; `q` closes
the panel. The panel follows you: when the window shows another note, it lists that note's
backlinks. A note linking twice to this one is listed twice.

## Deadlines and the agenda

Headings may carry `TODO` or `DONE` and `SCHEDULED:` and `DEADLINE:` dates, and `C-c n a` lists
them by day: see [Agenda and deadlines](agenda.md).

## Searching

`C-c n s` lists the lines of the notes that match what you type, with the note's path, as
[searching a project](project-search.md) does, over the folder only. RET opens the note at
the line. Files your `.gitignore` leaves out are not searched.

## With Obsidian

The folder is a vault: Obsidian opens it as it is. The links Vyne reads and writes are
Obsidian's wiki links (`[[Note]]`, `[[Note|alias]]`, `[[Note#Heading]]`, embeds `![[Note]]`
are read as links), and front matter `aliases` are shared. What Vyne does not do: it does
not read Obsidian's settings, it does not rename links when a note is renamed, `[[Note#^block]]`
block references are followed to the note only, and Obsidian's plugins are not run. Obsidian's
`.obsidian` folder is left out like every folder with a dot in its name.

## Limits

- A change made outside Vyne is followed after a short quiet (a fraction of a second, and at
  most a second of steady changes) and shown on the next one-second tick; folders with a dot
  in their name are not watched.
- The folder is also walked on each command; thousands of notes are quick.
- Notes over 8 MiB are not read.
- The index is for one folder at a time, the one `notes-directory` names.
