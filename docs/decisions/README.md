# Decision records

Each record settles one M0 question from [PLAN.md](../../PLAN.md) and points at the
code and output behind it.

| # | Decision | Status |
|---|---|---|
| [0001](0001-scheme-runtime.md) | One shared Steel engine for all threads, with two collector patches | Accepted with risks to review |
| [0002](0002-gpui.md) | Official GPUI from Zed's `main` branch | Accepted (chosen by the project owner) |
| [0003](0003-text-rope.md) | Zed's `rope` behind a Vyne text module; Vyne is GPL-3.0-or-later | Accepted |
| [0004](0004-wire-protocol.md) | Length-prefixed MessagePack over an owner-only Unix socket | Accepted |
| [0005](0005-embedded-browser.md) | GPUI `NativeView` makes M12 feasible on macOS | Accepted for macOS; other platforms open |

## Reproducing the evidence

Spikes are standalone packages under `spikes/`, outside the main workspace. They share
the build directory `target/spikes`.

| Command | Writes | Notes |
|---|---|---|
| `spikes/steel/run.sh` | `results-sync.txt`, `results-nosync.txt` | About 10 minutes; peaks near 3 GB of memory |
| `spikes/steel/check-patched.sh` | `results-patched.txt` | The chosen configuration, with controls; about 20 minutes |
| `spikes/steel/check-upstream.sh` | `results-master.txt` | Fetches Steel from GitHub |
| `spikes/ropey/run.sh` | `results.txt` | Rust 1.100 or newer; writes and removes a 100 MB file |
| `spikes/protocol/run.sh` | `results.txt` | |
| `spikes/gpui/run.sh` | `results.txt` | macOS; Rust 1.100 or newer; opens windows without taking focus |
| `spikes/gpui/check-pins.sh` | `results-pins.txt` | |

All results here were recorded on 2026-11-28 on one Apple M2 laptop running macOS 26.
Timings vary between runs. Nothing has been measured on Linux.

## Checks that need a person

Build with `spikes/gpui/run.sh` first.

1. **Input method.** Run `target/spikes/release/gpui-spike`, switch to a Japanese or
   Chinese input source and type into the grey line. The text being composed should be
   underlined, the candidate window should appear next to it, and committing should
   leave the chosen characters.
2. **Embedded page.** Run `target/spikes/release/browser`. Check that the purple panel
   draws over the page, that the page takes clicks, scrolling and typing elsewhere
   (including with an input method), and that resizing the window looks right.

## Not yet demonstrated

- CI has never run on GitHub, because nothing had been pushed when this was written. The
  workflow's check, `scripts/check.sh`, passes with Rust 1.100.0 on macOS and in a
  Linux (aarch64) container. GitHub's runners have not been tried, and the workflow
  file has been parsed as YAML but not linted.
- The two manual checks above.
- The Steel patches have only been through short soaks on one machine.
