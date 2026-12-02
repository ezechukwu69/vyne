# Real-window check of the merged milestones (2026-12-02, main at b0705b9)

How: `vyne-tui` driven in a Rex pane (80×24, `VYNE_CANVAS=braille`, keys sent with `rex send`, screen read
with `rex capture --format=vt`), and `vyne-gui` built with the `capture` feature and driven with
`--keys` / `--capture` to a PNG. The shell has no screen-recording permission and a bare binary cannot be
granted to computer use, so a live GUI window was not screenshotted. The test project had a Rust file, a
text file and a PNG. The machine was at load ~100 from other builds, so startup took 10–20 s.

## Findings

| Milestone | TUI | GUI | Result |
|---|---|---|---|
| M30 process monitor | Lists server, `ps`, rust-analyzer, cargo with CPU and memory; **charts were blank** | **Showed `[graph: bad area item]`** on the first reading | Two bugs, both fixed (below) |
| M17 prompt | Matches appear as typed; `C-c e` makes the buffer | not captured (same code path) | Works. From a buffer with no file (`*processes*`) it silently did nothing: same cause as the M19 item |
| M17 results buffer | Headers over stretches, `⋯` gaps, `e` to edit, `C-c C-c` shows the diff, `yes` changes the file's buffer | Headers underlined, matches lit, numbers green: looks right | Works, **one bug unfixed** (below) |
| M12 images | Described as text (`pic.png: PNG 64×32, 3.8 KiB`, "this terminal does not draw pictures") | **Blank area** in the capture build | TUI text path works. Kitty drawing not tried (Rex is not a Kitty terminal). GUI blank not understood (below) |
| M19 project commands | `C-x p !` runs and shows output; `C-x p f` from `*compilation*` said "/ is in no project" | n/a | Reproduced, fixed |
| M16 debug panel | Opens with Sessions and Stack boxes showing `(empty)` | Opens with Sessions, Stack, Variables boxes | Opens. No adapter (`lldb-dap` is not installed), so nothing was debugged |
| M20 canvas | Braille charts draw after the fix, axes and bars | Axes and lines draw after the fix | Works once the width bug was fixed |

## Fixed (commits on this branch)

1. **Charts had no width** (`vyne-client/src/surface.rs`). A `row` of canvases inside a column or box was laid
   out zero columns wide, because only some kinds "fill" a column. The process monitor's two charts were
   never drawn in the terminal. A row with a stretching child now fills. Test added.
2. **First reading drew an error** (`vyne-script/src/monitor.scm`). One reading gave `canvas-area` a single
   point and the GUI showed `[graph: bad area item]`. Fewer than two readings now draws an empty chart.
3. **Project commands in `*compilation*`** (`vyne-script/src/prelude.scm`, `compile.scm`). `default-directory` of
   a buffer with no file was `/`. A compilation buffer now uses the directory it ran in. This is the M19
   report relayed from another session; it reproduced as described.

Narrow tests run: `vyne-client surface`, `vyne-script` `projects`, `tasks`, `ui`. `built_ins.rs` was not run.

## Not fixed

- **Results buffer stays in edit mode after the changes are made** (M17). After `C-c C-c` and `yes` the
  files change, but the message is `*search* is not for Vyne to write in` and the results buffer stays
  "(editing)", unrefreshed and editable (so `u` types a `u`; `C-c C-k` gets out). The cause: the answer runs
  with `*search changes*` as the current buffer, so `project-results-confirm` cannot make `*search*`
  read-only again, and the redraw is then refused. Two attempts failed (select the old window after the
  preview; let `set_text` refresh a buffer it made itself plus a deferred leave-edit). A real fix needs a way
  to set read-only and the mode on a named buffer, not only the current one. The one-undo of a replacement was
  not checked because of this.
- **Search from a buffer with no file** does nothing visible: the same default-directory cause for buffers
  other than compilations (`*processes*`, `*debug*`). The server has no directory of its own (it is started
  with `current_dir("/")`), so there is nothing to fall back to unless the client sends its directory.
- **Picture in the GUI** was blank in the capture build, even with time to load. The code path
  (`gpui::img(path)`) looks right; this may be the test platform not loading assets. Needs a look in a live
  window.
- **Kitty output** (pictures and charts as images) was not run: no Kitty-protocol terminal was available.
- **GUI debug panel** does not show the `(empty)` placeholder the TUI shows. Frame titles are low contrast in
  both clients (UI judgement: left as is).
- M19 `C-x p s`, `p v` and `p g` print "not there yet" messages, as expected for now.
- M16 was not run against an adapter.
- The M28 session is moving the built-in screens to the plugin UI. The fixes above are in `surface.rs` layout
  and three Scheme files, so they should merge cleanly.
