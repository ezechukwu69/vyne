# Version control (M9)

The `vc` package, [for users](../site/vc.md). The plan is in
[m9-git-plan.md](../m9-git-plan.md); this is step G1, the status buffer, read only.

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/vcs.rs` | `vc-root`, `vc-git-status` and `vc-git-file-hunks`; the parsers of `git status --porcelain=v2 -z --branch` and of unified diffs, which are functions of bytes and are tested alone |
| `vyne-script/src/repository.rs` | `git()` (hooks, filters and the network off) and `query`, which runs it within `PATIENCE` and `LISTED` |
| `vyne-script/src/git.scm` | The documentation of the three functions |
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
