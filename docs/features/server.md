# The server

`crates/vyne-server`, added in M1. It owns the editor and serves clients, so that they can
come and go while buffers and sessions stay, for as long as it runs ([leaving](#leaving)).
`vyne server` runs it
([using it](../site/running.md)), as does `vyne server`.

## Threads

| Thread | Count | Does | May block on |
|---|---|---|---|
| `vyne-core` | 1 | Owns the `Editor`; turns requests into events, carries out effects, builds views | Only its input queue |
| Script thread | 1 | Runs Scheme (`vyne-script`) | Scripts |
| Readers | 4 | Read and decode files | The file system |
| Writers | 2 | Encode and write files | The file system |
| Copier | 1 | Keeps [recovery copies](recovery.md), in order, apart from the writers | The file system |
| Search and count | 2 for each session that has searched | Find, mark and count matches of a [search](search.md) | A slow regular expression |
| From and to each client | 2 each | Read frames; send what waits | The client |
| Listener | 1 | Accepts connections | The socket |

The core thread does no IO and runs no Scheme. Everything reaches it through one queue, so
the editor needs no locks. It takes up to 64 inputs before it sends the views that
changed, so a burst of keys does not build a view for each.

## Parts

| File | Holds |
|---|---|
| `server.rs` | The core thread, connections, requests and effects |
| `view.rs` | The view of a session, from the editor's state, and what of it a client can be sent |
| `outbox.rs` | What waits to be sent to one client |
| `launch.rs` | `serve`, which runs a server as a program, and `connect_or_start`, by which a client runs itself as one if it finds none |
| `files.rs` | Reading, listing and saving, behind the `FileStore` trait |
| `pool.rs` | Worker threads |
| `recovery.rs` | [Recovery copies](recovery.md) of unsaved text |
| `socket.rs` | The Unix socket |

## What each client is sent

The server keeps the [capabilities](protocol.md#capabilities) of a connection's greeting
with the connection. It cuts each view [to them](protocol.md#what-a-client-is-sent) before
comparing it with the last one sent, so a change only within what is left out sends
nothing. Cutting moves the elements kept and copies no lines, unless the focused window
has to be taken out of a tree to be sent alone.

## Clients that misbehave

| Problem | What happens |
|---|---|
| Does not read | Its writer blocks, not the core. A newer view replaces the one waiting, and old messages are dropped past 1,000. A write blocked for 10 s ends the connection |
| Sends faster than the core takes | Past 256 requests waiting, the server stops reading from it |
| Sends while its session waits for a command | Past 10,000 inputs held, more are refused. `C-g` always gets in |
| Sends what cannot be decoded | An error; in place of a greeting, the connection is closed |
| Sends an over-long frame | The connection is closed, since what follows cannot be found |

A session is held by one connection at a time. A second one takes it over, and the first
is told it was `Replaced`.

## Files

Effects are matched exhaustively, and every read and write is answered, even if the work
panics: a write left unanswered would stop its buffer from ever saving again.

- A file is known by its canonical path, with links followed, also when it does not exist.
- A directory is listed for a [prompt](prompts.md#files), up to 10,000 entries. Names that
  are not UTF-8 are left out.
- Before a buffer is [written to another file](write-file.md), a reader says what is
  there: its canonical path, and whether it exists.
- Only regular files are opened. Reading goes in 1 MiB pieces and stops when cancelled.
  A directory is reported as one, by its canonical path, and the core has the
  [directory editor](dired.md) show it.
- While any buffer watches a directory, a reader looks at the watched ones once a second
  and the core is told of those that changed ([watching](dired.md#watching)).
- Saving checks the file against the stamp taken when it was read or last written. A file
  changed since is left alone, and the user is told.
- Saving writes a new file beside the old one, syncs it and renames it over the old one,
  keeping its permissions, so a crash leaves one of the two whole.
- A file with other hard links, or owned by someone else, is written in place, which keeps
  the links and the owner but is not atomic.
- Read-only files are not written.

`FileStore` is a trait so that tests can stall, fail or panic on demand, and so that
remote files (plan, M23) have somewhere to go.

## Leaving

A server started by `serve` stops when the last connection with a session closes
(`Options::quit_when_alone`), unless the setting `keep-server-running` is on at that
moment, so that live changes to it count. It is looked at after a whole batch of input, so
that a client taking over another's session counts as present, and so does a connection
that has not greeted yet. Control connections count for nothing, and a server no client has
ever joined waits. Nor does it stop while a file has unsaved changes and there is nowhere
to copy them. A client that detaches as the last is told the server is stopping.

The socket is removed at once (`Options::leaving`), so that the next client starts a new
server. That one cannot have the lock until the old one has finished, so
`connect_or_start` starts it again until it can. A client that connects in the instant
between may see its connection close. A server given no `Options` keeps running, as the
tests and the latency measurement need.

A client that asks to leave (`Effect::Disconnect`) is let go only once no file is being
written and its session runs no script, so that what it asked to have saved is. Then, if it
is the one whose leaving would stop the server and a file is unsaved, it is not let go: the
command `%ask-to-leave` asks its user. How it asked says what else holds: `disconnect!`
asks, `disconnect-saved!` (after saving, as `:wqa`) stays with a message while anything is
unsaved, and `disconnect-anyway!` (`:q!`) leaves. Only the server can decide this, as only
it knows who else is connected. `Request::Detach` and a lost connection ask nothing.

## Stopping

`vyne stop` is refused while a buffer with a file has unsaved changes, unless forced. The
server then ends the sessions, finishes the writes under way, makes a last
[recovery copy](recovery.md) of what is unsaved, tells each client it is stopping and
removes its socket. A signal such as `C-c` in its terminal ends it at once, leaving the
copies of the last round.

## Starting

`serve` gives the server the user's home directory and [init file](configuration.md#the-init-file).
The file is evaluated before anyone is served, and never keeps the server from starting.
`connect_or_start` starts a server by running the calling program again as
`PROGRAM server --socket PATH`, which for the window, the terminal and `vyne attach` is the
one `vyne`. Any client can ask for a window with `Request::OpenWindow`
([the window's processes](gui.md#processes)).

## The socket

`VYNE_SOCKET`, or `vyne/server.sock` under `XDG_RUNTIME_DIR`, or
`vyne-<user id>/server.sock` under the temporary directory.

- The directory must be a real directory of the user's own that nobody else can enter. The
  server makes it with mode 0700, and both the server and `vyne`'s client check it, so that
  nobody else can pose as the server. The socket has mode 0600.
- A lock file beside the socket is held while a server runs. A server claims it before
  loading anything, so one that loses a race to start exits at once, with status 3. With
  the lock held, a socket left behind is stale and is removed.

## Limits

- Everyone who connects acts as one user: there are no separate identities or permissions,
  and the socket's directory is the only protection. Peer credentials are not checked.
- A session lasts until it is ended or the server stops, which by default is when its
  last client leaves. Nothing expires one, and there is
  no way to list them.
- A message for a session that no client is attached to is not sent. A client attaching
  later finds the latest in the view, until the session's next input, and all of them in
  `*messages*`.
- There is no limit on the number of connections.
- Reads and listings that never return, as on a dead network file system, keep their
  thread. Four of them stop further files from opening; editing and saving go on.
- Saving checks and then renames, so a change made by another program between the two is
  overwritten.
- Saving by rename loses extended attributes and access control lists.
- Paths must be UTF-8.
- `*scratch*` has no [recovery copy](recovery.md): if the server ends, it is lost.
- Key-press latency is [measured](../decisions/0009-features-in-scheme.md#latency) without
  painting, on one machine, and not in CI.
- Linux is tested by CI only.
- A session's two search threads last as long as it does, attached or not.

## Adding to it

- A new effect in the core fails to compile in `Core::carry_out` until it is handled. Work
  that can block goes to a pool, behind `guarded`, and always reports back.
- A new request goes in `message.rs` and `Core::request`. Check everything a client sends:
  it is untrusted, though it is the owner's.
- An element goes in the tree that `view` builds, with the focused window marked. What a
  client cannot draw is taken out afterwards, so `view` need not ask.
- Test through a client over `UnixStream::pair`, as in `tests/common`.

## Testing

`tests/server.rs` drives the server as clients do: clients editing one file at once from
their own threads (eight seeds), leaving and returning, takeover, stalled and panicking
reads and writes, a script that never ends, hostile and random bytes, a client that does
not read, stopping, a greeting without capabilities, and the socket's permissions.
Unit tests in `view.rs` cut hand-built trees to capabilities, and one in `server.rs` checks
that a greeting's are kept and used before views are compared. `tests/files.rs` covers
saving on real temporary files. `crates/vyne-cli/tests/cli.rs` runs the `vyne` binary.
