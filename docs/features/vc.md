# Version control (M9)

The `vc` package, [for users](../site/vc.md). The plan is in
[m9-git-plan.md](../m9-git-plan.md); this is steps G1, the status buffer, G2, staging, unstaging and discarding, G4, commit, and G5, the diff views.

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/vcs.rs` | `vc-root`, `vc-git-status` and `vc-git-file-hunks`, and G2's `vc-git-apply-hunk`, `-stage-files`, `-unstage-files`, `-discard-files`, `-delete-untracked`; the parsers of `git status --porcelain=v2 -z --branch` and of unified diffs, which are functions of bytes and are tested alone |
| `vyne-script/src/repository.rs` | `git()` (the network off) and `query`, which runs it within `PATIENCE` and `LISTED`, guarded by `board_core::git` ([what Git may run](git.md#what-git-may-run)) |
| `vyne-script/src/git.scm` | The documentation of the functions |
| `vyne-script/packages/vc/` | The manifest and `vc.scm`: `vc-status`, its mode, folds, keys and colours |
| `vyne-script/src/packages.rs` | Compiles the package into Vyne |
| `vyne-script/tests/vc.rs` | The status buffer over a throwaway repository |

## How it works

- `vc-root` finds the nearest directory with `.jj` or `.git`; the kind is `jj` if there is
  a `.jj`, else `git`. A JJ repository shows through its `.git` only if it has one.
- The status is a list: the head's row, then a row for each path. The diff of one file is
  a list of hunks. Both are lists of strings, so Scheme needs no new types.
- The buffer `*vc: <repo>*` gets its mode by its own name, declared when it is opened. Its
  state is a hash by buffer name (`vc-views`): the status, the folds, the hunks asked for
  and what each line stands for (its rows).
- Hunks are drawn as plain text, four spaces then the sign, and coloured by
  `font-lock!` with `git-added` and `git-removed`; `diff.rs`'s word and syntax colours
  are not used yet.
- Git is run in the command, not on a task, within `repository.rs`'s time limit. Move it
  to `start-task!` when a status can be slow.

## Staging and discarding (G2)

- A hunk is acted on by a patch built in Rust from the parsed diff: the `diff --git`,
  `---` and `+++` headers and that hunk alone, every line byte for byte (the parser
  splits on `\n` only, so a CRLF line keeps its `\r`) with its `\ No newline at end of
  file` notes. Text that is not UTF-8 is refused rather than read lossily.
- Before applying, the file's diff is read again (the staged one for unstage and for
  discarding a staged hunk) and the hunk at that place must equal the row Scheme holds;
  if not, "changed since its diff was read" and nothing is done. Binary, new and deleted
  files are refused for hunks: they go whole.
- `git apply --check` runs first and the real apply only if it passed, with `--cached`
  (stage), `--cached --reverse` (unstage), `--reverse` (discard in the working tree) or
  `--index --reverse` (discard a staged hunk). The runner gives Git no input, so the patch
  is a file of its own in the temporary directory (created new, removed after).
- Lines (G3, `vc-git-apply-lines`, `line_hunk` in `vcs.rs`): the same hunk cut down to the
  chosen changed lines (offsets in the hunk's lines), the header recounted from what is
  kept (`,count` always written; a side left with no lines starts one line earlier). Applied
  forward (stage; the patch meets the old side): a chosen `+`/`-` stays, an unchosen `+` is
  dropped, an unchosen `-` becomes context. Applied with `--reverse` (unstage, discard; the
  patch meets the new side): a chosen line stays, an unchosen `+` becomes context, an
  unchosen `-` is dropped. A `\ No newline` note stays with its line and goes if the line
  does; if a line turned context carries one and kept lines follow it, Git would join the
  lines, so it is refused ("The last line has no break"). Nothing chosen: "No changed
  lines in the region". CRLF bytes are kept; the stale check and `--check` are G2's.
  In `vc.scm`, with the mark active and the region in one hunk's rows, `s`, `u` and `k`
  act on the changed lines it touches (`k` asks first, naming how many); a region over
  more than one hunk (or a hunk and another row) says "The region must lie in one hunk".
  The mark is cleared afterwards.
- Whole files: `git add`, `git restore --staged` (`git rm --cached` before the first
  commit), `git restore --worktree` (with `--staged` for staged changes). Paths may not
  leave the repository; a renamed file is acted on by both names.
- A file Git does not know is deleted only after two questions, as the codebase has no
  bin to move it to, and only if `git ls-files --others --exclude-standard` lists it.
- After each action `vc-reload!` reads the status again, keeping folds and the file.

## Commit (G4)

- `c` in the status buffer is `vc-commit-menu` (`define-menu`): the switches `- a` `--all`,
  `- s` `--signoff`, `- n` `--no-verify`, `- e` `--allow-empty`, then `c` commit, `e` extend
  (`--amend --no-edit`), `a` amend, `w` reword (`--amend --only`), `f` fixup and `s` squash
  (`--fixup=`/`--squash=` with `--no-edit`, the commit chosen from the recent commits with
  a prompt).
- The message is the file `COMMIT_EDITMSG` in the git directory, opened in `vc-commit-mode`
  with `*vc-diff: staged*` (`vc-git-staged-diff`, `vc-diff-mode`, coloured by sign) beside it.
  It starts empty, or with HEAD's message for amend and reword, then the `#` lines. `C-c C-k`
  closes the diff and shows the status, and leaves the buffer: the next `c c` of the same kind
  in the same repository shows it as it is. `M-p` replaces the message with an earlier one.
  The summary's length is the status line's `41 / 72`; the key hints are the key bar's.
- `C-c C-c` writes the text to `VYNE_COMMIT_MSG` in the git directory (`vc-git-write-message`)
  and runs, with `start-process!` into `*vc-process*`, the user's own Git (not `repository::git()`):
  `env -u GIT_DIR -u GIT_WORK_TREE ... GIT_EDITOR=true git -C root [-c core.hooksPath=/dev/null]
  commit --cleanup=strip [-F file] flags`. `--cleanup=strip` is needed as `-F` keeps `#` lines.
- Success is the exit code: the follow command `vc-commit-ended` is given `ended`, the buffer,
  `exited` and the code. On 0 it closes the message and the diff and reads the status again; on
  anything else it shows `*vc-process*` and keeps the message.
- Hooks (decision 2): `vc-git-hooks` lists the executable files, not `*.sample`, of
  `core.hooksPath` (read with `--local` and `--global`, as the hardened Git's command line
  says `/dev/null`) or the common git directory's `hooks`, then `hook.NAME` for each hook the
  settings give; `n` turns those off with `--config-env`. Before the first commit that would
  run any, with no `--no-verify`, `y`, `n` or `v` is asked: `n` passes `-c core.hooksPath=/dev/null`,
  `v` shows the hooks in `*vc-hooks*` (`vc-git-hook-text`) and asks again. The answer is kept
  with `project-data-set!` as `vc-hooks` (`y` or `n`), whatever `save-history` says; an answer of an
  older version is still read from the prompt history under the same name.
- A push (`vc-run!`, the one way to `git push`) asks the same, only if a `pre-push` hook exists, and
  shares the answer. If the hooks cannot be listed (a remote root with no connection) nothing is
  pushed. `vc-hooks-push` records whether that hook was among those the question
  named: without it a push asks again. `y` adds `--verify` to the options of `vc-git-command`, which
  then builds the line with no `core.hooksPath`, no `hook.NAME.enabled=false`, no
  `--literal-pathspecs` and no `GIT_NO_LAZY_FETCH`, which the hook would inherit; the protocol limits
  and the askpass stay. Without `--verify`, a push of such a repository is refused if `git log -G` finds
  Git LFS pointer lines in `HEAD` beyond the remote's fetched branches (`nothing_large_goes_out`).
  For a repository on another machine the hook files are listed and read there.
- The status buffer ends with `Recent commits (10)`, folded at first, from `vc-git-recent`
  (`git log -10 -z --format=%h%x1f%s%x1f%B`, parsed by `parse_recent`). Its rows are not
  changes: `s`, `u` and `k` say there is nothing to do.
- Tests: `tests/vc.rs` runs the process the editor asked for itself and sends
  `Event::ProcessEnded`, as the server's process runner does.

## Diff views (G5)

- `d` in the status buffer is `vc-diff-menu`: `d` change at point, `u`, `s`, `w`, `c`, `r`, `f` (file history). `vc-diff-start!`
  opens `*vc-diff: <what>*` (mode `vc-diff-mode`, declared for the name) with "Reading the changes..." and
  starts a task (`start-task!`) that runs `vc-git-diff` and returns `name, "ok", rows...` (or `name, "failed",
  reason`); the command `vc-diff-done` fills the buffer with `set-diff-files!`. The task is why a large diff
  does not hold typing: the editor thread only draws the rows. `g` starts it again from the kept arguments.
- `vc-git-diff root kind spec paths` (`git_diff_rows` in `vcs.rs`) lists the files with
  `git diff --name-status -z -M` between two sides (a revision, the index or the worktree) and reads each
  side's text with `git cat-file blob rev:path` / `:path` or from the disk; added and deleted files have an empty
  side. A row is six strings: status, old path, new path, `text`/`note`/`left-out`/`commit`/`gap`, old text, new text.
  Not UTF-8, a NUL byte, past `COMPARED_BYTES` (4 MB, the reading's own limit) or unreadable: a `note` row.
- Limits: `SHOWN_FILES` 50 and `SHOWN_BYTES` 2 MB of both texts, shared by a history's commits; the rest are
  `left-out` rows, never read.
- `render_rows` (`vcs.rs`, called by `set-diff-files!`) writes each `text` row with `diff::between` (syntax by
  `grammar_of` the file's extension, word faces) and puts them one after another; the headings are
  `diff.rs`'s own `▾ name` lines, so `%diff-folds`, `%diff-parts` and `toggle-diff-section` work unchanged
  (`n`/`p` are `next-diff`/`previous-diff`, `TAB` is `toggle-diff-section`). A left-out file is a lone `▸` line,
  which they do not match; `N`/`P` use the headings of both kinds minus the parts.
- `RET` counts the file headings above the cursor to find the file in the view's `files`, and reads the new
  side's line from the gutter (the second number of a context line, the only one of an added line); a removed
  line or a heading goes to its part's first line.
- Not done: `-w` (ignore whitespace; the texts are compared whole, so a switch would need `diff.rs` to compare without it), `--follow` in history (plain log of the path),
  a merge commit shows against its first parent, untracked files are not in `u`/`w`, and the canvas's `-s` switch.

## Design pass (D1)

Checked by `--capture` on a scratch clone (staged, unstaged and untracked changes) against the canvas's screens.

- Layout (`vc-layout`): the head's rows (`Head:     branch  subject`, `Upstream: x  ↑N ↓M` if any), file rows
  `▸ kind   path  +N −M`. Counts come from `vc-git-numstat` (`git diff --numstat -z`, once for the index and once
  for the working tree, per refresh), kept by file key in the view's `numstat`.
- Inline hunks: `diff::hunk_lines` (`vyne-core/src/diff.rs`) draws a hunk's lines, one buffer line for each hunk line
  (`  + text`, `  − text`, `    text`), with the diff faces: line colour, gutter, syntax (old text for removed lines,
  new for the rest; both parsed from the hunk's own lines) and the words that differ between each replaced line and the one in its place. `vc-hunk-draw`
  (`hunk_draw`) returns text and `start end face` specs for each line; `vc-layout` collects them with the line's number
  and `refresh-buffer-text-faced-at!` puts them on the text (`faces_of_specs`; face names are kept once each, `interned`).
  A row still stands for each line (`hunk-line` with the hunk's place), so G2 and G3 find the hunk and the changed lines
  from the rows and `vc-git-file-hunks`, not from the text drawn.
- Key row: the keys of the buffer in front are its row of keys at the foot of the frame (`set-key-row!`), drawn by the
  clients' message area when nothing else is said there. Hooks that follow typing may not draw a surface, so a hidden
  surface `vc-keys` (`ui-open-hidden!`, no window) has a `ui-every-hidden!` tick (1 s) that sets the row from `vc-keys`
  for the vc buffer in front; `buffer-switched-hook` sets it at once, and `.` (`vc-keys-refresh`) too.
- Log: the commit at the cursor is read into `*vc-commit*`, a diff buffer beside the log (rule `vc-log-commit`,
  `split-right`, no focus), started from `cursor-moved-hook` through the `vc-log-commit-follow` task.
- Status line: the `vc` segment (repository, branch, `↑N`, `N lines chosen`, `n / 72`); modes are named "Git status",
  "Git diff" and "Commit message"; line numbers are off in the status and diff buffers.
- Reload: `reload-view` runs `vc-refresh` and `vc-diff-refresh` (`define-reload!`).

Code review on the forge (R1a) is in [forge.md](forge.md).
