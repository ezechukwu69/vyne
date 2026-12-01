# Git: changes since the last commit

What it does for the user is in [the user page](../site/git.md); why it is built so is
[decision 0028](../decisions/0028-git-changes.md).

## The parts

- `vyne-script/src/repository.rs` runs Git. `read` gives a `GitFile`: the branch, how
  the file stands, its text in the last commit and the repository's files to watch.
  `statuses` gives what has changed in a directory.
- `vyne-core/src/editor/git.rs` keeps, for each buffer, what Git said and the changes
  found. As events settle it asks about the files of the buffers in sight where that is
  out of date (`Effect::ReadGit`, answered by `Event::GitRead`) and has their text
  compared where it has changed (`Effect::Compare`, answered by `Event::Compared`).
- `vyne-core/src/compare.rs` finds the lines that differ, with Myers' algorithm in
  linear space. `diff.rs` writes diffs with it too.
- The server runs Git on two threads of its own and compares on a third. It sends the
  changes shown in a window as `TextWindow::changes`.
- `vyne-script/src/git.scm` is the status line's part and the commands, written with
  `git-branch`, `git-file-state`, `git-changes` and `git-change-texts`.
- The directory editor and the explorer ask `git-statuses` in the task that lists a
  directory. The server adds the same to the notes of a file prompt's entries, and
  `%project-matches` to those of a project's files, from one `status` of the whole
  project (`changed_files`). All of these lists are held back until Git answers, a
  second at most, after which they show no changes. Where no directory above holds a
  `.git`, Git is not started.
- Both listings also watch the repository's own directory (`%git-directory`), whose
  entries Git replaces at a commit, a switch and staging, and are made again then. Vyne
  takes no optional locks, so its own questions do not write there and set this off.

## Keeping up

One question and one comparison for a buffer are under way at a time. A comparison is
not stopped because the text has changed since, or typing in a large file might never
see one finish; its result is shown and the next begins. For that moment a mark can sit
a line off. A comparison is told to stop when its buffer or the committed text goes.
Stretches further apart than 4096 lines are taken as one change.

The change commands and the status line compare again, on the script thread, with the
text the command was given.

## Changes made elsewhere

`HEAD`, `index`, `logs/HEAD`, `packed-refs` and the branch's own file are looked at
every second. When one differs, the files of its repository are asked about again as
they come into sight. A file's stamps are taken before Git is asked for its text, so
that no change falls between.

## What Git may run

Every call sets `core.fsmonitor=false` and `core.hooksPath=/dev/null`, takes no
optional locks, so that the index is not written, and allows no protocol, so that
nothing missing is fetched. Reading a file uses `rev-parse`, `symbolic-ref`,
`cat-file`, `ls-files` and `check-ignore`, none of which filters what it reads.
`status` does, so the filters named in the repository's and the working tree's settings
are set to nothing for it, through `GIT_CONFIG_KEY_n`, and submodules are left out.
`tests/git.rs` of the server sets up a repository that names programs there and checks
that none runs.

## Limits

- Files of more than 4 MiB, files with a null byte and large file storage pointers are
  not compared.
- A file changed in place by another program changes no watched directory, so its
  letter waits for the next listing.
- A commit in a worktree that moves only a branch of the common directory may not be
  seen until the next listing.
- A file outside a repository is asked about again only when it is saved, as after
  `git init`.
- Jujutsu repositories are seen through Git where they are also Git repositories.
