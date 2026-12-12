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
- No list waits for Git: it is shown first and its marks are added when Git answers.
  Where no directory above holds a `.git`, Git is not started.
- The directory editor and the explorer ask `git-statuses` in a second task, after the
  one that lists (a listing made again meanwhile keeps the last answer). A call runs
  for up to a second, after which there are no marks. Asking about a newer listing
  cancels the task asking about the older one, and `git-statuses` kills Git once its
  task is cancelled; the explorer asks again, with the new folders, about those it has
  had no answer for. An answer for an older listing is dropped.
- A prompt for a file asks with `Effect::MarkDirectory`, answered by
  `Event::DirectoryMarked`. A project's files ask for the same through
  `%prompt-mark-changes!`, once, with one `status` of the whole project
  (`changed_files`). The server runs these on two threads of their own, gives each ten
  seconds, and kills Git when the prompt closes or goes to another directory.
- Both listings also watch the repository's own directory (`%git-directory`), whose
  entries Git replaces at a commit, a switch and staging, and are made again then. Vyne
  takes no optional locks, so its own questions do not write there and set this off.

## Keeping up

One question and one comparison for a buffer are under way at a time. A question is
stopped when its buffer goes or visits another file, and Git is killed. A comparison is
not stopped because the text has changed since, or typing in a large file might never
see one finish; its result is shown and the next begins. For that moment a mark can sit
a line off. A comparison is told to stop when its buffer or the committed text goes.
Stretches further apart than 4096 lines are taken as one change.

The status line and the change commands read on the script thread, and are handed the
comparison already made, with the text it was of. The status line takes the last one,
however far the text has gone since, so it never compares; it is run again when the
changes are found. A change command takes it only where it is of the text the command
reads, and else, as right after an edit, compares for itself.

## Delay while typing

On 2026-12-01, in a release build, 1,000 keys of plain typing were sent one at a time by
a client in the server's own process into a 4,452-line Rust file, on an Apple laptop
(load average about 5):

| From the key to the server's view | Median | 99th percentile | Worst |
|---|---|---|---|
| outside a repository | 0.20 ms | 0.74 ms | 11.3 ms |
| in a repository, 23 lines marked | 0.25 ms | 0.93 ms | 1.15 ms |

Painting was not timed (see [timing keys](gui.md#timing-keys)), nor were keys bound to
Scheme commands.

## Changes made elsewhere

`HEAD`, `index`, `logs/HEAD`, `packed-refs` and the branch's own file are looked at
every second. When one differs, the files of its repository are asked about again as
they come into sight. A file's stamps are taken before Git is asked for its text, so
that no change falls between.

## What Git may run

`board_core::git::guard` is the one place that decides, for every crate. Each command
gets `core.fsmonitor=false`, `core.hooksPath=/dev/null`, `log.showSignature=false` and
`diff.submodule=short` through `GIT_CONFIG_KEY_n`; `diff`, `log`, `show` and `blame` get
`--no-textconv` (and `--no-ext-diff`), `status` and `diff` `--ignore-submodules=dirty`. A
command that may fire a hook also turns off each `hook.NAME` of the settings, which
`core.hooksPath` does not reach. A command that reads files (`status`, `diff`, `blame`
and any verb not in `PLUMBING` or `WRITES`) blanks the filters of the repository's and
the working tree's settings; `lfs` gets Vyne's own `process` filter instead, as Git
passes `clean` by when a `process` is set, even an empty one.

`repository::git` adds: no pager, no optional locks, no protocol, so that nothing missing
is fetched, and no prompt. `diff` writes the index's times even so, which is why hooks
are turned off by name.

Who starts Git, and what of the repository's can run:

| Where | Commands | Runs |
| --- | --- | --- |
| `vyne-script` `repository::{query, run, ask}`: marks, listings, status, diffs, log, blame, projects, the server's Git threads, on this machine or over SSH | reading | nothing |
| The same, from `vcs.rs`, `topics.rs` | `add`, `restore`, `apply`, `switch` | filters |
| `vcbranch.rs`, `vclog.rs`, `vcremote.rs`, `vctodo.rs`, `vcmerge.rs` | checkout, merge, rebase, reset, stash, worktree add, conflicts, fetch, push | nothing: refused when the settings name a filter or a merge driver (push and fetch: a way of reaching the other end) |
| `vc.scm` commit | the user's own `git commit` | filters, fsmonitor, signing, and hooks unless answered `n` |
| `packages.rs` | fetch and read in the store's own bare repositories | nothing |
| `vyne-grammar-loader` | clone, fetch, checkout into its own new directory | nothing: the repository's settings do not come with a clone |
| `board-git` | worktree add, diff, log | filters on `worktree add` only |
| `board-import` | rev-parse, log, ls-files, worktree; write-back commits | filters on write-back and `worktree add` |
| `vyne-acp` carry | read-tree, add, commit-tree, bundle | filters on `add` |

`gh`, `glab` and `tea` are asked only for a token. Jujutsu runs no Git filter or hook.
Tests: `looking_at_a_repository_runs_nothing_it_names` in `vyne-script/tests/vc.rs` and
`a_repository_runs_nothing_of_its_own` in `vyne-server/tests/git.rs` set a trap for each
setting.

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
