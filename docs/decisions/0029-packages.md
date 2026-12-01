# 0029: Packages are Git commits named in a lockfile, loaded before the init file

Date: 2026-12-01. Status: accepted.

## Context

M8 shares extensions from source control and installs them reproducibly. Packages run
with the user's permissions; their addresses, names, branches and manifests are
untrusted. A broken one must not stop the editor or the others, and must be possible to
turn off from a safe start. Evil, which came with Vyne ([0025](0025-evil.md)), is to
become a package without breaking those who switch it on in their init file.

## Options

- **A list of wishes in the init file** beside a lockfile: two lists to reconcile, when
  the init file runs after packages load.
- **A registry or index:** not needed to share from source control, and something to run.
- **A Git library:** a large new dependency; [0028](0028-git-changes.md) chose the
  user's `git` for the same reasons.
- **Each package as a Steel module:** names kept apart, but help could not show the
  source, users could not redefine a package's functions, and Evil would change.
- **A work tree checked out:** applies the package's attributes and the user's filters.
- **Changes taking effect at the next start:** the first version of this decision. Simple
  and exact, but every change needed a restart, which the owner did not want.
- **A fresh engine after a change:** takes back everything, but runs the init file again
  and forgets what was defined while Vyne ran.

## Decision

- **`packages.lock` beside `init.scm` is the whole list**, pinned to full commit ids.
- **A manifest `vyne-package`** names the package, the API version it needs, the one file
  loaded and what it requires. A requirement is a name: one commit of each, no ranges.
- **Nothing is fetched unless asked**, each requirement included.
- **A change takes effect as the command that makes it ends.** A package that leaves has
  its commands, keys and hooks taken back; what Steel cannot undefine, and modes, faces
  and rules, stay until a restart.
- **Git is run so that a package can make it run nothing**, and the files of a commit are
  written from Git's objects.
- **API compatibility is equality** with `vyne-api-version`, which rises only on a
  breaking change ([0012](0012-api-stability.md)).
- **Packages load flat, as the init file does**, before it, in order of requirements. A
  file that defines at its top level a name not beginning with the package's own, or one
  there is already, is refused. This prevents accidents, not malice.
- **Safe start is the variable `VYNE_SAFE`**, as `VYNE_NO_INIT` is: a command-line flag
  would need `unsafe` code to reach the server started.
- **Evil is a package that comes with Vyne**, compiled in and on unless the lockfile
  turns it off. It loads with the engine, so it needs no network, its commands keep their
  values, and the names version 1 promised stay. Its settings stay Vyne's.
- The commands are Scheme. Checking, fetching, writing and the load order are Rust, as
  the order is needed before any of the user's Scheme runs
  ([0009](0009-features-in-scheme.md)).

## Consequences

- A machine with the same Vyne, init file and lockfile gets the same packages after one
  `package-sync`.
- Packages with links, submodules or very large files cannot be installed.
- Unloading is partial, and a package loaded while Vyne runs comes after the init file:
  what is in force can differ from a fresh start until the next one.
- The store is with the user's data (`~/.local/share/vyne`), not with Vyne's state.
- An init file that uses a function of a package that did not load fails whole.
- A name a package's own `require` brings in is global and unchecked.
- Replaces, in 0025, "turning it into a package moves one file and its tests": the file
  moved, its tests stay, and so do its settings.
