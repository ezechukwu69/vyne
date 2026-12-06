# GUI check: every feature, driven through the real window

`scripts/gui-check/run.py` draws the real `vyne-gui` window offscreen for each scenario of
`scripts/gui-check/scenarios.toml`, presses the scenario's keys and clicks, saves a PNG,
and compares it with a baseline and with the design in `docs/design/canvas/`. The terminal
UI is driven the same way, in a pseudo-terminal, and compared as text. Added 2026-12-04.

It needs macOS, Python 3 (standard library only), `/usr/bin/swiftc`, `git` and, for the
Jujutsu scenario, `jj`. Nothing is installed or downloaded.

## Running it

```sh
scripts/gui-check/run.py                 # everything: about 2.5 minutes on an Apple laptop
scripts/gui-check/run.py --only git-log help-function
scripts/gui-check/run.py --bless         # write baselines from what was drawn (see below)
scripts/gui-check/run.py --no-build --jobs 6
```

It builds `vyne-cli` with the `capture` feature (and `vyne-tui` and the fake ACP agent), and
compiles `imagetool.swift` into `target/gui-check/imagetool`. It exits non-zero if a
scenario fails or has no baseline. The report is `target/gui-check/report.html`.

Each run is isolated from yours: a temporary `HOME` with its own git settings, a `PATH` of
only `git` and `jj`, a private `VYNE_SOCKET`, `VYNE_CONFIG_DIR`, `VYNE_STATE_DIR` and
`VYNE_DATA_DIR` under `/tmp/vgc/NAME`, and an init file made by the scenario's fixture. The
server a capture starts leaves with its window. No language server, forge or agent of yours
is reached: the fixtures use fakes in `scripts/gui-check/fakes/` (a language server, a debug
adapter and a GitHub, all small Python programs), the fake ACP agent of `vyne-acp`, and
scratch git and jj repositories with fixed dates, authors and (for jj) ids.

## Reading the report

For each scenario the report has the design's render, the capture and the difference from
the baseline (red marks pixels that differ by more than 8 in some channel; blue is masked),
the share of pixels that differ, and pass or fail. A scenario fails when more than 0.3% of
the pixels differ (`threshold` in the scenario changes that), when it has no baseline or
when the capture failed. The last column of the summary, "design colours absent", is how
many colours of the design's CSS (colours within 12 per channel count as present) appear
nowhere in the capture. It is information about drift from the design, never a failure.
Terminal scenarios show the design and the screen drawn, with its colours.

The comparison with the design is by eye, in the report. The design is HTML laid out for a
browser, the window is drawn by GPUI, so the two are never pixel-equal; the baseline is what
makes a change fail. Some scenarios show a feature the design draws differently: the
differences found when this check was written are listed in the commit that added it and
the baseline images are what the window draws today.

## Blessing

`--bless` copies each capture to `docs/checks/gui/baseline/NAME-APPEARANCE.png` (a terminal
scenario to `NAME-tui.txt`). Look at the captures first, in the report: a baseline of a screen
that shows the wrong thing keeps passing. Bless only the scenarios you changed
(`--bless --only NAME`). Baselines are at one pixel per point.

## Scenarios that run a real program

`agent-terminal` and `tui-agent-terminal` start the real `claude` found on your `PATH` (a link to it
is put in the scenario's own `PATH`) on the scenario's temporary `HOME`, so it shows its logged-out
first screen. Nothing is typed to it and nothing is sent: the capture is of what it draws first.
The animated stars of that screen are masked (`mask`, `ignore_rows`). They need `claude` installed.

## Adding a scenario

Add a table to `scenarios.toml`:

```toml
[[scenario]]
name = "git-log"                  # also the baseline's name
design = "VcLog.dc.html"          # optional: a file of docs/design/canvas
about = "what it shows"
fixture = "git-log"               # a function of fixtures.py; "project" if left out
keys = "ctrl-x g wait-for:Recent+commits l l wait-for:Log+of"
size = "1280x800"                 # the design's size, the default
appearances = ["dark", "light"]   # dark if left out
mask = [[895, 115, 70, 200]]      # x, y, width, height of what changes with the day
```

Keys are GPUI's notation (`ctrl-x`, `alt-x`, `enter`, `down`), a click is `click:X,Y` (`right-click:X,Y` with the right button), a drag
`drag:X,Y:X,Y` (pixels), `type(some text)` types a text, `wait:MS` waits, and
`wait-for:TEXT` (`+` is a space) waits until a window or the message area shows the text.
Prefer `wait-for` to `wait`: git and the forge run in the background, and a key pressed
too early is the usual cause of a capture that differs between runs. A table drawn as a
surface (branches, worktrees, a key bar) has its text in the surface, which `wait-for` reads
too (the cells of its rows as well). Only one run goes at a time: another waits on
`target/gui-check/run.lock`, as runs sharing the working directory would clobber each other.
Something that changes with the clock (ages such as `2w`) is masked, or made fixed in the
fixture. To find the keys of a feature see `docs/site/keys.md`.

A fixture is a function in `fixtures.py` that makes the files under its directory and
returns what the window opens (`file`, `cwd`), an init file (`init`), environment (`env`) and
processes to stop (`procs`). A terminal scenario has `kind = "tui"`, keys in Emacs notation
(`C-x`, `M-x`, `RET`, `<down>`), `size = "ROWSxCOLS"` and `ignore_rows` for rows that vary.
The vc package is loaded after the init file, so a scenario that points it at a fake forge
runs the init file's command `gui-check-forge` with `M-x` first.

`wait:` and `wait-for:` are steps of the `capture` feature of `vyne-gui`
(`crates/vyne-gui/src/app/capture.rs`), as are `click:` and `drag:`.
