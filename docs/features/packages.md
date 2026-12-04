# Packages (M8)

How [packages](../site/packages.md) work. The reasons are in
[decision 0029](../decisions/0029-packages.md).

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/packages.rs` | Checking of names, addresses, lockfile and manifest; fetching; writing and rolling back the lockfile; the load order; the helpers Scheme calls |
| `vyne-script/src/packages.scm` | The commands, their questions, and what the lockfile is to hold |
| `vyne-script/src/repository.rs` | The hardened `git` command, and running it with a time limit |
| `vyne-script/src/loading.rs` | Loading a package, taking back what it declared, and making what is loaded agree with the lockfile |
| `vyne-script/src/runtime.rs` | Loading the bundled packages with the engine; `evaluate_package` and the name check |
| `vyne-server/src/server.rs` | `load_packages`: the order, the waits and what is said |
| `vyne-server/src/launch.rs` | Where the lockfile and store are, and safe start |
| `vyne-script/packages/evil/` | Evil, with its manifest, compiled into Vyne |

## On disk

- `packages.lock` in the configuration directory.
- In the data directory (`data_directory`: `VYNE_DATA_DIR`, else `vyne` under
  `XDG_DATA_HOME`, else `~/.local/share/vyne`), `packages/<name>/repo.git`, a bare repository fetched into, and
  `packages/<name>/<commit>/`, the files of one commit. `packages/previous.lock` is what
  the lockfile held before its last change. The store is made readable by the user only.

A checkout is written to `.partial-<commit>-<process>` and renamed, so a directory named
by a commit is complete. The lockfile and `previous.lock` are replaced by rename,
following a symbolic link. Each write removes checkouts neither file names.

## Changes while Vyne runs

`%package-write-lock!` and `%package-rollback!` set a flag. As the command ends, on the
same script job and while its context is still open, `loading::apply` compares the plan
with what is loaded. A package is told apart by the path of the file loaded, which holds
the commit. Those leaving run `<name>-unload-hook` and are taken back; those arriving
load and run `<name>-load-hook`. Nothing happens in safe start. The new commands and keys
reach the core before the command's outcome does, and C-g stops the lot.

Taking back needs a record of each package:

- Rust notes the commands and keys declared while its file ran, each with what it
  replaced (`told_commands` and `told_keys` hold what the core has been told). One that
  something else has declared since is left alone.
- `define-command` and `add-hook!` note, in Scheme, how to undo what they added.
- The names it defined are kept for good, as Steel cannot undefine one: the same
  package may define them again, which assigns them.

## Threads

- At a start, packages load on the script thread, before the init file and before any
  client, each with the init file's time limit. While Vyne runs they have none.
- Fetching runs in a [task](tasks.md). A native call cannot be interrupted, so Rust ends
  a fetch after five minutes. The commands that write the lockfile refuse while a fetch
  runs, as writing removes what the lockfile does not name.
- Writing the lockfile and reading each package's manifest for `package-list` happen in
  the command, on the script thread.

## What is not trusted

Addresses, names, branches, manifests and the files of a repository.

- `check_url`, `check_track`, `check_commit` and `check_name` run before Git or a path is
  built. Git is also told which transports are allowed (`https`, `ssh`, `file`), and
  every list of its options is ended before an address.
- No work tree is checked out, so no hooks, filters or attributes of the package apply.
  Files are written from `ls-tree` and `cat-file`; links, submodules, paths that leave
  the package and `.git` parts are refused.
- Nothing is fetched unless a question was answered yes, requirements included.
- The user's own Git settings apply to fetching, `insteadOf` among them.
- Once loaded, a package is trusted completely. The name check is not a sandbox.

## Testing and changing it

```sh
cargo test -p vyne-script --lib packages
```

```sh
cargo test -p vyne-server --test all packages::
```

Both make local repositories and reach them with `file://`, so they use no network, and
pass without testing where there is no `git`.

To add a package that comes with Vyne, put it in `vyne-script/packages/` and add it to
`BUNDLED`. When the API version rises, change `API_VERSION` with `vyne-api-version`; a
test checks the bundled manifests and the server test says both.

## Known risks

- A package that is large in files takes one `git` run for each of them.
- Two servers sharing one data directory could remove each other's partial checkouts.
- Git over SSH may wait on a terminal for a passphrase until the time limit.
- Fetching a commit that its branch no longer reaches fetches every branch and tag; a
  commit no branch or tag reaches cannot be fetched.
- What `package-continue` waits to fetch is forgotten when the server stops, and when
  the lockfile is written for something else.
