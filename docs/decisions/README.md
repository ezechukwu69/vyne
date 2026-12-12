# Decision records

Each record settles one question from [PLAN.md](../../PLAN.md). Those from M0 point at
the code and output behind them.

| # | Decision | Status |
|---|---|---|
| [0001](0001-scheme-runtime.md) | One shared Steel engine for all threads, with five threading patches | Accepted with risks to review |
| [0002](0002-gpui.md) | Official GPUI from Zed's `main` branch | Accepted (chosen by the project owner) |
| [0003](0003-text-rope.md) | `ropey` 2 behind a Vyne text module | Accepted |
| [0004](0004-wire-protocol.md) | Length-prefixed MessagePack over an owner-only Unix socket | Accepted |
| [0005](0005-embedded-browser.md) | GPUI `NativeView` makes M12 feasible on macOS | Accepted for macOS; other platforms open |
| [0006](0006-license.md) | Open source: AGPL-3.0-or-later | Accepted (chosen by the project owner) |
| [0007](0007-per-author-undo.md) | Undo belongs to its author | Accepted (chosen by the project owner; conflict rules open to revision) |
| [0008](0008-command-registry.md) | The command registry lives in the core | Superseded in part by 0009 |
| [0009](0009-features-in-scheme.md) | Features are written in Scheme over Rust helpers | Boundary accepted (required by the project owner); execution design to be proven |
| [0010](0010-state-between-keys.md) | State between keys lives in the core | Proposed; partly proven by the minibuffer |
| [0011](0011-tasks.md) | Tasks are Scheme procedures on three threads of the one engine | Accepted for a first slice, with risks to review |
| [0012](0012-api-stability.md) | Version 1 of the Scheme interface is stable, held by a list a test checks | Accepted (the owner left the terms to be chosen) |
| [0013](0013-hooks.md) | The editor runs hooks by itself; those that would follow typing are not built | Accepted |
| [0014](0014-directory-editor.md) | The directory editor: Rust changes the disk, Scheme draws and asks | Accepted |
| [0015](0015-directory-explorer.md) | The directory explorer: a tree in a buffer, filtered by reading keys | Accepted |
| [0016](0016-procedure-font-lock.md) | Font lock procedures are asked about single lines, beside typing | Accepted |
| [0017](0017-wrapping.md) | The server wraps long lines, at the width the client reports | Accepted |
| [0018](0018-tree-sitter.md) | Tree-sitter, with the grammars compiled in and Zed's queries copied | Accepted |
| [0019](0019-loading-grammars.md) | Users' grammars are native libraries, opened by one crate with unsafe code | Accepted (chosen by the project owner) |
| [0020](0020-project-settings.md) | Project settings are data, agreed to by their contents | Accepted |
| [0021](0021-workspaces.md) | A workspace is a description that sessions build windows from | Accepted |
| [0022](0022-language-servers.md) | The core says which documents language servers see; the server process talks to them | Accepted |
| [0023](0023-servers-that-work-together.md) | Servers that work together are joined by declarations | Accepted |
| [0024](0024-markdown.md) | Markdown is rendered by a reader of Vyne's own | Accepted |
| [0025](0025-evil.md) | Evil is Scheme, with states as minor modes | Accepted |
| [0026](0026-processes.md) | Processes write into buffers, and the server paces them | Accepted |
| [0027](0027-evil-command-line.md) | Evil's command line is a prompt, and its leader keys are prefixes | Accepted |
| [0028](0028-git-changes.md) | Changes since the last commit come from the user's `git`, run so that it runs nothing | Accepted |
| [0029](0029-packages.md) | Packages are Git commits named in a lockfile, loaded before the init file | Accepted |
| [0030](0030-embedded-terminal.md) | The embedded terminal: Vyne owns the process, an emulator behind one trait owns the screen | Proposed; the library awaits the owner |
| [0031](0031-spelling.md) | Spelling is checked by the `spellbook` crate over a bundled Hunspell dictionary | Accepted |
| [0032](0032-helix-languages.md) | Helix's languages are a catalogue of grammars built on first use, with Helix's queries | Accepted |
| [0033](0033-markdown-live.md) | Markdown is drawn as it reads while it is edited, by concealed ranges the server computes | Accepted |
| [0034](0034-markdown-notes.md) | Notes are a folder of Markdown files with Obsidian's links, indexed in Vyne's state; tables stay drawn while edited | Accepted |
| [0035](0035-agenda.md) | Headings carry Org's states and dates in notes and Org files, and an agenda lists them by day | Accepted |
| [0036](0036-undo-branches.md) | Text typed over after an undo stays on a branch of its author's history | Accepted |

## Reproducing the evidence

Spikes are standalone packages under `spikes/`, outside the main workspace. They share
the build directory `target/spikes`.

| Command | Writes | Notes |
|---|---|---|
| `spikes/steel/run.sh` | `results-sync.txt`, `results-nosync.txt` | About 10 minutes; peaks near 3 GB of memory |
| `spikes/steel/check-patched.sh` | `results-patched.txt` | The chosen configuration, with controls; about 20 minutes |
| `spikes/steel/check-upstream.sh` | `results-master.txt` | Fetches Steel from GitHub |
| `spikes/ropey/run.sh` | `results.txt` | Writes and removes a 100 MB file |
| `spikes/protocol/run.sh` | `results.txt` | |
| `spikes/gpui/run.sh` | `results.txt` | macOS; Rust 1.100 or newer; opens windows without taking focus |
| `spikes/gpui/check-pins.sh` | `results-pins.txt` | |

All results here were recorded on 2026-11-28 on one Apple M2 laptop running macOS 26.
Timings vary between runs. Nothing has been measured on Linux.

## CI

The workflow first passed on GitHub's macOS and Ubuntu runners on 2026-11-28, at commit
`95c5752` ([run](https://github.com/ezechukwu69/vyne/actions/runs/46104496480)).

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

- The two manual checks above.
- CI runs `scripts/check.sh` for the main workspace and checks the vendored Steel
  copy, on macOS and Linux. It does not build or run the spikes.
- The Steel patches have been through short soaks and tests on one machine, and the
  host tests and ten second soak that CI runs. Nothing longer.
