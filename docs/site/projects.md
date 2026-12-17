# Projects

A project is the directory that the files of one piece of work are under. Vyne finds it
from the file you are in: there is nothing to set up. To make any directory a project,
add it with `C-x p a`.

| Keys | Do |
|---|---|
| `C-x p f` | `project-find-file`: open a file of the project |
| `C-x p d` | `project-find-dir`: [list](dired.md) a directory of the project |
| `C-x p b` | `project-switch-buffer`: show a buffer of the project |
| `C-x p D` | `project-dired`: list the project's root |
| `C-x p k` | `project-kill-buffers`: close the project's buffers, after asking; those with unsaved changes are kept |
| `C-x p c` | `compile`: run a build command in the project's root |
| `C-x p !` | `project-run-command`: run a command line in the project's root |
| `C-x p s` | `project-shell`: start a terminal in the project's root (waits for the [terminal](#what-waits)) |
| `C-x p g` | `project-search`: search the project's files as you type (see [project search](project-search.md)) |
| `C-x p v` | `project-vc-dir`: the project's version control status (waits for [Git](#what-waits)) |
| `C-x p m` | `project-find-matching-file`: the file you are in, as it is in another worktree or project |
| `C-x p p` | `project-switch-project`: choose a known project, then what to do in it |
| `C-x p a` | `project-add`: make a directory a project, and keep it among those known |
| `M-x project-forget-project` | Take a project out of those known |
| `M-x project-reload-settings` | Read the project's [settings](#settings-of-a-project) again |

## Which project a file is in

Going from the file up through its directories, the root is:

1. the nearest directory that holds `.git`, `.hg`, `.jj`, `.svn` or a file named
   `.vyne-project`, or that you added with `C-x p a`;
2. if none does, the nearest that holds a file the setting `project-markers` names:
   `Cargo.toml`, `package.json`, `go.mod`, `pyproject.toml`, `pubspec.yaml` or
   `.project`.

So a repository is one project, with the packages inside it, while a repository inside
another is its own. To make a directory of a repository a project of its own, put an
empty `.vyne-project` file in it, or add it with `C-x p a`, which leaves the directory as
it is. To choose other markers:

```scheme
(set-setting! 'project-markers "Cargo.toml,Makefile")
```

For anything else, say how a root is found. A finder is given a file's path and returns
the root or `#f`, and is asked before all of the above:

```scheme
(add-project-finder! 'site
  (lambda (path) (if (starts-with? path "/srv/site/") "/srv/site" #f)))
```

## Finding files

`C-x p f` and `C-x p d` list the project beside the editor, so you can type while a
large one is still being listed. The `matching-style` setting says how what you type is
matched: words, prefix, substring, regexp or flex.

- What `.gitignore` files and `.git/info/exclude` leave out is left out, and so are
  the directories of version control. Links to directories are not followed.
- The best 200 matches are shown, with how many there are.
- A project is listed afresh each time you ask, and not again while you type.
- Only what is listed can be chosen. To make a new file, use `C-x C-f`.

## The same file elsewhere

`C-x p m` (`project-find-matching-file`) takes the path of the file you are in from the
root of its project and lists the other places that have a file at that path: the other
worktrees of the repository, with their branch, then the other [known
projects](#known-projects). Choose one and the file opens there, with the cursor on the
line it was on, or the last line if the file is shorter. A place without the file is not
listed, and if there are none you are told so. The worktrees are those `git worktree
list` gives, as the [Git worktree list](vc.md) shows them.

## Known projects

A project is remembered when you open a file in it, and kept for the next time Vyne
runs. `C-x p p` offers them, the latest first. For any other, choose
`(another directory)` and give the path of a file or directory in it, with `M-RET` to
answer with a directory rather than go into it.

`C-x p a` (`project-add`) asks for a directory in the same way and makes it a project:
a directory without version control or markers, or one inside a repository that you want
as a project of its own. It is first among those known, and counts as a root, as a
`.vyne-project` file would, until `M-x project-forget-project` takes it away again.

Add something of your own to what can be done in a project:

```scheme
(define-project-command! 'readme "Open the project's README.md."
  (lambda (cx root) (open-file! cx (string-append root "/README.md"))))
```

## Settings of a project

A file named `.vyne-settings` in the root gives [settings](configuration.md) to the
project's files. Each line is a setting's name and a value; blank lines and lines that
begin with `#` are ignored:

```
# Two spaces here
indent-unit "  "
line-numbers relative
show-whitespace true
```

A value is `true` or `false`, a whole number, a string in double quotes (with `\"`,
`\\`, `\t` and `\n`), or else the words as they are. Only settings that
[can differ by buffer](themes.md#line-numbers) can be given, including those you define
yourself.

The file is **never run**: nothing in it is evaluated. As a project may come from
someone you do not know, Vyne still asks before using it, the first time you open a
file of the project:

- `no`, which `RET` alone chooses, changes nothing. Vyne does not ask again until it
  next starts, or the file changes.
- `show` opens the file. The text beside the question may be only the start of a long
  file, so read it all before agreeing.
- `yes` applies it, now and whenever the file holds exactly the same. A change to the
  file, such as one that arrives with `git pull`, is asked about again, and until you
  agree none of its settings hold.

`M-x project-reload-settings` asks again about a file you declined.
`M-x project-forget-project` also takes your agreement back.

A file can turn [language servers](language-servers.md#safety) off for the project, with
`language-servers false`, but not on.

A setting of your own that your scripts run as a program or evaluate would let an agreed
file choose what runs. Read a file before agreeing to it.

A rule for one buffer's name still counts before a project's settings. To give the files
of a directory a setting without a file in it:

```scheme
(set-setting-for! (list 'under "/home/ada/work") 'indent-unit "\t")
```

## Running what a project configures

A project's files can make Vyne run a command in two ways, which ask first:

| From the project | What happens |
|---|---|
| `.vyne-launch.json` and `.vscode/launch.json`, with their `vyneBuild`, program and arguments | [Asked once for each project](debugging.md#trusting-a-project) before the first runs, and by `debug-restart` after `M-x project-revoke-trust` takes that back |
| The configuration a formatter or linter reads | [Asked for each project](formatting.md#trusting-a-project) before any external tool runs |
| `.vyne-settings` | Cannot name a program: only settings that can differ by buffer apply, none of Vyne's such names one, and it can turn language servers off but not on. Applied once [agreed to](#settings-of-a-project) |

Vyne reads no tasks, compile commands or language servers from a project, and its formatters and linters are
your own or the built-in ones.
Not asked about, as the project does not configure them:

- Command lines you type (`compile`, `project-run-command`), such as `make`, which then
  reads the project's files.
- Language servers and debug adapters you declare in your own Scheme, which run in the
  project and may run its code: `rust-analyzer` runs build scripts, and `python3 -m`
  looks in the project first. [Turn language servers off](language-servers.md#safety)
  for a project you do not trust.
- Git and Jujutsu, when you commit, check out or the like: hooks in a repository's own
  `.git` run. A clone brings none, but a copied or unpacked directory may.

## Where it is kept

The known projects, those you added, the files you have agreed to and the projects trusted
to run what they configure are in `projects`, `added-projects`, `trusted-projects` and
`trusted-tools` in Vyne's state directory (`~/.local/state/vyne`, unless
`VYNE_STATE_DIR` or `XDG_STATE_HOME` say otherwise), or in the directory the setting
`project-state-directory` names.

## In Scheme

`project-root`, `current-project`, `project-name`, `project-buffers`, `known-projects`,
`add-project!`, `remember-project!` and `forget-project!` give commands of your own the same projects:
see [the project functions](reference/projects.md).

```scheme
(define-command "project-say" "projects"
  "Say which project you are in."
  "M-x p r o j e c t - s a y RET"
  (lambda (cx)
    (define root (current-project cx))
    (message! cx (if root (project-name root) "No project"))))
```

## Limits

- Running a shell or a command in a project, compiling, searching it and its version
  control status are not there yet.
- Only the first 200,000 files of a project are listed, and a note says so.
- Git's global excludes are not read, and a file that git tracks is left out if a
  pattern names it. Names that are not text in UTF-8 are not listed.
- Matching styles of your own do not apply to the lists of files and directories, and
  changing the style while one of these prompts is open does nothing.
- Only a file opened brings a project's settings: a directory listed does not.
- A directory added with `C-x p a` is a root for Vyne's own commands, but language
  servers still find their root from markers.

## What waits

`C-x p s`, `C-x p g` and `C-x p v` hand over to what the terminal, project search and
version control status will be. Each lists the project's root and then runs the first
command of these names that exists, so that it starts in the root: a terminal named
`terminal`, `vterm` or `shell`; a search named `project-search` or `search-project`; a
status named `vc-dir`, `git-status` or `vc-status`. Until there is one, they say so.
Choosing a project with `C-x p p` offers the same things (`run-command`, `compile`,
`shell`, `search`, `vc-status`, `dired`, `kill-buffers`), and `define-project-command!`
adds more. Each runs in the project's own [workspace](workspaces.md), made the first time.

## For scripts

Everything that needs a project asks the same functions, so a debugger, a formatter or
a status segment finds the same root as search does: `project-root`, `current-project`,
`project-directory`, `open-projects`, and a place to keep what you set for a project,
`project-data`, which lasts, and `project-state`, which lasts while Vyne runs. The list
is in [the Scheme reference](reference/projects.md).
