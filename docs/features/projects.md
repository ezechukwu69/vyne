# Projects

How projects work inside Vyne. What they do for the user is in
[the user page](../site/projects.md); why project settings are trusted as they are is
in [decision 0020](../decisions/0020-project-settings.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-core/src/project.rs` | Finding a project's root, and a language server's (`project_root`, `server_root`) |
| `vyne-script/src/projects.rs` | The known projects, what is kept per project, trusted settings and reading a settings file |
| `vyne-core/src/ignore.rs` | Listing a project's files, and the `.gitignore` patterns (also used by [project search](project-search.md)) |
| `vyne-script/src/projects.scm` | The commands, the project API and what extends them |
| `vyne-core` | The `under` rule of settings (`BufferMatch::Under`) and `match_texts` |

The core knows nothing of projects but how to list their files. Nothing here runs a program: a root is found and a
project listed by reading directories, so that an untrusted repository's git settings
are never used.

## The project API

One set of functions for everything that needs to know about projects: language
servers, formatters, debugging, the status line, search and the commands. Callers use
these and do not look for roots or keep per-project files of their own. The
functions are Scheme's; the Rust behind them is `vyne_core::project` (roots) and
`vyne-script/src/projects.rs` (what is kept).

| Function | Gives |
|---|---|
| `(project-root path)` | the root of the project a path is in, or `#f` |
| `(current-project cx)` | the root of the project of `(default-directory cx)`, or `#f` |
| `(project-directory cx)` | that root, or else the buffer's directory: where a program for this buffer should run |
| `(project-name root)` | the last part of a root |
| `(open-projects cx)` | the roots of the projects that have a buffer, in the order of `(buffer-names cx)` |
| `(known-projects)` | the roots remembered between runs, the latest first |
| `(project-buffers cx root)` | the buffers of a project (not of one inside it) |
| `(project-data root key)` | the text kept for a project under a name, or `#f` |
| `(project-data-set! root key text)` | keeps text for a project, between runs |
| `(project-data-remove! root key)` | takes it away |
| `(project-data-keys root)` | the names kept, sorted |
| `(project-state root key)` | a value held for a project while Vyne runs, or `#f` |
| `(project-state-set! root key value)` | holds any value, nothing is written |
| `(project-state-remove! root key)` | takes it away |

Rules:

- A root is an absolute path without a `/` at its end; the same project is always the
  same string, so a root is a key.
- `project-data` is the place for a project's own configuration that is not in the
  project, such as debug configurations: it is stored by Vyne, in the state directory
  (`project-data/`, one file per project), never read from the project, so nothing in
  it needs a trust prompt. It holds text; keep other values as text you write and read
  yourself. Names and text hold no NUL. `forget-project!` removes it. Two servers
  sharing a state directory can overwrite each other's latest change.
- `project-state` is for what a feature knows about a project while running (a running
  adapter, a cache); it is dropped when Vyne ends or the project is forgotten.
- Settings a project's `.vyne-settings` gives apply as the `under` rule of settings:
  read them with `setting` in a buffer of the project, as for any setting.
- A language server's root is another thing: each server names the files that mark its
  root (`roots` of its definition), and `vyne_core::project::server_root` finds it.

## Roots

`vyne_core::project::project_root` (as `%marked-root`) looks at the path and each directory above it, first for version control
or `.vyne-project`, then for a marker. `project-root` asks the finders of
`add-project-finder!` first. Roots are written without a `/` at the end, as they are the
keys of the known projects and of trust. Links are not resolved: one project reached
through a link and by its own path counts as two.

## Listing

A prompt is given a number (`%new-listing!`), and its source asks
`%project-matches` with it. The first question walks the project, on the task thread
that runs sources, and the listing is kept under the number. Four are kept; a prompt
whose listing was dropped walks again. Matching runs in Rust over all the paths
(`match_texts`), and 200 candidates cross into Scheme, so what a key costs does not
grow with the editor's work.

A walk is not stopped when its prompt closes: it ends by itself and its listing is
dropped in turn.

The walk shares the reading of `.gitignore` lines with directory listings
(`directories::Pattern`). The patterns of each directory are added to those from above,
and the last that matches decides.

## State

`project-data/` holds one file for each project that has data: the root, then each name and
text, each ended by a NUL, named by a 64-bit hash of the root. A root that hashes like another reads as having
nothing. `projects` holds one root to a line, the latest first, at most 200. `trusted-projects`
holds, for each project agreed to, its root and then the whole settings file, each
ended by a NUL, so that agreement is to those bytes and no hash is needed. Both are
written beside themselves and renamed into place, for the user alone to read. Two
servers that share a state directory can overwrite each other's latest change.

## Settings

The `file-opened-hook` entry named `projects` runs for each file opened; keys typed
while it runs wait for it, as for any hook of that kind. It looks for a root, reads two
small files and may rewrite the list of known projects.
`%project-check-settings!` compares the file with what was applied under the root: the
same is left alone, a trusted one applied, and anything else first takes the earlier
settings back and then asks. What the prompt shows is what is applied and trusted: it
is carried with the question, so a file changed in between changes nothing.

A hook that does no more than say something leaves a window where it was scrolled to
meanwhile: the core does not bring it back to the cursor (`finish_script`).

`%project-applied` remembers which names were set, to take them back, and
`%project-declined` what has been asked about, for as long as the server runs.

## Measured

On one Mac on 2026-11-29, a debug build, a project of 50,000 files in 500 directories
(`cargo test -p vyne-script --test all projects:: -- --ignored --nocapture`):

| What | Time |
|---|---|
| Opening the prompt | 0.4 to 1.0 ms |
| The longest key typed while listing, the editor's own handling only | 0.1 ms |
| A command written in Scheme, run 30 ms into a listing | 0.7 ms |
| From asking to the first matches | 125 to 150 ms |
| Matching again after a key | 4 to 12 ms |

The files were new and empty, so the system's caches were warm; a first listing of a
project on a cold disk takes longer. Drawing was not timed, nor was what opening a
file now costs: the hook below runs for each one.
