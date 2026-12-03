# Version control (M9)

The `vc` package, [for users](../site/vc.md). The plan is in
[m9-git-plan.md](../m9-git-plan.md); this is steps G1, the status buffer, and G2, staging, unstaging and discarding.

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/vcs.rs` | `vc-root`, `vc-git-status` and `vc-git-file-hunks`, and G2's `vc-git-apply-hunk`, `-stage-files`, `-unstage-files`, `-discard-files`, `-delete-untracked`; the parsers of `git status --porcelain=v2 -z --branch` and of unified diffs, which are functions of bytes and are tested alone |
| `vyne-script/src/repository.rs` | `git()` (hooks, filters and the network off) and `query`, which runs it within `PATIENCE` and `LISTED` |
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
- Whole files: `git add`, `git restore --staged` (`git rm --cached` before the first
  commit), `git restore --worktree` (with `--staged` for staged changes). Paths may not
  leave the repository; a renamed file is acted on by both names.
- A file Git does not know is deleted only after two questions, as the codebase has no
  bin to move it to, and only if `git ls-files --others --exclude-standard` lists it.
- After each action `vc-reload!` reads the status again, keeping folds and the file.
