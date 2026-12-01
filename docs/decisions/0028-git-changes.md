# 0028: Changes since the last commit come from the user's `git`, run so that it runs nothing

Date: 2026-11-30. Status: accepted.

## Context

M27 shows what has changed in the files being edited, as they are typed in. Git must
not hold up typing, and a repository's configuration can name programs that Git runs:
a file system monitor, hooks, filters.

## Options

- **A Git library** linked into Vyne: no process to start and nothing it runs unasked,
  and a large new dependency that reads repositories its own way.
- **`git diff` and `git status`** for the marks: least code, but they see the file on
  disk, not the buffer, and run filters.
- **`git` for the committed text only, compared in Vyne**: the commands that read a
  committed file filter nothing, and the comparison sees unsaved text.

## Decision

The third. The server runs the installed `git` with its monitor, hooks and protocols
off. The editor compares the buffer with the committed text off the interactive path.
Only for lists of changed files is `status` run, with the repository's own filters set
to nothing.

## Consequences

- No new dependency. Without `git` there are no marks.
- Marks compare with `HEAD`, so staged changes stay marked.
- A file that a repository's filter would make clean is listed as modified.
- What Git may run is Git's to decide: a later version may add a setting that names a
  program, which `tests/git.rs` would catch only if it is added there.
