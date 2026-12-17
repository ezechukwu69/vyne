# The start screen

When Vyne opens with no file, the window shows the start screen: four tiles, and the
projects you used last. If the last run left a [session](sessions.md) and the setting
`session-restore` is `'ask`, a fifth tile, **Restore last session** (`C-x t R`), comes first
and has the keyboard, so that `RET` takes it. `M-x start-screen` (`C-c s`) shows it again at any time. It is a
[panel made from Scheme](plugin-ui.md), so it looks and works alike in the window and
in the terminal, from the keyboard and, in the window, with the mouse.

Each tile and project has an icon in the window, and a character in its place in a
terminal.

| Tile | Keys anywhere | What it does |
|---|---|---|
| Open Board | `C-c v` | Asks for the Vyne Board, the same as running `vyne board`: its window has been removed, so for now this says so |
| Open file | `C-x C-f` | Asks for a file |
| Open project | `C-x p p` | Asks for a project, then what to do in it |
| Start an agent | `C-c a s` | Opens the picker for an agent |

## Recent projects

Below the tiles are the (up to nine) projects Vyne knows, the one a file was last opened
in first, as [the project list](projects.md) keeps them. Each row has a number and two
targets:

- the project's name opens its folder; the key is the digit, `1` to `9`;
- **Board** asks for the project's board, which for now says the Board window has been
  removed; the keys are `b` and the digit.

`TAB` moves between the buttons and links, `RET` or a click presses one, and `q` closes the
screen. A project is named to the board by its root path.

The board is being rebuilt as buffers in the editor (see [the Board](board.md)).

## Whether it shows

The toggle at the bottom of the screen, and the setting `start-screen`, say whether a
session with nothing to edit begins here. The toggle changes the setting for as long as
the server runs; to keep it off, put `(set-setting! 'start-screen #f)` in your
[configuration](configuration.md).
