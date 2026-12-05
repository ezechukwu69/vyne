# Packages

A package is Scheme shared from a Git repository. Vyne fetches it with your own `git`,
notes the exact commit in a lockfile, and loads it, then and each time it starts.

> **Packages run as you, with all your permissions.** A package can read and change your
> files, run programs and use the network, as anything you run can. Install only what you
> trust. Vyne asks before it fetches anything, with "no" first.

## Commands

Run each with `M-x`. A change takes effect **at once**, with no restart: see
[what is taken back](#what-takes-effect-at-once).

| Command | Does |
|---|---|
| `package-install` | Fetch a package: give its name, its address and, if wanted, a branch or tag |
| `package-continue` | Fetch what the package being installed requires, after naming it |
| `package-sync` | Fetch the commits the lockfile names that are not on this machine |
| `package-update` | Move one package, or `all`, to the newest commit of what it follows |
| `package-remove` | Take a package out, unless one that is on requires it |
| `package-disable` | Turn a package off |
| `package-enable` | Turn it on again |
| `package-rollback` | Put the lockfile back as it was before the last change; again to redo |
| `package-list` | Show every package in a table (whether it is on, its version as the commit it is pinned to, where it is from or built in, how it stands, and enabled or disabled), with rows for the commands above under it. Beside the editor it fetches each package that has an address, and an Updates available section lists those with a newer commit (`update`) and those whose newest commit needs another API than this Vyne has (`blocked`) |

`package-disable` and `package-remove` refuse a package that another one that is on
requires: turn that one off first.

Fetching runs beside the editor, and one package operation runs at a time.

When a package requires another that you do not have, nothing is installed yet: the
message names it and where it comes from, and `M-x package-continue` asks before fetching
it. Then both are written down together.

An address begins with `https://`, `ssh://` or `file://`, or is `user@host:path`. Git
uses your own settings for passwords, keys and proxies. It cannot ask you for a password
or passphrase, so set up a credential helper or an SSH agent.

## What takes effect at once

Installing, syncing and enabling load the package. Updating and rolling back take the old
version back and load the new one.

Disabling and removing take back the package's **commands, key bindings and hooks**; a
key or command it had replaced gets back what it was. Its **functions, settings, modes,
faces, themes, display rules and font lock rules stay** until Vyne restarts
(`vyne stop`, then open Vyne again). So does anything it declared later than while
loading, such as a key bound by one of its commands.

A package loaded while Vyne runs comes after your init file, so where both bind the same
key the package's binding applies until the next start, when your init file's does.

## The lockfile

`packages.lock`, beside your [init file](configuration.md#the-init-file), says what is
installed. A line is a name, `on` or `off`, the commit, the address and the branch or tag
that `package-update` follows, with `-` for none:

```text
words on 3f1c0f6a2b9d4e8c7a5b1d0e9f8a7b6c5d4e3f2a https://example.com/words.git main
```

Vyne rewrites the whole file, so comments of your own are lost. You may add a line with
`-` for the commit: `package-sync` fetches it and writes the commit in. A line you change
by hand is read at the next start, or by the next package command that writes the file.

The fetched files are not beside it, but with your data: under `packages` in
`VYNE_DATA_DIR`, else in `vyne` under `XDG_DATA_HOME`, else in `~/.local/share/vyne`.

## Another machine

Keep `packages.lock` with your init file. On the other machine, start Vyne, run
`M-x package-sync` and agree. You get the same commits. Packages that are
off are not fetched until you turn them on and sync. Packages that come with Vyne, such
as [Evil](evil.md), are the version of the Vyne you run.

Nothing is fetched as Vyne starts: it only says which packages are not there.

## When a package is broken

A package that fails to load is named in the message area, with those that require it;
the others and your init file load all the same. `M-x package-disable` turns it off.

If a package leaves Vyne unusable, start in **safe start**, which loads no package, none
of those that come with Vyne either, and not your init file:

```sh
vyne stop
```

```sh
VYNE_SAFE=1 vyne
```

Run `M-x package-disable`, then stop the server and start as usual: safe start only
writes the lockfile. The variable matters
to the program that starts the server, and Vyne refuses to attach to one already running
while it is set. `vyne stop --force` stops a server with unsaved changes, losing them.
You can also change `on` to `off` in the lockfile. While the variable is set, Vyne
refuses any running server, one in safe start included, so work in one window.

An init file that uses a function of a package that is off or failed does nothing at
all, as with any name that is defined nowhere.

## Evil

Evil comes with Vyne as a package, on unless you turn it off with
`M-x package-disable`, which also gives every buffer back its own keys. Its settings `evil`, `evil-leader` and `evil-local-leader` stay
Vyne's, so an init file that sets them works without it.

## Writing a package

A repository with a file `vyne-package` at its top:

```text
name words
api 1
load words.scm
description Commands about words.
requires lists https://example.com/lists.git
```

| Line | Says |
|---|---|
| `name` | Its name: lower case letters, digits and `-`, beginning with a letter |
| `api` | The [API version](stability.md) it is written for; it must equal `(vyne-api-version)` |
| `load` | The one file Vyne loads |
| `description` | What it is |
| `requires` | A package it needs: its name, then its address and a branch or tag if wanted |

- Packages load before the init file, each after those it requires.
- A package need define no name at all. [One of themes](themes.md#sharing-themes-as-a-package)
  is only calls to `define-theme` and `derive-theme`.
- Every name the loaded file defines at its top level must begin with the package's name
  and `-` (or `%`, the name and `-`), and be new. A package that breaks this is not
  loaded. This guards against accidents, not against a package that means harm.
- Keep private helpers in other files and `require` them: two packages may each have a
  helper of the same name. The names such a `require` brings in are seen by everything
  loaded later, so give them names that are your own too.
- Commands, settings, modes and keys are known by name, and the last loaded wins.
- Commands, hooks and keys declared while the file loads are taken back when the package
  is disabled, removed or replaced. To tidy up more, add to the hook
  `<name>-unload-hook`, run before that with a command's context. `<name>-load-hook` is
  run when the package is loaded while Vyne runs, not as Vyne starts.
- The same API version means nothing you use was removed. A name added later is not
  there in an older Vyne, and the package then fails to load.

## What Vyne's packages use

Each package that comes with Vyne says the [API version](stability.md) it needs in the
`api` line of its `vyne-package`, and lists the functions of that API it calls in
`api-used.txt` beside it: browse-url,
Evil, search and vc, each in its directory under `crates/vyne-script/packages`. A test
fails when a list is not what the code calls, or names a function the API does not
have; it writes them again with `VYNE_BLESS=1`. The lists cover functions only: not
the commands, settings, faces and hooks a package names, nor the internal functions
(those that begin with `%`, or are outside the promise) that Vyne's own packages may call.

## Limits

- A package may hold no symbolic links and no submodules, at most 2,000 files, 4 MiB a
  file and 32 MiB in all. Git LFS files are not fetched.
- No version ranges: one commit of each package.
- Functions, settings, modes and faces cannot be unloaded: see
  [what takes effect at once](#what-takes-effect-at-once).
- If the Scheme side restarts after a fault, installed packages and the init file are not
  loaded again until you restart Vyne.
- `git` must be installed to fetch. Installed packages load without it.
