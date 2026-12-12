# Git

See what has changed since the last commit, while you edit. Vyne uses your own `git`,
so it needs one installed.

## Change marks

In a file of a repository, a bar between the line numbers and the text marks each line
that differs from the last commit:

- green for lines added;
- yellow for lines changed;
- a short red mark where lines have been removed.

The marks follow what you type, saved or not. They compare with the last commit, so
what you have staged is still marked. A commit, a switch of branch or anything else
Git does outside Vyne is picked up within a second or so.

## The status line

The status line names the branch, then how many lines are added (`+`), changed (`~`)
and removed (`-`), such as `main +3 ~1 -2`. A file that Git does not track says
`untracked` or `ignored` instead, and one added but not yet committed says `new`.

## Going between changes

| Keys | With [Evil](evil.md) | Does |
|---|---|---|
| `C-x v ]` | `] c` | Go to the next change, going round at the end |
| `C-x v [` | `[ c` | Go to the change before |
| `C-x v =` | | Show what the change on the cursor's line replaced; `q` closes it |
| `C-x v u` | | Put back what it replaced. One undo takes that away again |
| `C-x v g` | | [Blame](vc.md#blame) the file: who last changed each line, in a margin |
| `C-x v B` | | Open the [bisect](vc.md#bisect) menu |
| `C-x v b` | | Show the bisect going on |

In a [diff](diffs.md) the first two go between its changed parts.

## Which files have changed

A [directory listing](dired.md) shows a letter before each file's mode:

| Letter | The file is |
|---|---|
| `M` | modified |
| `A` | added, not yet committed |
| `?` | untracked |
| `U` | in conflict |

A directory with changes in it is `M`, or `?` if all of it is untracked. The
[explorer](explorer.md) writes the same letters after names. A prompt for a file, such
as that of `C-x C-f` or of a [project's](projects.md) files (`C-x p f`), says it in
words beside each name.

A listing and the explorer are made again after a commit, a switch of branch or
staging. A change another program makes to what is in a file is not seen until then, or
until `g` lists again.

Listings and the names a prompt offers appear at once, and the marks follow when Git
has answered. A listing or the explorer gets them within a second or not at all; a
prompt waits up to ten seconds for them, and stops asking when you close it.

## What has no marks

Files outside a repository, files Git does not track, files that are not text, files
of more than four megabytes and files kept in Git's large file storage.

## Repositories you do not trust

A repository's configuration can name programs for Git to run. A `git clone` does not
bring such a configuration along; a folder copied or unpacked with its `.git` does.

**Looking runs none of them.** Opening a file, the marks in listings, the status buffer,
its diffs, the log, blame and the Board's view of a card's changes run Git with the
repository's file system monitor, hooks (files and `hook.NAME.command` settings),
filters, text conversion, external diff, pager, signature check and the fetching of
anything missing switched off. Filters that your own settings name, outside any
repository, still run, and so does your own `git-lfs`.

Three things look different because of that:

- A file that only a repository's own filter would make the same as the commit's is
  listed as modified.
- Large file storage set up in the repository's own settings (`git lfs install --local`)
  is the exception: Vyne works out what `git-lfs` would store (the SHA-256 and the size,
  with `perl`), so only files that did change are listed. It does the same, instead of
  running your `git-lfs`, when the repository names an `lfs.extension` program.
- Changes inside a submodule that are not committed there are not listed: Git would read
  them with the submodule's own settings. A submodule at another commit is listed.

**What writes runs what Git needs to store files rightly**, when you ask for it:

| You | The repository's programs that run |
| --- | --- |
| Stage, unstage or discard a file; revert one from a listing | Its filters (`clean`, `smudge`, `process`) |
| Check out a pull request; the Board making a card's worktree or writing back to the roadmap; an agent carrying your work to another machine | Its filters |
| Commit (`c c`) | It is your own Git: filters, the file system monitor, signing as the settings say, and hooks, which Vyne asks about the first time (`n` turns off both kinds) |
| Push (`P`), delete a branch of a remote | The hooks, if the repository has a `pre-push` hook and you have said `y` to its hooks, or chose `- h` ([more](vc.md#hooks-of-a-push)) |
| Check out, merge, pull, rebase, cherry-pick, revert, stash, hard reset, a new worktree or settling a merge conflict, from Vyne's Git views | None: they are refused when the repository's settings name a filter or a merge driver |

No other hook runs, nor any text conversion, external diff or pager. A part of a file (a
hunk or some lines) that goes through large file storage or a filter of the repository's
is not staged or discarded, because Vyne read it without the filter: act on the whole
file. In a repository you do not trust, look, and do the writing in a terminal once you
have read `.git/config`.

## Turning it off

```scheme
(set-setting! 'git-indicators #f)
```

No marks are shown then and Git is not run. For some buffers only, use
`set-setting-for!`, as for other [settings](configuration.md). The colours are the
[faces](themes.md) `git-added`, `git-changed` and `git-removed`.
