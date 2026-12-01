# Project search and replace

The engine of [M17](../../PLAN.md). Scheme starts a search of a project's files and
replaces in what it found, with Rust doing the work. What a user sees is the package's,
which waits for the terminal client (M13) and the multibuffer.

## Who does what

| Part | Does |
|---|---|
| Scheme (`project-search!` and the rest, `docs/site/reference/searching.md`) | Starts and stops searches, picks matches, shows what comes |
| Core (`project_search.rs`) | The job a worker runs, the matches, and what a replacement would do to lines |
| Core (`editor/projects.rs`) | Keeps each search's matches, makes replacements in buffers, undoes them |
| Core (`ignore.rs`) | Lists a project and applies `.gitignore` patterns, for this and for the prompts that look in a project |
| Server (`server.rs`) | Runs the job on a thread of two and sends its batches back as `Event::ProjectSearched` |
| Syntax (`Tree::opening_rows`) | The lines that open what holds a place |

## A search

`project-search!` gives the editor a number the script chose, a root, the text and
options. The editor compiles the query (an error comes back as `done` with a reason),
copies the text of buffers with unsaved changes and the rules that choose a grammar, and
emits `Effect::ProjectSearch`. A worker:

1. lists the project, which leaves out what `.gitignore` files and `.git/info/exclude`
   do, checking the search's cancel flag between directories;
2. keeps the files the `include` patterns let in and the `exclude` ones do not;
3. reads each as a buffer would (`format::decode`), skipping files over 4 MiB, with a NUL
   in their first 8 KiB, or not UTF-8; a file with unsaved changes in a buffer is
   searched as the buffer holds it;
4. matches line by line, so a pattern never spans lines; empty matches are passed over;
5. with `context`, parses a file that has a grammar and gives each match the lines that
   open the functions, types and blocks around it (up to eight, innermost kept). The
   grammar is chosen by the rules that choose a buffer's, as they were at the start;
6. sends batches of 100 matches, or what has come in 50 ms, and then `Done`.

At most 20,000 matches are kept; `done` says if there were more. A line over 2,000 bytes
is cut around its match. Replacing in such a line is not done.

The editor keeps the matches by search number and tells the script's command with
`command-data`: `hits`, the number, how many came before, and six strings a match;
then `done`. A match is known by how many came before it. Starting a search of a number in
use, ending it (`project-search-end!`), or its session ending drops the matches and
stops the worker. A stopped search says nothing more.

## A replacement

1. `project-replace-plan!` takes the numbers of the matches (none means all) and a
   template. With a regular expression the template has `$1` and `${name}`; with
   literal text it is as it is. One line with several chosen matches becomes one edit,
   made from the line as it was found. The plan is told to the script, to show, and
   kept. `project-replace-discard!` drops it.
2. `project-replace-apply!` reads the files that are not open (as language server
   changes do, and likewise leaves them open and unsaved), then for each file checks
   every line against the buffer's own text, unsaved changes included. A line that
   differs, a buffer that is read-only and a file that cannot be read are skipped and
   reported by file, line and why. The rest are one transaction to the buffer, made of
   the smallest change inside each line, so cursors elsewhere stay put. The
   transaction's group is the search's number and its command `project-replace`.
3. `project-replace-undo!` undoes the latest change of that command in every buffer
   the replacements changed, but only if none of them has had other changes since. If
   one has, nothing is undone and the script is told why.

Nothing is written to disk. Saving is the user's, and the write checks that the file
has not changed since it was read, so a file changed on disk by someone else is never
overwritten. Confirming one match at a time is a script that plans and applies for one
number each time; the changes join into one undo through the group.

## Limits

Searching is one thread a search, a file at a time. A match's place is its line number
and columns when it was found; applying finds the line again by number and compares its
text, so lines that moved because others were inserted above are skipped, not guessed.
