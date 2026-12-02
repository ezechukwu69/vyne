# How Vyne Board is wired (M33)

The skeleton of [the spec](CLAUDE.md), and where it differs from it. The mapping onto
Vyne's server is in [vyne-integration.md](../vyne-integration.md#where-each-piece-runs).

## Crates

| Crate | Holds | Depends on |
|---|---|---|
| `board-core` | Types: `ProjectId`, `Section` (the sidebar's seven screens) | `serde` |
| `board-ipc` | The engine's socket: versioned handshake, `Status`; `listen` and `Client` | `serde_json`, `thiserror` |
| `board-ui` | The Board window and the Night faces it draws with | `board-core`, GPUI |

None of them depends on a crate of Vyne's editor. `board-ui` takes GPUI by the same
`git` line as `vyne-gui`, so the workspace's `Cargo.lock` has one GPUI; macOS only, as the
window is. The `board` cargo feature of `vyne-cli` (on by default) turns on
`vyne-server/board` (the engine) and `vyne-gui/board` (the window, with `board-ui`).
`--no-default-features` links none of it.

## One lock, two sockets

`vyne server` claims `vyne_server::socket::claim`, the `flock` beside its socket, and
then, with the lock held, listens on `board_ipc::socket_beside(socket)`: `server.sock`
becomes `server.board.sock`, in the same `0700` directory. The engine therefore needs no
lock of its own, and a crash (`kill -9`) frees both: the next server removes the stale
sockets. The names stay short because socket paths of about 100 bytes are refused.

A connection to the engine sends `Hello { version }`, is answered `Welcome` or
`Refused { reason }`, and may then ask `Status`, which says the engine's process. A
version the engine does not speak is refused. One line of JSON per message.

## `vyne board [--project ID]`

1. `vyne_server::request_window` connects to the server and sends
   `Request::OpenWindow { kind: WindowKind::Board { project }, .. }`, the request M32 built
   for editor windows, which `WindowKind` extends (`Editor` is the default, so older
   clients still work). The server passes it on to the window process connected longest.
2. If one agreed, `vyne board` exits.
3. Otherwise this process becomes the window process: `vyne_gui::app::run_board` connects
   (starting a server if none runs), declares `open_windows`, opens the Board window, and
   keeps answering `OpenWindow` requests. It leaves with its last window.

## Launcher entries and links (M36)

`vyne launchers` (and a first run) registers `Vyne Board.app` on macOS and the `.desktop`
files on Linux: [docs/packaging.md](../packaging.md#launcher-entries-m36).
`vyne_protocol::parse_board_link` reads `vyne://board[/<project>[/<card>]]`; `vyne
vyne://board/p/c` is `vyne board --project p`, and the card rides in `Asked::Board` until
M39 opens it. On macOS the window process takes the link as an event (`on_open_urls`) and
requests a Board window with `request_window`, as `vyne board` does.

## The server stays

`vyne_server::serve(socket, keep)`: with `keep` the server does not quit when its last
client leaves. `vyne server` passes it in a build with the `board` feature, unless
`--no-keep` is given or `VYNE_NO_KEEP` is set (the server's own tests use it). `vyne stop` stops it; the tray's Quit comes in M37.

## Not built yet

`vyne mcp`, `hook`, `engine --background`, `relay --remote` and `integrations` parse and
say they are not built yet. The Board window shows the sidebar and an empty Workflow
area; it has not been looked at on screen.
