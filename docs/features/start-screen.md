# The start screen (M35)

For users, see [the start screen](../site/start-screen.md).

`crates/vyne-script/src/start.scm`, one of the sources every engine loads, after
`explorer.scm`. It is a component of `ui.scm` (`start-screen`), shown as the surface
`*start*` in the window the session has, so the GUI and the TUI draw the same tree.

- **Icons** are those of `vyne-client`'s `icons.rs`, drawn as in
  `docs/design/canvas/BoardStart.dc.html`. A span of a text or of a flat button names one
  as its third item; the window draws it as wide as the span's text, which is the mark a
  terminal writes. `gui-check`'s `start-screen` and `tui-start-screen` cover both.
- **Tiles and rows are buttons and links** with a `'key` and `'on-activate
  "start-activate"`; the key says what they do: `board`, `file`, `choose`, `agent`,
  `project:ROOT`, `board:ROOT`. A click or RET sends the same event, so each action has a
  mouse target. The keys are the commands `board-open` (`C-c v`, global),
  `start-project-N` (`N`) and `start-board-N` (`b N`), for `N` from 1 to 9, in `start-mode`.
- **Projects** come from `known-projects` (projects.scm), the first nine whose directory is
  still there. The project id given to the board is the project's root path, as `vyne board
  --project ROOT` takes it. A row's path is cut at the left, after `…`, to fit the card.
- **Rust:** `board-open!` (`Context::open_board`) pushes `Action::OpenBoard`, which the
  editor turns into `Effect::OpenBoard`; the server passes `ServerMessage::OpenWindow
  { kind: WindowKind::Board { project } }` to the window process connected longest
  (the same path as `vyne board`, M33), and tells the session. With none connected, as in
  a terminal-only run, the session is told that Board needs the window.
- **At start:** the window and the terminal send `Request::Command
  "start-screen-at-start"` when they begin a new session with no file; the command shows
  the screen when the setting `start-screen` is on and the session's buffer is an
  unvisited `*scratch*`. A session hook would also fire for other clients and would race
  a file named on the command line. The toggle on the screen sets the
  setting for the running server; it is not written to a file.
