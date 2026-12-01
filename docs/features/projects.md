# Projects

How projects work inside Vyne. What they do for the user is in
[the user page](../site/projects.md); why project settings are trusted as they are is
in [decision 0020](../decisions/0020-project-settings.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-script/src/projects.rs` | Finding a root, the known projects, trusted settings and reading a settings file |
| `vyne-core/src/ignore.rs` | Listing a project's files, and the `.gitignore` patterns (also used by [project search](project-search.md)) |
| `vyne-script/src/projects.scm` | The commands, the project API and what extends them |
| `vyne-core` | The `under` rule of settings (`BufferMatch::Under`) and `match_texts` |

The core knows nothing of projects but how to list their files. Nothing here runs a program: a root is found and a
project listed by reading directories, so that an untrusted repository's git settings
are never used.

## Roots

`%marked-root` looks at the path and each directory above it, first for version control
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

`projects` holds one root to a line, the latest first, at most 200. `trusted-projects`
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
(`cargo test -p vyne-script --test projects -- --ignored --nocapture`):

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
