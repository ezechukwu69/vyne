# Vyne project plan

Source of requirements: [INSTRUCTIONS.md](INSTRUCTIONS.md), plus two added requirements:
**Vyne is multithreaded by default, unlike Emacs**, and **a terminal UI follows in a
later phase.** Font and entire-UI configuration were added to INSTRUCTIONS.md on
2026-11-28, followed by linting, formatting and debugging, shared Scheme definitions,
a rope for text storage like Zed's, documentation for every feature, a command
menu of interactive functions, project search and replace, a design scheme, status
line and tab line, workspaces, projects, incremental search, imenu, an eldoc-like
display, a message area, `C-h` help, plugin-built UI without a webview, theming
with popular open-source themes built in (on 2026-12-01 this took the place of
importing Neovim and Emacs themes), a merge editor, transient menus, and
forge integration with code review, the rule that features and modes are written
in Scheme over a Rust core, an embedded terminal, editing files on other machines
over SSH, rules in Scheme for where particular buffers open, and example usage for
every function, shown in help once chosen from its lists, and font lock from Scheme.
The owner has also provided a design for the look and feel (section 1.10).

Starting point (2026-11-28): an empty Cargo crate (edition 2024, no dependencies).
M0 decisions are recorded in [docs/decisions](docs/decisions/README.md).

Vyne is open source under **AGPL-3.0-or-later** ([LICENSE](LICENSE),
[decision 0006](docs/decisions/0006-license.md)). Dependencies must be compatible with
it: no GPL-2.0-only or source-available code.

Assumptions to correct if wrong: macOS is the first platform, Linux second, Windows
later. Sizes are relative (S, M, L, XL), not time estimates.

## Documentation for every feature

A feature is done only when both of these exist, in the same change as its code:

| What | Where | For | Covers |
|---|---|---|---|
| Documentation web page | `docs/site/<feature>.md` | Users | What it does, how to use and configure it, keybindings, limits |
| Architecture and maintenance note | `docs/features/<feature>.md` | Collaborators | How it works and why, the crates and types involved, threading, how to test and change it, known risks |

The web pages include a **Scheme function reference**: every function Vyne exposes to
Scheme, grouped by category (for example buffers, windows, UI, fonts, LSP, Git), one
page per category at `docs/site/reference/<category>.md`. Each entry gives the name,
arguments, return value, what it does, errors, which thread may call it, and an
example. A function is added to the reference in the same change that adds it. From M1,
generate these pages from the documentation attached to each registered function, so
they cannot drift from the code, and fail CI when a function has no description,
category or example, or when its example no longer runs. The same documentation,
examples included, is what the editor's help shows.

Web pages are plain Markdown with relative links and an index at `docs/site/index.md`.
[mdBook builds them into a website](docs/features/documentation.md) that GitHub Pages
publishes (asked for by the owner on 2026-11-29; built and checked locally, not yet
published). Decisions that cut across features stay in `docs/decisions/`.
This applies to every milestone below, in addition to its own "Done when".

## 1. Architecture

**Decided** items are the basis of this plan. **Spike** items are settled in M0.

### 1.1 Processes and crates — Decided

A headless server owns all editor state. Clients render it and send input.

| Crate | Responsibility |
|---|---|
| `vyne-core` | Text, buffers, selections, undo, sessions, window state, key sequences and keymap lookup, command registry ([0008](docs/decisions/0008-command-registry.md)) |
| `vyne-script` | Scheme runtime, host API, Rust helpers and the features shipped in Scheme ([section 1.9](#19-rust-and-scheme--decided)) |
| `vyne-protocol` | Message types, framing, protocol version |
| `vyne-server` | Sessions, scheduler, workers, socket listener |
| `vyne-client` | What every drawing client does apart from drawing, with the renderer seam ([client](docs/features/client.md)) |
| `vyne-gui` | GPUI renderer on `vyne-client`; a library that `vyne` runs, behind its `gui` feature (M32) |
| `vyne-tui` | Terminal client, added in M13; run as `vyne tui` from M32 (decided by the owner on 2026-12-02) |
| `board-*` | Vyne Board, from M33: crates that depend on no Vyne crate ([spec](docs/board/CLAUDE.md), [integration](docs/vyne-integration.md)) |
| `vyne-cli` | The one `vyne` binary: the window, `vyne tui`, and the commands that start or attach to a server |

Later subsystems (LSP, syntax, VCS and so on) get their own crates when they start.

- Transport is a local Unix socket, accessible only to its owner. No network listener,
  with one exception decided by the owner on 2026-12-02: Vyne Board's MCP endpoint over HTTP (M46),
  bound to `127.0.0.1`, guarded by a token, and off until a client that takes only a URL
  is connected.
- The protocol is versioned from the first message.
- The GUI, the CLI and external agents all call the same command registry.
- The view protocol must be able to describe more than monospace text (images,
  diffs, embedded surfaces), even though M1 only sends text.
- Core and protocol stay independent of the renderer, so the later terminal client
  needs no redesign: no GPUI types, no layout fixed in pixels, and key events that
  both kinds of client can produce. Each client declares what it can display.

### 1.2 State machine — Decided

```
(state, event) -> (new state, effects)
```

- Every user-visible action is a named command. Commands are Scheme functions that
  call Rust helpers ([section 1.9](#19-rust-and-scheme--decided)).
- The core does no blocking work. Effects (file IO, processes, LSP, parsing, git)
  go to workers, which send results back as events.
- Input handling is itself a state machine: key sequences, prefix keys and modal
  states are explicit states that can be tested without a window.

### 1.3 Threading model — Decided in outline

| Execution context | Does | Must never |
|---|---|---|
| GUI main thread | Input, layout, paint | Wait on the server or run Scheme |
| Core thread (single writer) | Applies transactions and state transitions | Do IO or run Scheme |
| Interactive Scheme thread | Runs key-bound commands in order | Run long jobs |
| Background Scheme thread(s) | Hooks, async commands, packages | Hold up the interactive thread |
| Worker pool and IO runtime | IO, parsing, LSP, git, processes, search | Mutate state directly |

Rules:

1. Workers and scripts read **immutable snapshots**. Rope clones make these cheap.
2. All changes are **transactions** sent to the core, tagged with the buffer version
   they were computed against. A stale transaction is rebased or rejected, never
   applied blindly.
3. No lock is held while Scheme code runs. Threads communicate through channels.
4. There is no global "current buffer". Each command receives an explicit context
   (session, window, buffer), so two commands can run at once.
5. Keys from one client are processed in order, including keymap changes made by
   the previous command.
6. Every long-running task is cancellable and reports progress.
7. Selections live in the core and are adjusted when edits arrive from elsewhere.
8. Undo is per author (person, agent or task), and each change records the command
   that made it ([decision 0007](docs/decisions/0007-per-author-undo.md)).

Rules 2 and 4 to 8 are expensive to retrofit. Their core support belongs in M1.

All Scheme threads share one engine, so definitions are common to them, and a garbage
collection pauses all of them ([decision 0001](docs/decisions/0001-scheme-runtime.md)).

### 1.4 Interaction model — Decided

The primary way the editor and the user communicate is one **vertical completion
interface at the bottom of the frame, in the style of Emacs Vertico**.

- Commands, files, buffers, projects, workspaces, symbols, search results, help,
  settings, packages, version control choices and questions from commands all use it.
- Every use gets the same behaviour: live filtering, a vertical list with a match
  count, annotations, preview, history, keyboard selection, acting on an entry or on
  free input, and exporting the results to a buffer.
- There are no modal dialogs. Short feedback goes to the message area, and longer
  output to a buffer.
- Features supply candidates, annotations, preview and actions through one Scheme
  API; they do not build their own pickers.
- Candidates are produced off the interactive path and can be cancelled.
- The server holds the state of a prompt, so the terminal client behaves the same.
  Several prompts, from different commands, are queued or nested explicitly.
- Prompts raised by background tasks and agents never take focus without the user
  asking; they are announced in the message area.

M1 builds the basic minibuffer, and M2 the full interface and its API.

A second built-in interface, **transient menus** in the manner of Emacs `transient`
(as used by Magit), gathers a command and its options: a panel at the bottom of the
frame lists keys for switches, option values and actions. It is not a dialog. When an
option needs a value chosen or typed, it uses the interface above. M2 builds it, and
features such as Git (M9) define their menus through the same Scheme API.

### 1.5 Scheme runtime — Decided in M0

[Decision 0001](docs/decisions/0001-scheme-runtime.md): Steel (`steel-core` 0.8.3) with
`sync`, **one engine shared by all Scheme threads**, as the owner requires shared
definitions. It needs five patches, the last found in M2, which Vyne carries until
upstream fixes the bugs. The record lists the rules the host must follow and the open
risks: further heap bugs, long worst-case pauses, and redefinition not reaching earlier
callers.

Keep editor state in Rust. If heap corruption appears again, fall back to using the
shared engine from a single Scheme thread, and tell the owner, because Scheme would no
longer run concurrently.

### 1.6 GPUI dependency — Decided in M0

[Decision 0002](docs/decisions/0002-gpui.md): official GPUI from the `main` branch of
<https://github.com/zed-industries/gpui>, its own repository since December 2026, with the
commit recorded in `Cargo.lock`. It needs Rust 1.100 or newer. `gpui-component` and `gpui-wry` build on a third-party
package and cannot be used, so Vyne builds its own widgets. Keep all GPUI types inside
`vyne-gui`. One exception, decided by the owner on 2026-12-02: Vyne Board's `board-ui` uses GPUI
directly, the same GPUI that Vyne's lock pins, never a pin of its own.

### 1.7 Other choices — to confirm when first needed

| Need | Starting choice |
|---|---|
| Text storage | `ropey` 2 ([0003](docs/decisions/0003-text-rope.md)) |
| Syntax | `tree-sitter` |
| LSP types | Written over `serde_json` for now ([0022](docs/decisions/0022-language-servers.md)); `lsp-types` if the owner prefers it |
| Git and JJ | Call the `git` and `jj` binaries, so user config and hooks apply |
| Wire format | Length-prefixed MessagePack with field names ([0004](docs/decisions/0004-wire-protocol.md)) |

### 1.8 Plugin user interface — Proposed

Required by the project owner: plugins create their own UI elements, in the manner of
VS Code extensions, **without a webview**. How, below and in M20, is a proposal.

- A plugin describes elements as data from Scheme. Each client draws them natively
  with its own widgets and applies the user's faces and settings. A plugin cannot run
  HTML, CSS or JavaScript, or draw pixels, and no GPUI type reaches Scheme.
- The server holds the elements and their state, sends them to clients as versioned,
  renderer-neutral descriptions, and receives events back as commands.
- Every element works from the keyboard and has a documented terminal behaviour, or
  says that the terminal client cannot show it.
- Choosing from candidates still goes through the interface of section 1.4, and there
  are no modal dialogs.
- Elements never take focus unasked, and a slow or failing plugin never delays typing
  or drawing.
- The embedded browser (M12) is for browsing; it is not a way to build plugin UI.

### 1.9 Rust and Scheme — Decided

Required by the project owner: features and modes are not written in Rust where
possible. **The Rust core is the editor and rendering; Scheme does the logic and lays
out the interface**, calling helpers written in Rust.
[Decision 0009](docs/decisions/0009-features-in-scheme.md) draws the boundary.

- Commands, modes, key bindings, prompts, search, messages, status and tab lines,
  panels, menus and the default theme are Scheme.
- Key presses are best effort: common keys may be bound straight to Rust helpers that
  the core runs without waiting for Scheme, until Scheme replaces them.
- Rust holds text and editor state, runs workers and IO, draws, and offers helpers that
  do one general job, such as searching or listing files.
- This applies to every milestone. Where a feature below names Rust behaviour, it means
  a helper; the behaviour users see is Scheme.
- A feature that could be a package is written in Scheme first (asked for by the owner
  on 2026-11-29). Where it is critical, for speed or for the safety of the user's data,
  Rust holds the logic underneath and offers it as functions, and Scheme puts those
  together into the feature.
- An exception needs a reason that was measured or a thing Scheme cannot do, recorded
  in the decision.
- Exception, decided by the owner on 2026-12-02: Vyne Board's screens are GPUI in `board-ui`, not
  Scheme, because the board's crates may not depend on Vyne's. The terminal client says
  that the board needs the window. Vyne's own start screen (M35) stays Scheme.

### 1.10 Look and feel — Decided

The owner's design is the reference for every part of the interface. Its colours, sizes
and layout are recorded in the [design scheme](docs/design/design-scheme.md). Build
each screen the design shows as it shows it. For a screen it does not show (for
example the embedded terminal or remote connections), use the same faces and layout and
show the owner before calling it done. Layout and colours are Scheme and theme data
(section 1.9), not constants in a client.

## 2. Performance budget

Proposed targets, measured in CI from M1 and adjusted after M0:

- Key press to paint: under 16 ms at the 99th percentile.
- The same budget holds while a worker is deliberately stalled. From M2 it also
  holds at the 99th percentile while a background script runs.
- **Key presses are best effort** (required by the project owner): the budget is a
  target that is measured and reported, **with no guaranteed worst case.** A key that
  runs Scheme can be delayed by a garbage collection, which pauses every Scheme thread;
  synthetic cyclic garbage caused pauses of up to 1.3 s
  ([decision 0001](docs/decisions/0001-scheme-runtime.md)). Keys bound to Rust helpers
  need not wait for Scheme, though they were measured up to 92 ms late beside cyclic
  garbage ([decision 0009](docs/decisions/0009-features-in-scheme.md#latency)).
- A 100 MB file opens without blocking input.

## 3. Milestones

Buckets (added 2026-12-02 with Vyne Board, **approved by the owner on 2026-12-02**):
**A** essential for daily use, **B** Vyne Board depends on it, **C** non-essential.
**Step** says when what is left of a milestone is built (see
[the order with Vyne Board](#order-with-vyne-board-approved-2026-12-02)): 1 finish work in
progress, 2 Board 1 to 5b with what they need, 3 the remaining A tasks, 4 Board 6
onwards, 5 bucket C. A milestone whose leftovers fall in several steps is listed where
its first leftover is built.

| # | Milestone | Size | Depends on | Bucket of what is left | Step |
|---|---|---|---|---|---|
| M0 | Spikes and foundations | M | — | Done (manual checks: A, with M25) | 3 |
| M1 | Concurrent core and first editor | XL | M0 | Done (known limits: one A, the rest C) | 3, 5 |
| M25 | Basic graphical client | M | M1 | A (checks by hand) | 3 |
| M2 | Scheme, modes and keymaps | L | M1 | Done | — |
| M24 | Graphical client | L | M2, M25 | C (Scheme lays out the frame) | 5 |
| M14 | Fonts and UI configuration | L | M2, M24 | C | 5 |
| M3 | Directory editor | M | M2 | Done | — |
| M19 | Projects | M | M2, M3 | Done; B (`ProjectRegistry` is built over it) | — |
| M18 | Status line, tab line and workspaces | L | M2, M19, M24 | Done | — |
| M4 | Tree-sitter | M | M2 | Done, to confirm (one item looks stale) | — |
| M5 | LSP | L | M2, M4, M19 | Done | — |
| M29 | Evil keybindings | L | M2, M4, M5 | C | 5 |
| M7 | Processes and compilation mode | M | M2 | Done | — |
| M27 | Basic Git: change indicators | M | M2, M7, M24 | Done | — |
| M8 | Package manager | M | M2, M7 | Done | — |
| M12 | Images and embedded browser | L | M2, M24 | A (keys while a page has focus); C | 3, 5 |
| M13 | Terminal UI | L | M2, M24 | Done | — |
| M17 | Project search and replace | L | M2, M4, M7, M8, M19 | Done | — |
| M20 | Plugin user interface | XL | M2, M14, M18 | C | 5 |
| M28 | Built-in interface on the UI framework | L | M3, M18, M20 | C | 5 |
| M30 | Process monitor | M | M7, M20 | C | 5 |
| M22 | Embedded terminal | L | M2, M7, M12, M24 | A; B (terminal launching, through M46); C | 3, 5 |
| M32 | One `vyne` binary and the window shell | M | M24, M28's slice in progress | B | 2 |
| M33 | Board 1: binary skeleton | L | M32 | B | 2 |
| M34 | Packaging: macOS app and Linux build | L | M32 | B | 2 |
| M35 | Start screen | S | M19, M20, M33 | B | 2 |
| M36 | Board 2: launcher entries | M | M33, M34, M35 | B | 2 |
| M37 | Board 3: engine and `vyne mcp` | XL | M33, M19 | B | 2 |
| M38 | Board 4: Claude Code integration | M | M37 | B | 2 |
| M39 | Board 5: Board UI | L | M36, M37, M38 | B | 2 |
| M40 | Board 5b: initial sync import | L | M37, M39 | B | 2 |
| M41 | ACP agent add-on, ACP v1 and v2 | L | M7, M22 | A and B (new) | 3 |
| M42 | Board 6: orchestrator on VyneAcp | L | M40, M41 | B | 4 |
| M43 | Board 7: routing rules | M | M39, M42 | B | 4 |
| M44 | Board 8: knowledge store | M | M37 | B | 4 |
| M45 | Board 9: worktrees, Build and Test | L | M39 | B | 4 |
| M46 | Board 10: more agents | L | M38, M22 | B | 4 |
| M47 | Board 11: remotes | L | M37 | B | 4 |
| M48 | Board 12: polish | M | M42 to M47 | B | 4 |
| M49 | Windows | XL | M32 to M36, after M48 | B, later (owner, 2026-12-02) | 4 |
| M51 | Board graph 1: agent hosts that outlive Vyne | L | M22, M37 | B (owner, 2026-12-17) | 4 |
| M52 | Board graph 2: the goal graph model | M | M51 | B | 4 |
| M53 | Board graph 3: the master | L | M52 | B | 4 |
| M54 | Board graph 4: workers and coordination | L | M53, M45 | B | 4 |
| M55 | Board graph 5: agent terminals and peek | M | M51, M22 | B | 4 |
| M56 | Board graph 6: the board's screens in Scheme | L | M54, M55, the toolkit item of M50 | B | 4 |
| M57 | Board graph 7: cut over | M | M56 | B | 4 |
| M58 | Board graph 8: the owner's decisions and the follow-ups | L | M57 | B (owner, 2026-12-17) | 4 |
| M23 | Remote files over SSH | XL | M2, M3, M7 | C | 5 |
| M10 | External commands and AI agents | L | M2, M7 | C (overlaps M37 and M41) | 5 |
| M26 | Feature packages: M6 Helix keys, M15 linting and formatting, M9 the Magit-like interface for Git and JJ, M21 forges, M16 debugging, M11 Org | XL | M8, M20 and every other milestone | C | 5 |
| M31 | LSP touch-ups | M | M5, M26 (M16), M28 | C | 5 |
| M50 | Chosen features and toolkit | XL | M20, M28 | C | 5 |

**Order:** the table and the sections below list the milestones in the order they are to
be built. A milestone added or moved is put in its place in both. The numbers are only
names, given as milestones were added, so they are not in sequence. Where dependencies
allow, work can overlap: M3, M4 and M7 need only M2.

[M26](#m26--feature-packages) comes last, after every other milestone but [M31](#m31--lsp-touch-ups), which holds what M5 left for later. M6, M9, M11, M15,
M16 and M21 are its parts: they were milestones of their own until the owner decided on
2026-11-29 that features which can be packages are built last, as packages. Basic Git is
not among them ([M27](#m27--basic-git)). Neither is Evil, once part of M6, which the
owner decided on 2026-11-30 to have built straight after M5, as
[M29](#m29--evil-keybindings), and turned into a package with M8. Nor is project search
and replace ([M17](#m17--project-search-and-replace)), which the owner decided on
2026-12-01 to have as a package that comes with Vyne, built in its own place. The same
day they put [M10](#m10--external-commands-and-ai-agents) after every milestone but M26.
Where another milestone mentions something that is a part's, such as version control
status in a project's commands, it arrives with the package.

**Tracking:** these tasks are also shown in a GitHub project, which
[a script fills from this file](docs/features/tracking.md) (asked for by the owner on
2026-11-29, and first filled that day; the project is private).

**Progress (2026-11-29):** M0 and M1 are done and merged into `main`. M0's
[manual checks](docs/decisions/README.md), with a real input method and of the embedded
browser, are still outstanding. [M25](#m25--basic-graphical-client),
[M2](#m2--scheme-modes-and-keymaps), [M24](#m24--graphical-client) and
[M14](#m14--fonts-and-ui-configuration) are each partly done; their open items say what
is left. [M3](#m3--directory-editor)'s items are built, and the owner has yet to try it.

#### Order with Vyne Board (approved 2026-12-02)

**Approved by the owner on 2026-12-02** ("Approve, I'll answer decisions"), with the
decisions below answered the same day. Nothing here is started yet. The owner asked on
2026-12-02 for a new module, **Vyne Board** (an agent-sync engine and a kanban, in the one
`vyne` binary), to be planned in ahead of non-essential work. Its spec is
[docs/board/CLAUDE.md](docs/board/CLAUDE.md), and the three traits through which it uses
Vyne are in [docs/vyne-integration.md](docs/vyne-integration.md). Board milestones 1 to 12
and 5b are M33 and M36 to M48 below; the spec numbers them 1 to 12, which would clash with
Vyne's M1 to M12.

**The Board is switched off pending review (2026-12-09):** `board` is out of `vyne-cli`'s default
features, so the installed app has none of it; `--features board` builds it, and nothing is deleted.
See [docs/board/wiring.md](docs/board/wiring.md). The effort goes to the ACP agent panel.

**The kanban is to be replaced (asked for by the owner on 2026-12-17):** the main goal is "a swarm
of agents to achieve a common goal, by having a single master to control everything and know what's
happening". A goal becomes a graph of subtasks: one master agent plans, dispatches, watches and
re-plans, and worker agents work on the nodes. Every agent survives Vyne being killed. M39's lanes and
`board-ui` are superseded by [M51 to M57](#m51--board-graph-1-agent-hosts-that-outlive-vyne),
whose plan is [docs/board/graph-plan.md](docs/board/graph-plan.md). They come in step 4, after M49 and
before the step 5 milestones, and M56 needs only M50's toolkit item, built ahead of the rest of M50.
The finished milestones below are left as they were built.

Each status below was checked against the commit that landed it, not only against its
tick here. Shas are on `main`.

**Done milestones** (no open items; each landing commit's files checked): M0 (95c5752), M1 (99678ef,
af5aab9, 648d0b9), M2 (5b028fe, 7739264), M3 (7739264), M19 (d2bfc55, 878d94c), M18 (9bc0f78,
05c543d), M5 (d2bfc55, fc79498), M7 (fc79498), M27 (8ca30d2, d02c614), M8 (a1696c1), M13
(773dad3), M17 (833a4f0, 2a8c946).

**Found while checking:**
- M4's open item (grammars linked to modes) said debug adapters wait for M16. 2ba108e
  (M16) changed `modes.rs` and `docs/site/modes.md`; the owner confirmed it done, and it
  is ticked (2026-12-02).
- M20's graph canvas has all four sub-items ticked (5c41fca, 1e429c9, 739475a) and its
  parent unticked; what is left is seeing it in a window.
- M16 (a part of M26) was built early (2ba108e, 7160104): only building before launch, a
  list of threads and a console remain.
- Branch `agent-keys-wip` (e11ee1a) was not merged, but its own message says it is
  already in 06b5e46, which is on `main`. It was stale, not a task, and the owner had it
  deleted (2026-12-02).
- No `TODO`, `FIXME`, `HACK`, `XXX`, `todo!()` or `unimplemented!()` is in the code. The
  three `#[ignore]` tests are deliberate runs by hand (50,000 files, a timing print, the
  installed language servers), not skipped work.
- [SCRATCH.md](SCRATCH.md) holds ideas "not to be implemented yet". Its ACP line becomes
  M41; the rest are bucket C and stay unscheduled.

**Step 1: finish what is in progress** (bucket A or B, or half-done work that must not be
left behind).

| Task | Bucket | Size | Depends on | Touches | State |
|---|---|---|---|---|---|
| Query-replace, `M-%` and `C-M-%` (no item here yet; it gets one in its own change) | A | S | M2 | `vyne-core` `lib.rs`, `vim.rs`; `vyne-script` `directories.rs`, `dired.scm`, `documentation.rs`, `runtime.rs`, new `replace.scm`, `tests/query_replace.rs` | Uncommitted in worktree `query-replace`; its session is running (2026-12-02 10:18) |
| M28 slice: the link element, `Popup::surface`, clicks on the tab line and workspace bar | C, finished first because it is half-done | S | M20 | `vyne-protocol` `message.rs`, `vyne-gui` `panels.rs`, `vyne-client`, `vyne-core` `ui.rs`, `vyne-server` `surfaces.rs`, `view.rs`, `vyne-tui` `draw.rs`, `mouse.rs`, `ui.scm`, `api/1.txt`, PLAN.md | Done: 1cce0fc, merged into `main` in 471ea86 |
| M12 opening any address: the `browse-url` package, `C-c B` | C, built; only committing is left | S | M12 links (965d9f9, a56a152) | `vyne-script` `browser.scm`, `packages.rs`, `prelude.scm`, `tests/ui.rs`, new `packages/browse-url/`, PLAN.md | Done: 8ce495b, merged into `main` in 001b5dc |

**Step 2: Board 1 to 5b, with the B tasks they need**, in this order: M32, M33, M34 and
M35 (side by side once M33's protocol is in), M36, M37, M38, M39, M40. Their sections below
give each item. B tasks that already exist and need nothing more: projects (M19, for
`ProjectRegistry`), the GPUI client (M24, M25), and the single-server lock
(`vyne_server::socket::claim`, from M1).

**Step 3: the remaining A tasks.**

| Task | Bucket | Size | Depends on | Touches | State |
|---|---|---|---|---|---|
| M22 `C-] C-y`: yank into a terminal | A | S | M22 | `vyne-core` `editor/processes.rs` | Done 2026-12-03: `terminal-yank`, which waits for the clipboard as `yank` does (tested in `vyne-server/tests/terminal.rs`) |
| M22 Kitty keyboard protocol | A, flagged: also B, since Claude Code and other agents run in Vyne terminals (M46) | M | M22 | `vyne-core`, `vyne-server`, `vyne-protocol`, `vyne-client`, `vyne-gui`, `vyne-tui` | Done 2026-12-05: all five flags in both emulators, with repeats and releases from both clients (a `TerminalKey` request), and OSC 8 links under Ghostty, see [Programs in a Vyne terminal](docs/site/terminal.md#programs-in-a-vyne-terminal); modifier keys alone, Super, lock keys and the base layout key are not reported |
| M22 checks: live window and real terminal | A | S | M22 | — | 6dc89fd tested against a real `sh` through the server, not by hand |
| M12 editor keys kept while a page has the keyboard | A, flagged: a page can hold keys the editor needs | M | M12 | `vyne-gui` `app/browser.rs` | Done 2026-12-04 (89758bf), not yet seen in a window |
| M25 and M0 checks by hand: physical keyboard, a real input method, Command-V, the wheel | A | S | M25 | — | Written, not tried |
| M1 known limit: one soak test hung once, unexplained | A, flagged: may hide a hang | S to find out | M1 | `vyne-script` | Looked into 2026-12-03: every engine call in the test fails after 120 s, so a true hang came from outside them, or the hang was a 120 s stall; it predates the safepoint-panic patch (2026-11-29), whose bug hung plain Steel 1 time in 1,276. `.github/workflows/soak.yml` runs the soak many times on GitHub, started by hand, to settle it |
| M41 ACP agent add-on, ACP v1 and v2, and the `VyneAcpAgent` interface | A and B, new | L | M7, M22 | `crates/vyne-acp`, `vyne-script` | Built and tested with a fake agent; seen in the GUI check against the AgentPanel, AgentPlan and AgentApproval canvases (one-line steps, inline hunk, proposed diff in the buffer, @ list, plan with NOW and p/e); not run against a real agent; open: "1 edit applied" per plan step, blocked on the protocol (ACP does not link plan steps to tool calls) |

**Step 4: Board 6 onwards**, in this order: M42 (waits for M41), M43, M44, M45, M46, M47,
M48, then M49 (Windows, later, after M48, as the owner decided on 2026-12-02).

**Step 5: bucket C, in its original order.** Each is bucket C, and its size is its own.
- M24: Scheme lays out windows, mode line and minibuffer (L; M20).
- M14: per-face font family and size (M; the owner decides on the cell grid); the rest
  of frame and widgets (M).
- M29: spelling is built (done 2026-12-06); what is left is `zw`, `zug` and spell files,
  and a dictionary for any other language, which Vyne does not fetch (the owner
  downloads one and gives it as `spell-language`).
- M12: Linux and Windows (L; Linux follows M34, Windows M49). Pages' events, link clicks
  in pages and `'script` were seen, and the events fixed, on 2026-12-03.
- M20: popups that hold a surface (finished by step 1), hover content, clicks above code and decorations that move with
  edits (M), Vyne's own packages on the framework (ongoing). The canvas was seen in a
  window on 2026-12-03.
- M28: help links, transient menus, which-key, prompts and the command menu, popups and
  hover, the status, tab and workspace lines, compatibility (L).
- M22: copy mode as a real buffer (M). OSC 8 links, mouse drags, releases and motion,
  `r` to rerun and the Rex session listing were done 2026-12-03. The Linux check is done (M34); CI still builds without Ghostty.
- M23 (XL), M10 (L), M26 in its order M6, M15, M9, M21, M16's leftovers, M11 (XL), M31
  (M, each item waiting on something; asking every server before files change was done
  2026-12-03).
- M1's other known limits (S each), and SCRATCH.md's ideas (unscheduled).

**Conflicts with work in progress, and how to sequence around them:**
- **PLAN.md:** all three step-1 worktrees edit it, at M12's links and M28's list. Their
  hunks still apply to this file (checked with `git apply --check`). Merge them first,
  then rebase this plan.
- **M32 and M33 against M28's slice:** both change `vyne-protocol/src/message.rs` and
  `vyne-gui` (`panels.rs`, and `app.rs` for the window shell). Start M32 after the slice
  is merged.
- **M35 (start screen) against query-replace:** both register Scheme sources in
  `vyne-script` `runtime.rs` and `documentation.rs`. Start M35 after query-replace is
  merged.
- **M39 (Board UI docked in the main window) against M28's slice:** both touch
  `vyne-gui/src/app/panels.rs`. M39 comes well after, so there is no overlap in time.
- **The session "Design: ACP agent and terminal agent boards"** (running in the main
  checkout, 2026-12-02) covers ground of M41 and of [the board's design](docs/design/board.md).
  Reconcile the two designs before M39 or M41 starts.
- **`Cargo.toml` and `Cargo.lock`:** every board milestone adds crates. Run board
  milestones one at a time, with one branch each, as usual.

**Decisions, answered by the owner on 2026-12-02** (each conflicted with a recorded decision
or changes what users see):
1. **One binary.** `vyne-gui` folds into `vyne`, and `vyne-tui` becomes the `vyne tui`
   subcommand, reversing M13's choice of a binary of its own (M32). Headless subcommands
   (`mcp`, `hook`, `relay --remote`) still load no GUI libraries.
2. **GPUI outside `vyne-gui`.** `board-ui` may use GPUI directly: a recorded exception to
   sections 1.6 and 1.9. The terminal client says that the board needs the window.
3. **A network listener.** The MCP endpoint over HTTP is allowed: built in M46, bound to
   `127.0.0.1`, with a token, and off until a client that takes only a URL is connected.
   Sections 1.1 and 6 say so.
4. **The server's lifetime.** "Keep syncing in background" is on by default. The server
   keeps running after the last window closes while agents are connected or the setting
   is on, and the tray icon has Quit.
5. **New dependencies** are allowed: SQLite with FTS5, a tray crate, desktop
   notifications, HTTP, the OS keychain and an ACP crate. Each is added in the milestone
   that needs it, and each is a small, maintained crate.
6. **Tests.** The spec's required tests stay: table-driven tests of state, the resolver
   and claims; two-process tests of the lock and IPC; round-trip fixtures for adapters.
   Everything else follows implementation before testing.
7. **M10** stays in bucket C.
8. **Windows** (M49) comes later, after M48.
9. **The root `CLAUDE.md` pointer** is added by the owner by hand in the main checkout,
   as the file is not tracked.

Added by the owner the same day: **everything can be driven by the keyboard** (asked for by the owner on 2026-12-02).
Every board screen, panel, card, question, form, setting, the start screen, the tray menu
and the Import review works without a pointer: each action has a key shown as a keycap,
focus is always visible, and choices go through the command menu. Each milestone with a
screen has this as an item, and a screen is not done until it holds.

Also added that day: **ACP version 2 is supported alongside version 1**, in
M41 and everywhere ACP appears (M42, M46 and [the `VyneAcpAgent`
contract](docs/vyne-integration.md#vyneacpagent)). What v2 changes, as checked on
2026-12-02, is in [the integration doc](docs/vyne-integration.md#acp-versions).

### M0 — Spikes and foundations

**Goal:** settle the choices that everything else is built on.

**Risk:** a spike fails and no candidate fits, which delays M1.

- [x] Cargo workspace, formatting, lints, tests and CI
- [x] Steel spike (section 1.5) and written decision
- [x] GPUI spike: window, large scrolling text view, IME input (input methods exercised
      through code; a manual check with a real one is outstanding)
- [x] Choose the GPUI source (section 1.6), including whether `gpui-component` and
      `gpui-wry` releases can be used together given their exact pins
- [x] Choose the text rope (`ropey` 2)
- [x] Protocol spike: round-trip latency over a local socket, wire format chosen
- [x] Short browser feasibility check, so M12 does not force a late GPUI change
- [x] Decision records in `docs/decisions/`

**Done when:** each spike has a written decision backed by running code, and CI passes.

### M1 — Concurrent core and first editor

**Goal:** a usable client-server editor that is concurrent from the first version,
with its features written in Scheme (section 1.9).

**Risk:** the largest milestone; transaction rebasing, selections and undo under
concurrent edits are easy to get subtly wrong, and every key press depends on the
Scheme runtime. Keep features minimal.

**Scope (changed by the owner, 2026-11-28):** M1 is the editor used through the
command-line client. The graphical client, window splits and the system clipboard moved to
[M24](#m24--graphical-client), modes to M2 and interface elements to M20. The owner later
brought a basic graphical client forward again, as [M25](#m25--basic-graphical-client).

**Current state (2026-11-28):** complete, accepted by the owner and merged into `main`.
All 22 items are done as worded below, some with limits noted in brackets. Latest
features: [Scheme functions that read and answer a
prompt](docs/features/prompts.md), [going to a
line](docs/features/goto-line.md), [writing to another
file](docs/features/write-file.md), [killing and saving
buffers](docs/features/buffers.md), [numeric arguments, the mark ring and
`C-l`](docs/features/arguments.md), [incremental search](docs/features/search.md), which
runs off the editor's thread, [transposing and case
keys](docs/features/case-and-order.md), [themes and settings](docs/features/style.md) in
Scheme, a replaceable Scheme function for [showing
buffers](docs/site/scheme.md#showing-buffers), a window's place kept as a line and a part
of it, and the view's [tree of elements](docs/features/protocol.md#elements).

- [x] Buffers with ropes, versions, transactions, multiple selections, undo per
      author (the server runs them; no command adds a second cursor yet:
      [notes](docs/features/text-model.md))
- [x] Text module over `ropey` 2: undo stores edits, and the file's line ending
      style is preserved
      ([decision 0003](docs/decisions/0003-text-rope.md))
- [x] Scroll text by line and offset, not by pixel position
      ([decision 0002](docs/decisions/0002-gpui.md)) (the position is kept and sent;
      M25's client draws part of a line)
- [x] State machine, command registry, explicit command context
      ([notes](docs/features/state-machine.md))
- [x] Scheme runtime in `vyne-script`: carry the patched Steel crates, follow the
      host rules of [decision 0001](docs/decisions/0001-scheme-runtime.md) and run its
      heap soak as a test ([notes](docs/features/scheme-runtime.md))
- [x] Commands run in Scheme on a script thread, as in
      [decision 0009](docs/decisions/0009-features-in-scheme.md): later keys wait,
      `C-g` interrupts, and a script cannot choose its author
- [x] Keys bound to Rust helpers run without waiting for Scheme, until Scheme replaces
      the command
- [x] Host API of Rust helpers for what M1's features use: reading and changing the text,
      selections and marks, the kill ring, messages, undo, saving, disconnecting,
      prompts, opening files, switching buffers, running commands and Rust commands for
      incremental search (Scheme cannot yet search text itself or read other buffers,
      which no M1 feature does: M2; functions for windows: M24; for interface elements:
      M20)
- [x] Every M1 command and key binding, and the default theme, written in Scheme (modes:
      M2) (every command and key is declared in Scheme and both default themes are
      Scheme; how typing, moving, deleting, the prompt's commands and incremental search
      behave is in Rust, as
      [decision 0009](docs/decisions/0009-features-in-scheme.md#consequences) records and
      the owner accepted on 2026-11-28)
- [x] Each function Vyne gives Scheme, written in Rust or Scheme, has a description, a
      category and an example usage; the Scheme function reference is generated from
      them, and CI checks that it is current and that the examples run (the
      [reference](docs/site/reference/index.md) for M1's functions, with those whose
      names begin with `%` under [internal](docs/site/reference/internal.md); tests also
      fail for a missing part and for a function Vyne defines without documentation)
- [x] Key-press latency measured through helpers and through Scheme, including beside
      a background thread creating garbage, and recorded in
      [decision 0009](docs/decisions/0009-features-in-scheme.md#latency)
- [x] Core thread, worker pool, cancellation
      ([notes](docs/features/server.md))
- [x] Server, protocol, CLI attach, headless test client
      ([server](docs/features/server.md), [protocol](docs/features/protocol.md),
      [using it](docs/site/running.md))
- [x] Renderer-neutral view and input messages, with client capability declaration
      ([protocol](docs/features/protocol.md); the server sends a client only the
      elements it declared)
- [x] Views refer to named faces and settings, with no fonts, colours or UI sizes
      hard-coded in a client (groundwork for M14)
      ([themes and settings](docs/features/style.md) are defined in Scheme and sent to
      clients that declare they draw with them; views carry no fonts, colours or sizes,
      and name a face for search matches, the rest going by [what is
      drawn](docs/features/style.md#faces); M25's client draws with them)
- [x] The view protocol has room for a versioned, extensible tree of UI elements,
      with clients declaring which kinds they support (groundwork for M20) (nothing
      made any element but one text window then; since, the server sends
      [splits](docs/features/windows.md); elements have no identity and send nothing
      back, which is M20's)
- [x] Every command that shows a buffer does so through one Scheme function that chooses
      the window, so that the display rules of M2 apply to them (`display-buffer`, whose
      procedure can be replaced; the core still shows files being opened, what a window
      shows after its buffer is killed and the buffer `write-file` asks about, because
      running Scheme when a read ends would make one session wait on another's script:
      M2)
- [x] Minibuffer with a vertical candidate list (section 1.4), used for opening files
      and switching buffers from the start, with its commands and keys in Scheme, which
      Scheme can read, select in and accept (matching: M2; drawing: M24)
      ([how](docs/features/prompts.md): `C-x C-f`, `C-x b` and `M-x` work in the
      command-line client; Scheme reads the matching candidates' text, not their notes or
      the prompt's label, and the keys as shipped run Rust helpers)
- [x] Open, edit, save; basic Emacs keys (all through the command-line client, with the
      mark, its ring and the region, kill and yank, movement by word and page, [numeric
      arguments and recentring](docs/features/arguments.md), transposing, [case
      changes](docs/features/case-and-order.md), `TAB`, [killing buffers and saving
      several](docs/features/buffers.md) (`C-x k`, `C-x s`, each answer followed by
      `RET`), [going to a line](docs/features/goto-line.md) and [writing to another
      file](docs/features/write-file.md); system clipboard: M24)
- [x] Incremental search in the buffer with `C-s` forward and `C-r` backward: matches
      update and highlight while typing, repeat and wrap, match count, previous search
      strings, cancel back to the starting point, case folding until a capital is
      typed, regular expression variant ([how](docs/features/search.md): the view says
      which stretches to highlight, the command-line client prints their places and
      M25's client colours them; the search's behaviour is in Rust, not Scheme)
- [x] Message area below the windows for short feedback and errors, which never takes
      focus, and a messages buffer that keeps their history (in the core and the view,
      shown by the command-line client and drawn by M25's)
- [x] Autosave and crash recovery, for buffers with a file
      ([how](docs/features/recovery.md); tested by killing a server, not by cutting
      power; `*scratch*` is not covered)
- [x] Choosing any kill from a list, with `M-y` when it does not follow a yank (asked
      for by the owner on 2026-12-01) (done 2026-12-01: [the list and `M-x
      yank-from-kill-ring`](docs/site/killing.md#choosing-a-kill); the kills are a
      session's own and are not kept between runs; checked by tests, not yet seen in a
      window)

Multiple selections come now because Helix editing depends on them.

**Done when:** Vyne can edit its own source; two clients attached to one server stay
consistent; a client can disconnect and reattach without losing state; randomized
concurrent-edit tests pass; the latency budget holds with a stalled worker.

So far, tested through the server: clients of one file stay consistent, including
random edits by three at once; a client reattaches with its state; other sessions go
on while a read stalls or a command never ends. With a read and a command stalled,
helper keys took 0.31 ms at the 99th percentile, painting excluded and on one
machine; CI does not measure latency yet. Vyne's own source has been edited once through
the command-line client, in a scratch copy: lines added to two files of the core, one of
2,700 lines, saved, and the core's tests passed afterwards. A forced stop with unsaved
changes, a restart, `C-x M-r` and saving restored them.

#### Left open when M1 was accepted

None of this is an item of any milestone yet.

Decided by the owner on 2026-11-28, after accepting M1, and done:

- `bind-key` also takes a command itself, as in `(bind-key "C-/" undo)`, besides its
  name ([how](docs/site/scheme.md#keys)). `newline` goes by name, being Scheme's own
  procedure too.
- The internal functions, whose names begin with `%`, are documented too.
- `accept-candidate!` may take a candidate its command never saw, when a directory
  listing arrives while the command runs ([prompts](docs/features/prompts.md)), as it
  already did.
- `~` typed in a file prompt (`C-x C-f`, `C-x C-w`) replaces the whole input with the home
  directory ([how](docs/features/prompts.md#home)).

Not decided by the owner:

- Whether to report the bugs found in Steel
  ([decision 0001](docs/decisions/0001-scheme-runtime.md)) and in
  `unicode-segmentation` ([notes](docs/features/killing.md)) to those projects.

Known limits, not fixed:

- The command-line client does not hold piped input back for a save, so a script can
  leave before hearing whether the file was written
  ([running](docs/site/running.md)).
- A socket path of about 100 bytes or more is refused
  ([running](docs/site/running.md)).
- In the command-line client, `scroll` can leave the cursor outside what is shown.
- `C-x C-s` in a prompt says that `*minibuffer*` has no file to save to.
- `C-x C-w` onto a read-only file asks about overwriting before refusing.
- Some file errors end with the system's text, such as `(os error 20)`.
- In a narrow failure case an old recovery copy can remain: another buffer was taking
  the copy over, its own copy then failed, and it was saved.
- Undo refusing to cross another author's changes has not been tried end to end,
  because clients of one server act as one user.
- One soak test run hung once, unexplained
  ([notes](docs/features/scheme-runtime.md)). Looked into 2026-12-03: it came before the
  safepoint-panic patch of 2026-11-29; `.github/workflows/soak.yml`, started by hand on
  GitHub, runs the soak many times to settle whether it still happens.

### M25 — Basic graphical client

**Goal:** see and try the work done so far in a window, before M2 builds on it. Asked for
by the owner (2026-11-28). It is the start of [M24](#m24--graphical-client), which keeps
the rest.

**Risk:** what the client lays out for itself, until Scheme does (section 1.9), could
harden into the design.

**Current state (2026-11-28):** built for macOS; not yet merged, run by CI or tried by
the owner. [Using it](docs/site/gui.md), [how it
works](docs/features/gui.md). Since given a themed title bar, a minibuffer in the owner's
style with an icon for each kind of entry, which-key and font settings (see M2 and M14).

- [x] `vyne-gui`: a GPUI window that attaches to a server, starting one if none is
      running, and shares it with the command-line client
- [x] The text window: line numbers, current line, cursor, selections and search matches;
      a start part of the way down a line; long lines move sideways to keep the cursor in
      sight (further cursors are drawn too, but no command makes one yet)
- [x] The server's themes and settings, light or dark (both checked as drawn images;
      following the system's appearance as it changes has not been tried)
- [x] A prompt with its candidates, the search line, the message area, pending keys and a
      status line that stands in for M18's
- [x] Keys sent as the protocol writes them, so that M1's keys work (checked with
      simulated keys through GPUI's dispatch)
- [x] Drawing to an image without showing a window, to check what is drawn (the
      `capture` feature, which CI does not build)
- [x] An automated check of the features built so far, driven through the real window
      with `capture` and compared with baselines and the design (2026-12-04,
      [how](docs/checks/gui.md): `scripts/gui-check/run.py`; terminal screens through a
      pseudo-terminal)
- [x] The second comparison with the design (2026-12-05), its gaps fixed: a row of keys at
      the foot for each view (`set-key-row!`, `define-key-row!`; the vc views lose their
      `*vc-keys*` window), key hints as key caps with short labels, the debugger's inline
      values only on code that has run and not in comments or strings, the TUI debug check
      in one editor window, the explorer rooted at the project, the log with the commit at
      its cursor beside it, the package table's version and source with its buttons under
      it, monitor charts filled from the right, a picture's size and format under it, the
      agent sessions' counts, project names and running time, the picker with the agents not
      on PATH folded, a plainer start screen, and vc headings at the size of the text
- [x] The third comparison with the design (2026-12-05), by eye, side by side: the status line
      draws the version control package's items (`vc-...` segments) and `agents` as chips,
      with the repository as plain text beside the buffer name (rebase: "5 commits" and "1
      dropped" each a chip), plugin headings (`ui-heading`) in bold text colour, not pink,
      status headings in the vc blue and bold with their counts muted, not underlined,
      rounded frames as cards (the surface colour behind them), the package, agent and
      process tables in cards, state and mark cells in their colours (packages), file and
      folder icons in the explorer, coloured by kind, its header without the parent path,
      chart areas tinted under their line, and the monitor's memory chart in purple
- [x] The fourth comparison with the design (2026-12-05): one status segment says several
      chips (a gap character the client splits), so the version control items take one
      segment each and the segment cap keeps its room; a row of cards lays out side by
      side (the monitor's CPU and memory); the package list has collapsible Installed and
      Off sections in the vc heading style over cards, and an actions card; agent states
      are chips with a colour behind them, with an Actions column; start screen keys as
      key caps; explorer files with their size at the right; the debug panel's sections
      as headed blocks with rules, not boxes; search file headings in the heading style;
      branch and worktree counts as chips; the rebase scenario shows fixup, reword and drop
- [x] The design's capabilities the core lacked (2026-12-05): a flat button (`'flat #t`
      with `'spans` at the left and `'right` at the right: no border, the whole width
      highlighted when chosen) drawn by the window and the terminal, used for the agent
      picker, the start screen's tiles and recent projects, and the packages actions;
      a default `line-height` of 24 (the setting already scaled the cell grid in the window
      only); packages check, beside the editor, the branch each followed for a newer commit
      and the package list has an Updates available section (`update`, and `blocked` when
      the newest wants another plugin API); the agent table's Card column (the board card
      that an agent holds, from the engine the server hosts) and state chips bordered in
      their colour
- [x] The fifth comparison with the design (2026-12-05): a flat row is a quarter of a line
      taller than its cell in the window (as far as the room under the content allows, the
      rows below moved down); the transient menu is a card at the top right of the windows
      (its title, `C-g` leave and `?` help, Arguments as `[x]` switches with caps, actions
      as caps and labels two to a row); the which-key list is headed by the keys typed so
      far; a flat button in a row takes the width the others leave, or only its content
      with `'fit #t` (a recent project's board is a control of its own again); a table's
      chip is as wide as its text and the selected row keeps it; the start screen's mark
      and rule; the agent picker's header, numbered caps, descriptions and a Start row that
      names the agent; the package list's API column, Updates available listing a package
      once, and its actions as a card; the chip faces are given to every theme
- [x] The sixth comparison with the design (2026-12-05): the agent picker as a card with its Where block (the project and its branch, a new
      worktree and its branch field, the approval mode of an agent that takes one on its
      command line, the first prompt; `p w m t i` and `1`-`9` are bound while it is open, and
      `i` says how to install an agent that is not found), the agent sessions' Actions
      column (key caps in a table cell of several spans), their Selected and Error cards side
      by side and the mode-line card, the transient menu's chosen row (arrows, `C-n` `C-p`,
      `RET`) and destructive entries (`menu-destructive`: label in the error colour with
      "asks first"), the terminal UI's menu as a card, a blame margin in tinted columns with
      the commit as a card under the line (a `vc-card` row fill drawn as a bordered box), and
      a start screen heading in a larger face (`'rows` and a face's `scale` on a surface's text)
- [x] The seventh comparison with the design (2026-12-05): the review buffer's numbered diff gutter, state chips
      and thread cards with a bar, project search as `▾ path  N matches` headings with numbered
      lines and muted context, stashes as a list beside a pane of what the stash holds
      (`*vc-stash*`), a file's history as a stepper (`C-x v h`: n newer, p older, d diff or whole
      file, RET the commit, r restore) with a timeline of the versions, a picture's zoom keys
      (`+ - 0 1` on a surface with a zoom state), the blame card with styled spans, the debug
      console under the code, and the key row of the review
- [x] The eighth comparison with the design (2026-12-05): the key bar as a grid (six columns, two lines at
      most, a chord such as `C-c C-s` as one cap; fewer columns where the words are long) in the GUI and
      the terminal UI, which both leave room for it in the rows that fit; the review's keys g and h; the
      review header with a bold title, padded state and forge chips, the forge and address at the right
      edge, the checks at the right of the branch line with a `C` checks cap (`C` opens the checks as
      `K` does), author avatars on the author line and on thread cards; review-checks as a list with
      durations beside a log pane (`*vc-checks-log*`); review-commits as a commit list in a left panel
      (`*vc-commits*`) beside the commit's diff; the comment composer as a card over the diff
- [x] The start screen's icons as the design draws them (the logo, a page, a folder, a robot, the
      Board), which any span of a surface can name, with a character in a terminal; its rule and
      rows take the whole card, and a long project's path is no longer cut at its end (asked for
      by the owner on 2026-12-13)
- [ ] The rest of the design: flat rows of exactly 30 pixels, the
      picker's `m` choices for ACP agents (their mode is set in the panel), and the scenarios
      the design pass has not yet been through in detail: diagnostics, explorer, terminal,
      agent-panel, agent-hunks, agent-terminal, git-worktrees, git-conflicts,
      git-merge-editor, git-push-rejected and the tui-* captures (they now carry the key bar's grid)
- [ ] A physical keyboard, an input method, pasting with Command-V and the wheel, tried
      by hand (written, not tried)

**Done when:** the owner can open a file in the window, edit it with M1's keys and save
it, and the window and a command-line client on one server stay consistent.

So far tested against a server in the same process, including a second client editing the
same file and a session taken up again. Drawn images were checked for editing, saving,
prompts, search, selection, wide and long lines and a narrow window. A window opened on
screen stayed up while a command-line client edited its file, and left when the server
stopped. On Linux the window was seen drawn under Wayland (M34).

### M2 — Scheme, modes and keymaps

**Goal:** open the Scheme the editor is written in to users: modes, hooks, live
changes and the completion interface.

**Risk:** calling through Scheme may be too slow for primitive edits such as
inserting a character. Measure it here; if it misses the budget, optimize the
dispatch path rather than bypass the registry.

**Current state (2026-11-29):** every item is built, not yet run by CI, and tried on macOS
only, with simulated keys and, the owner reported on 2026-11-29, by hand, where it worked
fine. Done: the [init file and
live evaluation](docs/features/configuration.md), redefinition, the API version,
[which-key](docs/features/which-key.md), commands that ask for their arguments and the
command menu, [help](docs/features/help.md) under `C-h` with links and documentation at
the cursor, [transient menus](docs/features/menus.md), [display
rules](docs/features/display-rules.md), [tasks](docs/features/tasks.md) and annotations.
At the owner's request (2026-11-29) the server now quits with its last client unless
[kept](docs/features/server.md#leaving), the window writes a first init file, a
[guide](docs/site/live.md) shows how to change the editor while it runs, and the lists
show no help until an entry is chosen, which a click does too. Also asked for: the
renderer can be [swapped](docs/features/client.md), with behaviour kept in
`vyne-client`, and [windows can be split](docs/features/windows.md) (recorded under
[M24](#m24--graphical-client)). Open, with why:

- The host API: [version 1 is stable](docs/site/stability.md); searching goes forward
  only.
- Tasks: a first slice. Beside three of them making garbage the 99th percentile of key
  latency is within the budget, but Scheme keys were seen to wait up to 550 ms
  ([measured](docs/decisions/0009-features-in-scheme.md#latency)).
- Display rules: procedures are not asked about what the editor shows by itself.
- Hooks: those that follow typing run beside it
  ([decision 0013](docs/decisions/0013-hooks.md#hooks-that-follow-typing)), so none runs
  between a command and the next.

- [x] Measure garbage collection pauses with realistic commands before the API grows
      ([measured](docs/decisions/0009-features-in-scheme.md#latency) as the time of
      Vyne's heavier commands, none past 16 ms; pauses were not timed by themselves)
- [x] Redefining a function takes effect for existing callers (functions made with
      `define`; not `struct` or macros)
- [x] Extend M1's host API to tasks, to searching text and to reading other buffers,
      and make it stable enough for users' code (done: [tasks](docs/site/tasks.md), and
      [reading and searching other buffers](docs/site/scheme.md#other-buffers),
      forward only; [version 1 of the interface is stable](docs/site/stability.md) from
      2026-11-29, with [what it keeps](docs/decisions/0012-api-stability.md) listed and
      held by a test)
- [x] Init file, live evaluation, error reporting that does not kill the server
- [x] An init form that fails is named with its line, and the other forms still run; there
      is room for 128 status segments, so Vyne's own leave yours (2026-12-12, from the
      [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md))
- [x] Looking at a repository runs none of the programs its settings name (problem 11 of the
      [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md)) (done
      2026-12-12: [what runs and when](docs/site/git.md#repositories-you-do-not-trust))
- [x] A rename changes files that are not open where the server numbers them 0, as gopls
      does (problem 12 of the [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md)) (2026-12-12)
- [x] The process monitor stops the process it asks about, and forces it (problem 13 of the
      [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md)) (2026-12-12)
- [x] `C-c d c` takes the host and port typed, and says in plain words when nothing answers
      (problem 14 of the [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md)) (2026-12-12)
- [x] A commit or a tag can be typed where resetting a branch and rebasing interactively ask
      for one (2026-12-12)
- [x] Unsaved changes of files a restored workspace opens are told of on attaching, and
      saving one without recovering keeps the earlier copy and says so (2026-12-12)
- [x] Leaving as the last client with unsaved files asks first: save and quit, quit without
      saving, or stay; in the window too; leaving waits for a formatter still at work on what
      was saved (2026-12-12)
- [x] While leaving waits for a formatter it says so, and `C-g` calls it off; a forced leave
      does not wait. That, and "Not quitting: … is not saved", now reach the message area,
      which a message sent past the editor never did (2026-12-12)
- [x] A session asks for file names, and finds projects and repositories, in the folder
      its client was started in, where a buffer and its workspace have none; the window
      opened from the Finder starts in the home folder (2026-12-12)
- [x] Async tasks and cancellation from Scheme ([how](docs/features/tasks.md): three
      threads of the one engine, whose results go to a command; needed a [fifth patch to
      Steel](docs/decisions/0011-tasks.md#a-panic-on-a-task-thread); progress reports and
      processes are not part of it)
- [x] Major and minor modes, hooks, layered keymaps, with the modes of M1's features
      written in Scheme (done: [modes, hooks and layered
      keymaps](docs/features/modes.md), with major modes chosen by file name; M1's
      prompts, search and arguments declared in Scheme as [input
      modes](docs/site/modes.md#prompts-searches-and-arguments) with hooks on coming in
      and leaving, their behaviour still Rust helpers; hooks that the editor [runs by
      itself](docs/site/modes.md#hooks) on turning a mode on or off, a client attaching,
      switching and killing buffers, opening a file, and before and after saving one)
- [x] Hooks that follow typing: after a change to the text, a move of the cursor, a
      command, or a pause (asked for by the owner on 2026-11-29, with hooks that run by
      themselves). They run beside typing, as
      [decision 0013](docs/decisions/0013-hooks.md#hooks-that-follow-typing) sets out
      (done: [`text-changed-hook`, `cursor-moved-hook`, `post-command-hook` and
      `idle-hook`](docs/site/modes.md#hooks-that-follow-your-typing); a burst of commands
      is one run, told the last command's name)
- [x] Buffer display rules in Scheme, like Emacs `display-buffer-alist`: users say in
      their init file where particular buffers open. A rule matches by buffer name,
      name pattern, major mode or a Scheme predicate, and chooses the current window,
      a window already showing the buffer, another window, a split with a direction
      and size, or a panel kept at one edge of the frame; whether it takes focus; and
      what closing it restores. The first matching rule wins, the editor's defaults
      are rules that users can override, a client too small for a rule falls back
      predictably, and a buffer raised by a background task never takes focus. Files
      being opened, the buffer a window shows after its buffer is killed and the buffer
      `write-file` asks about, which the core shows by itself since M1, go through the
      same rules without one session waiting on another's script (done:
      [display rules](docs/site/display-rules.md) by name, pattern, mode or procedure,
      with every placement, panels at the edges among them, a size, focus, closing, the
      fallback, and the editor's own showings following all but procedures, which only
      `display-buffer` asks, and a buffer raised by a [task](docs/site/tasks.md) never
      taking focus; tested by scripts and seen in drawn images, not tried by hand)
- [x] Symbols for names (asked for by the owner on 2026-11-29): settings, faces,
      themes, commands, modes, hooks, menus and rules can be named with a symbol, such as
      `'line-numbers`, and a setting that holds one of a few words takes and gives a
      symbol (done: [names and symbols](docs/site/scheme.md#names-and-symbols); strings
      are accepted as before)
- [x] Popups (asked for by the owner on 2026-11-29): a display rule makes a buffer a
      popup, at an edge or floating over the windows, chosen by name, pattern, mode or
      procedure; `C-g` or `q` puts it away, and keys bring it back or go on to the next
      without killing its buffer (done: [popups](docs/site/display-rules.md#popups);
      tested by scripts and seen in drawn images, not tried by hand)
- [x] Placement rules for the buffers Vyne writes (asked for by the owner on
      2026-11-30, passed on by another session): a rule for each known kind of buffer, a
      split to the right or below unless it suits a popup; showing a buffer comes to two
      windows at most unless set otherwise; and the leftmost window is a main one, whose
      buffer showing another never replaces (done: [where Vyne's buffers
      go](docs/site/display-rules.md#where-vynes-buffers-go) and the [`window-limit`
      setting](docs/site/display-rules.md#how-many-windows); files stay in the window you
      are in, and splitting and `C-x 4` are not limited; tested by scripts)
- [x] Windows that only inform for a while, such as help, documentation and lists, open
      as popups (asked for by the owner on 2026-11-30) (done 2026-11-30: help,
      documentation, messages, the server log, candidates and file changes come up at
      the bottom; changes to apply, the Markdown preview and an imported theme stay in
      splits)
- [x] The sections of a diff fold away and back from the arrows of its headings, and a
      diff can be made compact (asked for by the owner on 2026-11-30) (done 2026-11-30:
      [a click on a heading or TAB](docs/site/diffs.md#folding-a-diff), and C-c C-f for
      all of them; tested by scripts, the keys seen in a window, the click not tried by
      hand)
- [x] Interactive marking, like Emacs `(interactive)`: a function declares that users
      can call it and how to read each argument (buffer, file, number, choice and so
      on). Unmarked functions stay callable from Scheme but are not offered to users
      ([`define-interactive`](docs/site/scheme.md#commands-that-ask-for-their-arguments):
      text, number, choice, buffer and file; Vyne's own commands still ask for
      themselves)
- [x] The completion interface of section 1.4 as a Scheme API: candidate sources,
      annotations, preview, actions, history, matching styles (M1's prompt matches in
      Rust) and export (done: lists of candidates with notes and previews,
      [sources](docs/site/prompts.md#candidates-found-as-you-type) that find them as the
      input changes, actions as commands in a prompt, history, five [matching
      styles](docs/site/prompts.md#ways-of-matching) in Rust chosen from Scheme, and
      export to a buffer. [Matching styles written in
      Scheme](docs/site/prompts.md#a-way-of-matching-of-your-own) are named by the setting
      like Vyne's own, and run beside typing, having been
      [timed](docs/features/prompts.md#matching-actions-and-export) as too slow to run on a
      key)
- [x] A history order for the minibuffer (asked for by the owner on 2026-11-29): every
      prompt with choices can list those [used
      recently](docs/site/prompts.md#recently-used-first) first, commands and options
      alike, turned on for one prompt with `C-c C-o` or for all with a setting
- [x] Keep the recently used choices and earlier answers between runs of the server
      (done: [saved history](docs/site/prompts.md#saved-history), as the owner approved
      on 2026-11-29: off by default, turned on with the setting `save-history`, and kept
      in the state directory, apart from the configuration)
- [x] `M-:` lists the expressions evaluated before, the latest first, and runs one only
      once it is moved to (asked for by the owner on 2026-12-14) (done 2026-12-14:
      [trying code](docs/site/configuration.md#trying-code-while-vyne-runs))
- [x] Command menu in the style of Vertico: every interactive function in a vertical,
      filterable list, with history and recent commands first, prompting for arguments
      (done: `M-x` lists the marked commands, recent ones first, they ask for their
      arguments, and `M-p` recalls earlier answers)
- [x] Annotations in the style of Marginalia beside each entry: keybinding, category
      and the first line of its description; other completion lists (files, buffers,
      settings) can supply their own annotations (each command's key, category and
      description, each file's size and age, each buffer's file, what each setting is,
      and an icon for the kind of entry in the window, asked for by the owner)
- [x] Help under `C-h`, able to inspect every function the editor has, whether written
      in Rust or Scheme and whether interactive or not: describe function, key,
      variable or setting, mode and symbol at point; search by name and description
      (apropos); list the keybindings in effect ([help](docs/features/help.md))
- [x] `C-h m` shows the keys available in a mode (asked for by the owner on
      2026-11-29) (done: [for each of the buffer's modes, or with `C-u` a mode chosen by
      name](docs/site/help.md#a-modes-keys), the keys its keymap binds and what each
      runs, with links to the commands' help)
- [x] Jump from help to a definition's source (done: `s` shows the definition in the
      help buffer, the Rust of the core's commands too, and `o` [opens its file at the
      place](docs/site/help.md#where-something-is-defined), where a file is known)
- [x] Help for a function shows its example usage. The form that declares a documented
      function, for the editor's own code, users and plugins, requires one; a function
      made with a plain `define` has none, and help says so (commands require one with
      `define-command`, functions with
      [`define-documented`](docs/site/help.md#your-own-commands-and-functions), which is
      understood at the top level of evaluated code, not in files it loads)
- [x] Help opens when an entry is chosen: the command menu and the `C-h` lists show
      each name with a line about it, and its help, with its example, opens in the help
      buffer on `RET` or a click (changed by the owner on 2026-11-29 from help shown
      beside the list while moving through it; Scheme's own prompts can still give a
      preview; clicking is not yet tried by hand)
- [x] Help opens in a help buffer with links between entries and back and forward
      (names in headings and lists are marked as links; not clickable)
- [x] Eldoc-like documentation at the cursor: signature and description of the Scheme
      function being typed, shown in the message area, with the full text in a
      documentation buffer on request; sources are pluggable
      ([help](docs/features/help.md#at-the-cursor): sources are tables by mode, not
      procedures; the argument at the cursor is not marked)
- [x] Message and documentation display callable from Scheme
- [x] Transient menus (section 1.4): prefix commands that open a panel of grouped
      keys; switches and options that stay set while the menu is open; actions that
      receive them; nested menus and going back; `C-g` to leave; help for any entry
      ([menus](docs/features/menus.md); option values are typed, not chosen from a
      list)
- [x] Transient arguments can be saved as defaults and recalled from history (done:
      [`C-x s` saves them, and `M-p` and `M-n` recall what actions were given
      before](docs/site/menus.md#defaults-and-earlier-arguments))
- [x] Define and change transient menus from Scheme, including adding entries to a
      built-in menu; every entry carries a description (an entry is removed only by
      defining the menu again)
- [x] Transient menus work from the keyboard in the GUI and the terminal client
      (tried with simulated keys and the command-line client, and the owner reported on
      2026-11-29 that it worked fine)
- [x] API version number
- [x] Which-key: after a prefix, the window shows each key that can follow and what it
      runs, after a delay that can be set or turned off (asked for by the owner)
- [x] Reverting a buffer: read its file again in place of its text, asking before
      unsaved changes are replaced (asked for by the owner on 2026-11-29) (done
      2026-11-29: [`C-x x g`](docs/site/editing.md#reverting))
- [x] Several cursors made and used from the keyboard and the mouse (problem 8 of the
      [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md); the
      owner asked on 2026-12-12 for all ten to be fixed) (done 2026-12-12: [next,
      previous, skipped and every match, lines above and below, the lines of the region,
      Alt-click](docs/site/editing.md#several-cursors); every editing command acts at all
      of them as one undo step, Evil's too; completion and renaming work at one)

- [x] Text undone and then typed over can be had back (the other half of problem 8, asked
      for on 2026-12-12) (done 2026-12-12: [`M-_` and `M-+` go through every state in the
      order it was made, and `C-x U` lists them with a preview](docs/site/editing.md#text-you-typed-over);
      Evil has `g-`, `g+`, `:undolist`, `:earlier` and `:later`;
      [0036](docs/decisions/0036-undo-branches.md))
- [x] Finding a command (problem 9 of the
      [end-to-end test](docs/checks/2026-12-end-to-end-and-editor-comparison.md)) (done
      2026-12-12: `M-x` offers no internal `%` command and lists an off Evil's last,
      [every shipped prefix has a name](docs/site/which-key.md#naming-a-prefix) in the key
      hints, which show letters first, and the terminal says when nothing matches)
- [x] No dead ends in the Git screens, and what is made in a folder shows at once in every
      view of it (problems 7 and 10 of the same test) (done 2026-12-12)

- [x] Editing commands that only Evil had, or none (the rest of problem 8, asked for on
      2026-12-12) (done 2026-12-12: [rectangles and registers](docs/site/killing.md#rectangles),
      [keyboard macros, `fill-paragraph` with `fill-column`, and
      `sort-lines`](docs/site/editing.md#keyboard-macros), and
      [`occur`](docs/site/search.md#lines-that-match); registers and macros are the ones
      Evil uses)

**Done when:** every function can be found and described from `C-h`, and one without a
description or without an example that runs fails CI; choosing an entry of a help list,
by key or by click, opens its help; the command menu lists exactly the functions marked interactive,
including ones defined or redefined at runtime, in the GUI and (from M13) the
terminal; a menu with switches, options and actions can be defined entirely in
Scheme; a rule in the init file changes where a buffer opens, whichever command shows
it; every key-bound action resolves to a Scheme command; a mode with its
own keymap can be written without Rust changes; a script in an infinite loop can be
interrupted, and while a background script runs, typing meets the budget of section 2
at the 99th percentile.

### M24 — Graphical client

**Goal:** draw Vyne in a window with GPUI, as in the owner's design. Moved out of M1 by
the owner (2026-11-28), because what it draws must be checked on a screen.

**Risk:** GPUI is pre-1.0, and nothing a headless test sees shows that the window looks
or feels right.

- [ ] GPUI client that draws text windows, cursors and interface elements; window
      splits, mode line and minibuffer are laid out by Scheme, as in the owner's design
      (section 1.10) (done: the window draws [split
      windows](docs/features/windows.md), their cursors and status lines; not yet: Scheme
      lays none of it out, and there are no other interface elements; Scheme's layouts
      come with M20 and the status line's segments with M18)
- [x] Scheme functions for splitting, choosing and closing windows (done: [split, move
      the keyboard on, close, list, choose and resize](docs/site/windows.md), with
      Emacs's keys)
- [x] System clipboard: killing and yanking reach it, through messages between the
      server and the client (M25's client only pastes) (done: [what is killed or copied
      goes to it, and a yank first takes what it holds](docs/features/clipboard.md), with
      the setting `clipboard` to turn that off; tested between a server and a scripted
      client, and on 2026-11-29 both ways in a window with macOS's clipboard)
- [x] Text is drawn with the server's themes and settings (done in M25; `popup-radius`
      since floating popups came)
- [x] Search matches are highlighted (done in M25; the owner has yet to approve the
      `isearch` and `lazy-highlight` faces)
- [x] The message area is drawn, and never takes focus (done in M25)
- [x] The view's tree of elements is drawn, with the kinds the client supports declared
      (there is one kind so far, `split`; checked with simulated keys and drawn images,
      which the owner has not seen)
- [x] A window starts part of the way down a line, as the view says (done in M25)
- [x] Key press to paint is measured against the budget of section 2 (done: [measured on
      2026-11-29](docs/features/gui.md#timing-keys): 22 ms at the 99th percentile, so the
      budget of 16 ms is not met; most of the time is the wait for the window's next frame)
- [x] Resizing splits further (asked for by the owner on 2026-11-29): drag a division
      with the mouse, resize panels and popups, give widths in columns as well as
      percent (done 2026-12-01: [the resize commands change panels and popups
      too](docs/site/windows.md), a floating popup in width as well, whose edges are
      dragged and whose width [a rule can give in columns](docs/site/display-rules.md#sizes),
      as the owner asked the same day, checked by tests and drawn images; [divisions are dragged
      with the mouse](docs/site/windows.md#resizing-with-the-mouse), checked with
      simulated pointer events and not yet by hand; and [a window is given a width in
      columns](docs/site/windows.md#a-width-in-columns), exactly, as [display rules can
      ask for lines or columns](docs/site/display-rules.md#sizes))
- [x] Pop a panel or window out as a floating popup, dock it back, and move a popup to
      an edge, in Emacs and Evil keys (asked for by the owner on 2026-12-01) (done
      2026-12-01: [`C-x w u`, `C-x w d` and `C-x w H J K L`](docs/site/display-rules.md#popping-out-and-docking),
      Evil's `C-w u`, `C-w D` and `C-w H J K L`, checked by tests, not yet seen in a
      window)
- [x] Maximize and minimize a split, both ways or only in width or height, and give
      every split the size it was made with using one command (asked for by the owner on
      2026-12-01) (done 2026-12-01: [`M-x maximize-window`, `minimize-window`, their
      `-horizontally` and `-vertically` forms and `C-x +`](docs/site/windows.md), with
      `C-w _`, `C-w |` and `C-w =` in Evil; not yet seen in a window)
- [x] The command menu as the [modernised design](docs/design/design-scheme.md#command-menu)
      draws it (added 2026-11-29): a panel set in from the window's sides and bottom,
      rows with rounded corners, and keys as keycaps (done 2026-12-01, checked in drawn
      images; the owner has yet to approve it)

**Done when:** Vyne's own source can be edited in the window; a graphical and a
command-line client on one server stay consistent; the owner has seen each screen.

### M14 — Fonts and UI configuration

**Goal:** configure fonts and every visible part of the editor from Scheme, with
changes applying live.

**Risk:** a large settings surface is hard to keep consistent between the GUI and the
terminal client, and a bad configuration can leave the editor unusable.

- [x] Fonts: family, size, weight, style, line height, ligatures and OpenType
      features, fallback fonts (CJK, emoji, symbols), per-face overrides, text
      scaling at runtime, listing installed fonts (done in the window; a size for each face came with the item
      below and [a family for each face](docs/site/themes.md#families) with its step 4, in
      buffers' text only; a face can have [a weight](docs/site/themes.md#weights),
      bold and italic of its own. Ligatures, features, fallbacks, weight, style, the
      interface font and the cursor after wide characters were checked on 2026-11-29 in
      drawn images of the window on one Mac, where `text-rendering` made no difference;
      the owner tried the window and reported on 2026-11-29 that it worked fine, without
      saying which settings)
- [x] Variable font sizes (asked for by the owner on 2026-12-03, reversing the line above):
      a face may have a size relative to the editor's, such as 1.4 for a heading, and
      Markdown, Org and help headings, the start screen and plugin surfaces use it.
      Proposed, in build order: (1) the wire's `Face` carries a scale and every client
      reads it, the terminal client ignoring it; (2) the window lays each line out at the
      height of its largest text, so lines differ in height, and scrolling, the cursor,
      mouse hits and the line numbers' gutter follow the real heights; (3) within a line,
      columns come from the shaped text's real advances, not a cell width, for cursor
      movement by column, wrapping and selections; (4) a family per face, for proportional
      text in prose and headings; (5) checked by capture and with typing timed in a long
      file of mixed sizes. Risk: everything that counts in cells (wrapping, rectangles,
      visual line moves, Evil's columns) must read positions from the layout instead
      **Built:** steps 1 and 2 are built (on 2026-12-03, in F1a of M9): a face has a
      `scale` from 1.0 to 3.0, which the window of the app draws, each line as tall as its
      largest face, with the cursor, selections, line numbers and mouse hits following
      the real heights, and lines wrapped by their larger cells; the server fits lines to
      the window by those heights for a client that says it draws so, and the terminal
      does not. F1b (2026-12-03) did the spots on the cell grid (the end-of-line cursor,
      line breaks, indent guides, whitespace marks and an input method's text are drawn
      by the size of the text at them), made the cursor-following count the faces of
      syntax, language servers and decorations as the window's fitting does, and gave
      `#` and `##` headings in Markdown files the scales 1.4 and 1.2 in the default
      theme. Step 3 (2026-12-05): wrapping, `next-line` and
      `previous-line` and their goal, paging, scrolling, cursor-following and Evil's `gj`
      and `gk` go by the width of each stretch of a line and by lines' heights, in a client
      that draws scaled faces; rectangles, tab stops, Evil's `|`, block selection and the
      columns Evil keeps count characters, and what is more than a few windows off is
      reckoned at the editor's size. Step 4 (2026-12-05): a face has a `family`,
      drawn by the window in buffers' text; the window measures each family's ASCII
      characters and the server wraps and moves by them. Popups, the status line and
      plugin panels keep their fonts, kerning is not counted and characters outside ASCII
      count as the widest. Step 5 (2026-12-05): the window is checked by
      the `mixed-sizes` scenario of [the GUI check](docs/checks/gui.md) (scaled headings, a
      wrapped heading with inline code, prose in a proportional family, dark and light),
      and `latency -- scaled` was run in a debug build at a load average of 5 to 6, twice:
      with scaled faces the median was 4.9 to 5.0 ms a letter and 3.4 to 3.6 ms a `C-n`,
      against 3.3 to 3.6 ms and 1.5 to 1.6 ms without. So `C-n` cost a little over twice
      as much then. Much of that was every face of every theme being looked at, each time a run
      of lines was measured, for whether any had a family; that is now found when faces
      change (2026-12-06, measured the same way at a load average of 4 to 5): the median
      `C-n` went from 3.5 to 3.7 ms to 2.8 to 2.9 ms and a letter from 5.0 to 5.5 ms to
      4.5 to 4.6 ms, against 1.5 to 1.6 ms a `C-n` without sizes. The rest was
      the syntax of the lines, asked and named again by the command, the scrolling and the
      view. The answer of the highlight query is now kept for the text's version and tree,
      with 32 lines around, and the faces are named once for each capture (2026-12-06, the
      builds before and after run in turn, twice, 20 s each, debug, at a load average of 4 to
      7): the median `C-n` with sizes went from 2.8 to 3.3 ms to 1.9 to 2.2 ms, against 1.5 to
      1.9 ms without, and a letter, parsed anew each time, from 5.1 to 5.3 ms to 4.5 to
      5.0 ms. Keeping the query's answer alone left the median `C-n` about where it was (2.8
      to 3.0 ms); most of the gain is from naming the faces once. A
      release build has not been timed, nor typing in a proportional family, which the
      latency example does not do. The places that use sizes (2026-12-05): Markdown headings in files and where
      shown formatted, the section lines of `*help*`, the start screen's title, the vc
      status screen, and any plugin surface that gives a `text` a scaled face. There is no
      Org support to hang headings on: that is [M11](#m11--org-features), and its headings
      are to use sizes when it is built.
      F1d (2026-12-03) timed typing in a 20,000-line Markdown file of headings and wrapped
      lines, scrolling through them (`latency -- scaled`, recorded in
      [decision 0009](docs/decisions/0009-features-in-scheme.md#latency)): with scaled
      faces the median was 0.7 ms and the 99th percentile 4.5 ms (8.5 ms at worst), against
      0.1 to 0.2 ms and 0.2 to 1.1 ms without, so within the 16 ms budget but 3 to 20
      times slower, from weighing each line by a syntax query on every key. Weighing the
      window's lines with one query (`Editor::line_weights`), and only the window's rows of
      lines before the cursor, brought it to a median of 0.2 to 0.7 ms and a 99th
      percentile of 0.4 to 1.3 ms, against 0.1 to 0.6 ms and 0.2 to 1.2 ms without.
      Painting is not included, as the example has no GUI.
- [x] Themes: named faces and colours, light and dark, following the system
      appearance, themes shareable as packages (once M8 exists) (done: [named faces and
      two themes that follow the system's appearance](docs/site/themes.md), and on
      2026-12-01 [themes shared as a package](docs/site/themes.md#sharing-themes-as-a-package),
      with how to [add more](docs/site/themes.md#adding-more-themes); a package of
      themes was installed from a local repository in a test, none from the network)
- [x] Font lock from Scheme (asked for by the owner on 2026-11-29): users, plugins and
      modes say which text is drawn in which face, by a regular expression (the whole
      match or a group of it) or by a Scheme procedure given a stretch of text. A rule
      belongs to a major or minor mode or to one buffer, is added and removed while the
      editor runs and takes effect at once. New faces can be defined, which themes can
      override. Typing never waits for it: patterns are matched in Rust over the text in
      and near sight, and a slow or failing procedure is stopped and reported
      ([decision 0009](docs/decisions/0009-features-in-scheme.md)). Proposed: search
      matches and the selection are drawn over it, and it is drawn over syntax
      highlighting (M4) where the two disagree (done: [rules by
      pattern](docs/site/font-lock.md) for modes and buffers, new faces, search matches
      and selections drawn over them, matched in Rust over the lines in sight, and typing
      was [timed with 95 rules](docs/features/font-lock.md#typing-never-waits-for-a-script).
      [Rules by procedure](docs/site/font-lock.md#a-procedure) are asked about one line
      at a time beside typing, and one that is slow or fails three times in a row is
      removed and reported ([decision 0016](docs/decisions/0016-procedure-font-lock.md));
      how long procedures take was not measured)
- [x] User themes: write or change a theme in Scheme, build on another theme,
      override single faces, and preview and switch themes live from the completion
      interface (done: [`define-theme`, `derive-theme`, `set-face!` and
      `load-theme`](docs/site/themes.md#trying-themes), which draws with the theme
      selected in its list until it closes; tried on 2026-11-29 in a drawn image)
- [x] Theme import from Zed: each becomes an ordinary Vyne theme file the user can
      edit, with a published mapping to Vyne's faces (including syntax and terminal
      colours), a report of what could not be carried over, and the author and licence
      where the file states them (done: [Zed theme files
      import](docs/site/themes.md#importing-a-theme-from-zed); a Gruvbox theme was
      imported, evaluated and loaded in a drawn image on 2026-11-29)
- [x] Popular open-source themes built in (asked for by the owner on 2026-12-01, in
      place of importing Neovim and Emacs themes): major themes written again as Vyne
      themes and shipped with it, light and dark where the original has both, giving
      every face Vyne Night and Day give, terminal colours too (done: 28 themes in
      `vyne-script/src/themes.scm`, [listed](docs/site/themes.md#built-in-themes):
      Catppuccin, Dracula and Alucard, Everforest, Gruvbox, Kanagawa, Nord, One, Rosé Pine,
      Solarized and Tokyo Night, with the original colours read from the files each
      licence names; `the_built_in_popular_themes_load_and_apply` checks each loads and
      applies. Defaults the owner may reverse, from the questions of
      [docs/theme-licences.md](docs/theme-licences.md): the originals' names are kept;
      Gruvbox (dark and light, medium contrast) was added on 2026-12-01 once the owner
      accepted its declared MIT without a licence text; One's terminal colours
      come from One's own palette, with no third-party port; Nord is dark only; Tokyo
      Night is the original's Night, Storm and Light, not the Apache-2.0 Moon and Day)
- [x] A theme is built in only if its licence, read in its own repository, is
      compatible with Vyne's AGPL-3.0-or-later (such as MIT, BSD, ISC, Apache-2.0,
      GPL-3.0 or CC0): none with no licence, a proprietary one, a limit on use such as
      non-commercial, or GPL-2.0 only. Each ships with its authors, source, version and
      licence text in a file of notices, and keeps its name only where its terms allow
      (done: [the licences read](docs/theme-licences.md), all MIT, and the [file of
      notices](docs/theme-notices.md))
- [x] Proposed: Vyne Night and Day stay what a new user sees until the owner chooses a
      built-in theme as the default; built-in themes keep the original's colours, and
      those below the design's contrast are listed (done: the [contrast
      list](docs/theme-notices.md#contrast); the owner has not chosen another default)
- [x] Current-line highlight (cursorline), customizable from Scheme (asked for by the
      owner on 2026-11-29): turn it on or off, everywhere or for a mode or a buffer;
      change its face without writing a whole theme; changes apply at once. Proposed:
      choose whether it covers the whole row, the line number or both, and whether only
      the focused window has it. Today it is always drawn, in the focused window, in the
      theme's `current-line` face, so only another theme changes it (done: [off, the row,
      the text or the number, in unfocused windows too, and its face without a
      theme](docs/site/themes.md#the-cursors-line), each [for a mode or a
      buffer](docs/site/themes.md#settings-for-some-buffers) too; seen in drawn images, not
      tried by hand)
- [x] Text area: cursor shape, colour and blink; line numbers and gutter; wrapping; indent guides; whitespace; scrolling (done:
      cursor shape, and colour through the theme;
      [line numbers absolute, relative or off](docs/site/themes.md#line-numbers);
      [marked spaces and tabs, and indent guides](docs/site/themes.md#blanks-and-indentation);
      [lines kept around the cursor](docs/site/themes.md#scrolling) as it scrolls;
      [wrapping of long lines](docs/site/themes.md#long-lines) by the server, off unless
      asked for ([decision 0017](docs/decisions/0017-wrapping.md)), of whose cost
      [only parting one line was measured](docs/features/windows.md#wrapping). Blanks
      and indentation were seen in a drawn image; blinking and wrapping in a window on
      one Mac on 2026-11-29)
- [x] Smooth scrolling and a faster window (done 2026-12-09: the GUI scrolls by parts of a line for a
      trackpad, eases a wheel's lines over 140 ms and slides the text on the jumps the server makes, with
      the `smooth-scrolling` setting ([themes](docs/site/themes.md#scrolling)); the server answers a scrolled
      window about four times faster in a debug build; numbers, and what was not checked (a real trackpad,
      the OS "reduce motion" preference, which GPUI does not pass on), in
      [the note](docs/checks/2026-12-smooth-scrolling-and-frame-time.md))
- [x] Frame and widgets: mode line and header line contents and layout, minibuffer
      and command palette placement, completion popups, tabs, split dividers,
      scrollbars, spacing and padding, showing or hiding each element (done 2026-12-05:
      [status and tab line segments](docs/site/status-line.md), the tab line serving as
      header line; `prompt-position`; dividers, scrollbars, spacing and the show-or-hide
      settings, with [`status-line`](docs/site/status-line.md#colours-and-hiding)
      hiding the status line in both clients; `message-area-height` 0 gives the message area no room, seen in a
      gui-check image)
- [x] Application window: title bar, decorations, opacity, background, initial size
      (the title bar is drawn in the theme's colours) (done:
      [settings](docs/site/gui.md#how-the-window-looks) hide the title bar with its
      buttons, make the background behind the text translucent or blurred, and set the
      size a window opens at; the background's colour is the theme's. Tried on 2026-11-29
      in a window on one Mac)
- [x] Defaults, then global, major mode, minor mode and buffer overrides; each
      setting is typed and documented (done: [overrides by mode, buffer or name
      pattern](docs/site/themes.md#settings-for-some-buffers) of the cursor and line
      number settings, of `documentation-at-cursor` and of settings a user defines, read
      with `buffer-setting`, and types and descriptions of Vyne's own settings. Fonts,
      sizes and the other settings are the same everywhere on purpose: they lay out the
      whole window or belong to no buffer)
- [x] Invalid settings are reported and ignored; a safe start mode skips user
      configuration (done: a value a setting does not take, of the wrong kind or out of
      range, [is refused with what it takes](docs/site/themes.md#settings); a failing
      init file is reported, and `VYNE_NO_INIT` skips it; the window names a font or a
      theme there is none of, and draws with another, as checked on 2026-11-29 in a
      drawn image)
- [x] A documented terminal behaviour for each setting (a terminal chooses its own
      font) (done 2026-12-01: [every setting](docs/site/terminal.md#settings) is used,
      ignored or not drawn there; read from what the terminal client draws, not tried in
      each terminal)
- [x] The margin beside the text, with its marks and line numbers, as wide as a setting
      says, and wider where what is set would not fit them (asked for by the owner on
      2026-11-30) (done 2026-11-30: the setting margin-width; seen in a window at 0,
      with a sign, and at 6)
- [x] An outline round the popups beside the cursor that stands out from what is behind
      them (asked for by the owner on 2026-11-30) (done 2026-11-30: the face
      popup-border, else subtle)
- [x] Indent guides turned on and off in a buffer by a command, beside the setting that
      says how far apart they are drawn (asked for by the owner on 2026-11-30)
      (started: the setting indent-guides draws them, for all buffers or some; there is
      no command yet) (done 2026-11-30: M-x toggle-indent-guides, which has no key)
- [x] The indent guide of the cursor's block stands out (asked for by the owner on
      2026-12-01) (done 2026-12-01: [in the window](docs/site/themes.md#blanks-and-indentation),
      of the lines on screen; the terminal client draws no guides; checked by a layout
      test)
- [x] The columns between tab stops, and whether indenting inserts spaces and how many,
      as settings, with a file's EditorConfig files counting before what is set for its
      mode (asked for by the owner on 2026-11-30) (done 2026-11-30: tab-width, and
      indent-unit, with which TAB now inserts spaces; of EditorConfig only indentation)

The server owns the settings and each client applies the ones it supports. Defaults
come from the [design scheme](docs/design/design-scheme.md).

**Done when:** every setting can be changed from the init file or at runtime without
a restart; GUI and terminal clients attached to one server each apply what they
support and say what they ignore; a broken theme or a missing font falls back to
defaults; a Zed theme imports, applies and reports what it dropped; each built-in
theme applies and ships with its notices; a theme installed as a package can be chosen;
a font lock rule written in an init file highlights the text it names in the GUI and
(from M13) the terminal, without slowing typing.

### M3 — Directory editor

**Goal:** manage files from inside the editor, as in dired.

**Risk:** applying edited file names can destroy data, for example with swaps,
collisions or a directory that changed on disk since it was listed.

**Current state (2026-11-29):** a [directory listing](docs/site/dired.md) opens, marks,
deletes, copies and renames, also by editing the names ([how it
works](docs/features/dired.md), [choices](docs/decisions/0014-directory-editor.md)), and
an [explorer](docs/site/explorer.md) shows folders as a tree in a side panel
([choices](docs/decisions/0015-directory-explorer.md)). Deleting is permanent, nothing is
written over, and a file cannot be renamed to another file system. Tried on screen with a
small project, only with the keys that can be sent to a window in the background. In a
test build on the development Mac, a directory of 100,000 files was listed in about a
second, and applying the listing held the script thread for about a tenth of one; drawing
it in a client was not measured.

- [x] Dired-style major mode: navigate, mark, copy, move, delete, rename
- [x] Edit file names as text and apply the changes after a preview
- [x] Async listing and file operations, filesystem watching (done: listing and
      operations run as tasks, and a directory being shown is looked at once a second for
      files added, removed and renamed; writes to a file are not noticed)
- [x] A directory explorer in the style of snacks.nvim, as a second way to work with
      directories, with a setting for which of the two opens one (asked for by the owner
      on 2026-11-29): a tree in a panel at the side, with folders opened and closed in
      place; filtering as you type; keys to add, rename, copy, move and delete, to copy
      and paste paths, to show hidden and ignored files, and to follow the file being
      edited. A Scheme package over the helpers above (proposed). It is built
      before the interface framework of M20, so as lines in a buffer until
      [M28](#m28--built-in-interface-on-the-ui-framework) moves it (proposed) (done
      2026-11-29: [the explorer](docs/site/explorer.md); ignored files are those that
      `.gitignore` files name, not git's global or per-repository excludes)

**Done when:** a very large directory lists without blocking input; destructive
operations ask for confirmation; partial failures are reported per file.

### M19 — Projects

**Goal:** work with a project as a unit, covering what `project.el` does in Emacs.

**Risk:** detecting the wrong root misleads search, language servers and builds, and
project-local configuration can run untrusted code.

- [x] Project detection from version control roots and marker files, with nested
      projects and manual overrides
      (done 2026-11-29: version control directories and `.vyne-project`, then the
      `project-markers` files; the nearest wins)
- [x] Known-projects list: add, switch, forget
      (done 2026-11-29: opening a file remembers its project; `C-x p p` switches,
      `project-forget-project` forgets; 2026-12-02: `C-x p a` (`project-add`,
      `add-project!`) makes any directory a project by hand, kept between runs)
- [x] Find file, find directory and switch buffer within the project, respecting
      ignore files, indexed on workers
      (done 2026-11-29: `C-x p f`, `C-x p d` and `C-x p b`; git's global excludes are
      not read)
- [x] Project commands: open the root in the directory editor, shell, run command,
      compile (M7), search and replace (M17), version control status (M9), kill all
      project buffers
      (done 2026-12-01: `C-x p D`, `C-x p k`, `C-x p !` (run command), `C-x p c`
      (compile) and the same in `C-x p p`; shell (`C-x p s`), search (`C-x p g`) and
      version control status (`C-x p v`) list the root and run the first command of the
      names M22, M17's package and M9 will give, and say so until there is one; see
      [the user page](docs/site/projects.md#what-waits))
- [x] One project API used by language servers, formatters, debugging and the status line
      (done 2026-12-01: `vyne_core::project` finds roots for projects and for language
      servers; `project-directory` for programs that run in a project, `open-projects`,
      `project-data` kept between runs and `project-state` held while running, each
      per project and cleared by `forget-project!`; the status line, workspaces,
      compilation, Evil and language servers use it; formatters run in the language
      servers; [the API](docs/features/projects.md#the-project-api) is what M16's debug
      configurations are to use)
- [x] Project-local settings, with a trust prompt before running anything from them
      (done 2026-11-29: `.vyne-settings` is read as data, nothing in it is run, and it
      applies only once agreed to; decision 0020)
- [x] Extensible detection and command list from Scheme
      (done 2026-11-29: `add-project-finder!` and `define-project-command!`)
- [x] Bookmarks: places in files kept by name between runs, as Emacs's (asked for by the
      owner on 2026-12-01) (done 2026-12-01: [`C-x r m` and `C-x r b`](docs/site/bookmarks.md),
      [a list to rename and take away from](docs/site/bookmarks.md#the-list) (`C-x r l`),
      places found again by the text about them, files of directory listings, and servers
      taking turns to write; a file renamed in a directory listing or the explorer is
      followed, and one renamed any other way is not; checked by tests, not yet seen in
      a window)

**Done when:** opening any file in a repository finds the right root; finding a file in
a large project stays responsive; nothing from an untrusted project runs without
consent.

### M18 — Status line, tab line and workspaces

**Goal:** see the state of each window at a glance, switch buffers from tabs, and keep
separate sets of windows and buffers for separate tasks.

**Risk:** a slow status segment delays every frame, and workspace state shared between
several clients can surprise the user.

Appearance follows the [design scheme](docs/design/design-scheme.md).

- [x] Status line per window, made of Scheme segments with a side and a priority;
      defaults for editing state, buffer, position, mode, diagnostics, version
      control, language server and task progress (done 2026-12-01: [the
      segments](docs/site/status-line.md), with the editing state, such as Evil's, the
      counts of errors and warnings and the buffer's language servers added; tested
      with a stand-in server)
- [x] Segments update from events and cached values, never by doing work while painting
      (done 2026-11-29: procedures run beside typing and the text is kept by buffer; a
      test holds one in a loop while keys are handled)
- [x] Tab line per window: open, close, reorder, move to another window, modified
      mark, distinct names, preview tabs, overflow scrolling (done 2026-11-29:
      reordering and moving by command, not by dragging; previews come from the
      explorer and a function for commands)
- [x] Tabs as the [modernised design](docs/design/design-scheme.md#tab-line) draws them
      (added 2026-11-29): rounded outlines, with the focused window's active tab
      edged in the accent colour (done 2026-11-29, checked in a captured window)
- [x] The branch and diagnostics in the status line drawn as labels, as in the
      [modernised design](docs/design/design-scheme.md#type-and-spacing) (added
      2026-11-29) (done 2026-12-01, checked in drawn images, with sample counts for the
      diagnostics; the owner has yet to approve it)
- [x] Workspaces: create, rename, switch, close and reorder; each keeps its window
      layout, buffer list and working directory; move a buffer between workspaces
      (done 2026-11-29: reordering by command, not by dragging; a workspace keeps no
      folds or marked places, as [decision 0021](docs/decisions/0021-workspaces.md)
      says)
- [x] A workspace per project (M19) on demand, and a workspace bar
      (done 2026-11-29: `C-x t P`; the bar shows once there are two, checked in a
      captured window)
- [x] Buffer display rules (M2) can send a buffer to a named workspace
      (done 2026-11-29: a place written `workspace:NAME`)
- [x] Save and restore workspaces across server restarts, tolerating missing files
      (done 2026-11-29: checked by stopping and starting a server)
- [x] Each client chooses its workspace; define what two clients on one workspace see
      (done 2026-11-29: each has its own windows, built from the workspace as it was
      last left)
- [x] The status, tab and workspace lines coloured and hidden from Scheme, and what tabs
      and workspaces read said there (asked for by the owner on 2026-12-01) (done
      2026-12-01: [writing your lines in
      Scheme](docs/site/status-line.md#writing-your-lines-in-scheme); checked by tests
      and drawn images)
- [x] Colours on the status line, the editing state's by which it is, as the
      [design](docs/design/design-scheme.md#status-line) has them, and faces for a segment
      or parts of its text from Scheme (asked for by the owner on 2026-12-14) (done
      2026-12-14: [colours](docs/site/status-line.md#colours-and-hiding), in both clients)
- [x] Commands that hide and show the tab line and the workspace bar (asked for by the
      owner on 2026-12-14) (done 2026-12-14: `toggle-tab-line` and
      `toggle-workspace-line`; the settings were there)
- [x] A status line as N Λ N O Emacs has it, the default: a badge (RW, RO or \*\*),
      the buffer's name in bold, its mode and branch, and line:column, in a quiet bar
      above the text; `status-line-style` and `status-line-position` choose the classic
      style and where the line stands (added 2026-12-16)
- [x] Segments of your own on the tab line and the workspace bar, as on the status line
      (asked for by the owner on 2026-12-01) (done 2026-12-01: [declared as the status
      line's are](docs/site/status-line.md#on-the-tab-line-and-the-workspace-bar),
      checked by tests and drawn images; they cannot be clicked, which waits for M20)
- [x] Commands marked interactive, Emacs keybindings (Evil and Helix come with M6), and
      terminal behaviour (done 2026-12-01: the commands and the Emacs keys earlier; the
      terminal's lines are [described](docs/site/status-line.md#in-the-terminal) and
      tested against a server, not seen in a real terminal)

**Done when:** switching workspaces restores layout and buffers in both clients (the
terminal client from M13); workspaces survive a restart; a slow segment does not delay
typing.

### M4 — Tree-sitter

**Goal:** structural understanding of code without blocking typing.

**Risk:** grammars are native code that must be built and loaded, and their quality
and versions vary.

- [x] Incremental parsing on workers, against snapshots (done 2026-11-29: see
      [how syntax works](docs/features/syntax.md))
- [x] Highlighting, indentation, folding, structural selection (done 2026-11-29:
      [highlighting, and moving over and selecting parts](docs/site/syntax.md),
      [indentation](docs/site/syntax.md#indentation) in thirteen languages and
      [folding](docs/site/syntax.md#folding); Scheme, YAML and Markdown are among
      those without rules of indentation, and Markdown's headings do not fold)
- [x] Grammar configuration in Scheme (done 2026-11-29: the `grammar` setting,
      `syntax-query!`, and [grammars of your own](docs/site/syntax.md#grammars-of-your-own))
- [x] Grammars connected to major modes: a mode names its grammar, and a rule can also
      link one to files by a regular expression over their names, for some of a mode's
      files or whatever their mode (asked for by the owner on 2026-11-29). The same two
      ways of linking serve language servers (M5) and debug adapters (M16) (started:
      both ways link grammars and language servers (M5, done 2026-12-01: see
      [language servers](docs/site/language-servers.md)); debug adapters done with M16 in
      2ba108e, confirmed by the owner on 2026-12-02)
- [x] Imenu: list the code symbols of the buffer (functions, types, headings and so
      on) as a hierarchy in the command menu (M2), with annotations, grouping by kind,
      preview while moving through entries, and jump on selection; symbol queries per
      language are configurable (done 2026-11-29:
      [`M-g i`](docs/site/syntax.md#symbols), with C-u to list those of each kind
      under a heading, for the grammars that have a query for symbols)
- [x] A major mode for every grammar built in, Dart's among them (asked for by the
      owner on 2026-11-29) (done 2026-11-29: [the list](docs/site/syntax.md#grammars-there-are);
      the grammars only used within others have none)
- [x] TOML's grammar built in, with its highlights and its tables as symbols, for
      `toml-mode`, whose server (taplo) was there already (asked for by the owner on
      2026-12-03) (done 2026-12-03: tree-sitter-toml-ng 0.7.0; JavaScript and TypeScript
      already had their grammars and servers)
- [x] Text in other languages coloured as those languages, by each grammar's
      `injections.scm` (Markdown's code blocks, JSDoc, regular expressions, CSS in
      JavaScript), and Vue's grammar built in, so a `.vue` file's template, script,
      styles and expressions each have their faces (asked for by the owner on 2026-12-04)
      (done 2026-12-04: one level deep, each language's parts read as one text; Vue's C
      sources are kept in `vendor/tree-sitter-vue`, see
      [text in other languages](docs/site/syntax.md#text-in-other-languages))
- [x] Parsers of one's own: a language Vyne has no parser for can be given one, as a
      compiled library with its queries (asked for by the owner on 2026-11-29) (done
      2026-11-29: `load-grammar!`, see
      [the decision](docs/decisions/0019-loading-grammars.md))
- [x] Parsers fetched and compiled from a directory or a version control address
      (asked for by the owner on 2026-11-29) (done 2026-11-29: `grammar-source!` and
      `install-grammar`, with Git; tried from a directory and a local repository, not
      over a network)
- [x] Moving by captures and selecting around and inside parts (asked for by the owner
      on 2026-11-29) (done 2026-11-29: see
      [moving over and selecting parts](docs/site/syntax.md#moving-over-and-selecting-parts))
- [x] Faces for the parts a grammar captures, to be styled as one likes (asked for by
      the owner on 2026-11-29) (done 2026-11-29: [`syntax.` faces](docs/site/syntax.md#colours))
- [x] Tags such as TODO within comments, with tree-sitter-comment (asked for by the
      owner on 2026-11-29) (done 2026-11-29: see
      [tags in comments](docs/site/syntax.md#tags-in-comments))
- [x] Commenting lines and uncommenting them, as `gcc` does in Neovim (asked for by
      the owner on 2026-11-29) (done 2026-11-29: [`M-;`](docs/site/syntax.md#comments);
      the form follows the buffer, not the language at the cursor)

- [x] Brackets and quotes typed in pairs: the closing one is added and typed over, both
      are deleted together and a selection is wrapped, as a setting per mode says (asked
      for by the owner on 2026-11-30) (done 2026-11-30: brackets in strings and comments
      count as others do)
- [x] Smart indentation: new lines are indented where a grammar has no rules or there is
      no grammar, a line is indented again as a closing bracket is typed on it, and a
      line broken between a pair of brackets leaves the closing one on its own line
      (asked for by the owner on 2026-11-30) (done 2026-11-30: where a grammar has no
      rules, brackets decide)

**Done when:** typing in a large file never waits for a parse, and highlights from
old versions are discarded or adjusted.

### M5 — LSP

**Goal:** language intelligence that works with little setup.

**Risk:** servers differ in behaviour, and keeping document versions and position
encodings in step with concurrent edits is error-prone.

The owner asked on 2026-11-29 for this work to be brought forward: it is what is built
next, ahead of what is still open in the milestones above.

- [x] Client with process supervision and restart (done 2026-11-29: one process for each
      declaration and project root, started again after 1, 4 and 16 seconds; tested with
      a server written in the tests)
- [x] Documents kept in step by sending only what changed as it is typed, and the whole
      text only to a server that asks for that (asked for by the owner on 2026-11-29) (done 2026-11-29: positions in
      UTF-8 or UTF-16 as agreed, tested with random changes, and a server that takes
      only whole documents gets one when typing pauses)
- [x] Default configs for common languages, overridable and extendable in Scheme (started 2026-11-29:
      Rust, TypeScript and JavaScript, Python, Go, C and C++, Dart and shell; only
      rust-analyzer, gopls and clangd have been run; Vue, web and data formats are not
      there) (started 2026-11-30: Vue's is there, and was run with TypeScript's; web and
      data formats are not) (started 2026-11-30: HTML, CSS, JSON, YAML and TOML are
      declared, none of those five run yet) (started 2026-11-30: Dart's, TypeScript's
      and those of JSON, YAML and TOML each found a mistake in a small project, as
      rust-analyzer, gopls and clangd do; those of Python, shell, HTML and CSS are not
      installed here and have not been run)
      (started 2026-11-30: running those of Python, shell, HTML and CSS waits on the owner
      agreeing to install them)
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): the rest is installing Python's, shell's, HTML's and CSS's servers to run them)
- [x] Diagnostics, completion, hover, go to definition, references, rename,
      formatting, code actions (started 2026-11-29: diagnostics a server
      sends, marked, shown at the cursor and gone through with M-g n and M-g p) (started
      2026-11-30: going to definitions with M-., references with M-?, back with M-, and
      what a server says of a name with C-h .) (done 2026-11-30: rename with C-c r,
      formatting with C-c f and code actions with C-c a, all three seen working with
      clangd; changes to several files are made all together or not at all)
- [x] Completion in Vyne's own Scheme without a language server: where a symbol names a
      setting, face, command, mode or hook, offer those there are (proposed) (done
      2026-11-30: offered in scheme-mode for the calls that take such a name, tested in
      a whole server; names within a theme's faces are not)
- [x] Several servers per buffer (done 2026-11-30: each declared server that serves a
      file is given it, their diagnostics are shown together and a question goes to one
      that answers it; tried with two servers written in a test)
- [x] Servers connected to major modes, with the optional link by a file name regular
      expression that grammars have (M4) (asked for by the owner on 2026-11-29) (done 2026-11-29:
      define-language-server! takes the modes and, if wanted, the expression)
- [x] Servers that work together on one buffer, as Vue's language server does with a
      TypeScript server (asked for by the owner on 2026-11-29): options for one server
      that load another's plugin, messages of a server's own passed to its partner and
      the answers passed back, each request sent to the servers able to answer it, and
      their completions and diagnostics combined. What Vue needs is to be confirmed
      against the versions there are when this is built (done 2026-11-30: seen in a
      window with vue-language-server 3.3.6, typescript-language-server 5.3.0 and
      TypeScript 6.0.3; template types and renaming between script and template need
      the project to have the vue package, and were seen with 3.3.4)
- [x] A symbol beside each line a diagnostic is on, one for each severity, in theme
      faces and changeable in Scheme (asked for by the owner on 2026-11-30) (done
      2026-11-30: four settings, drawn in the window's margin and seen there with
      clangd; the command-line client draws no margin)
- [x] Code lenses: what a server offers above or beside a line is shown, run from the
      keyboard and the mouse, and shown or hidden by a setting and a command (asked for
      by the owner on 2026-11-30) (started 2026-11-30: shown at the end of the line,
      run with C-c l or a click where the server runs them, checked with a stand-in
      server; lenses the editor is to carry out are not, so rust-analyzer shows none,
      nor are the edits a command may ask for made) (started 2026-11-30: the edits a
      command asks for are now made) (started 2026-11-30: lenses that list places are
      carried out, seen in the window going from a trait to its implementation with
      rust-analyzer; run and debug lenses wait for the processes of M7)
      (started 2026-12-01: rust-analyzer's run lenses run as compilations, with no
      shell between, checked with a stand-in server and not with rust-analyzer itself;
      debug lenses wait for a debugger (M16))
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): debug lenses wait for a debugger (M16))
- [x] Completion as you type, shown at the cursor, from language servers and from
      other sources such as words in open buffers, file names and what Scheme adds,
      with a setting to turn it off (asked for by the owner on 2026-11-30) (done
      2026-11-30: C-M-i asks for it, and the setting completion turns off offering as
      you type; seen in a window with clangd, the other sources checked by tests)
- [x] Diagnostics written in the text at the line they are about, on several lines where
      they need them, shown or hidden by a setting and a command (asked for by the
      owner on 2026-11-30) (done 2026-11-30: briefly at the end of each line, in full
      under the cursor's line, seen in a window with clangd; a setting, asked for the
      same day, keeps it to the cursor's line)
- [x] The signature of the function being called, in eldoc as you type its arguments,
      also asked for by a command, and in a popup at the cursor (asked for by the
      owner on 2026-11-30) (done 2026-11-30: seen in a window with clangd; C-c s asks
      for it, and the setting signature-help turns off asking as you type)
- [x] Imenu uses the language server's symbols when available and falls back to
      tree-sitter; the same menu searches symbols across the project (started
      2026-11-30: M-g i lists the buffer's symbols as the server gives them, or else
      the grammar's) (done 2026-11-30: what is typed in that list is also searched for
      in the project, seen in a window with clangd)
- [x] Eldoc source from hover and signature help: one line in the message area and
      full text in the documentation buffer, updated after a short idle delay,
      discarding replies for an old cursor position (done 2026-11-30: hover at a pause
      seen in a window with clangd, and the documentation buffer following it; the
      whole of a signature there checked by a test. The buffer is written once C-h .
      has opened it)

The owner asked on 2026-11-29 for the whole Language Server Protocol, including what is
new in it. These items cover version 3.18, the current one, beside what is listed above.
A server is told only of what works.

- [x] Protocol basics: cancelled requests, progress and partial results, capabilities
      registered and dropped while running, settings and their changes, workspace
      folders, watched files and traces (started 2026-11-29: workspace folders
      are given, and requests for settings answered with none set) (started 2026-11-30:
      settings given in Scheme are told to a server and answered when asked, changing
      them starts it again, seen with the JSON server; cancelled requests are sent;
      progress is not shown, and watched files are not followed) (started 2026-11-30:
      the work a server reports is shown on the status line) (started 2026-11-30: watched
      files, and with them registering capabilities while running, wait on a way to watch
      a project's files, which needs a dependency to be agreed; traces are not asked
      for)
      (started 2026-11-30: a server asked for a trace with set-language-server-trace! has it
      put in the log of server messages, checked with a stand-in server; partial results can
      be done now and are not begun)
      (started 2026-11-30: partial results touch every question put to a server and are
      still not begun)
      (2026-12-01: partial results are not built, as every question would need them
      and no installed server is known to send them)
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): everything built that needs no new crate. Following
      a project's files, and with it registering and dropping capabilities while running, needs a
      file-watching crate; partial results are left until an installed server sends them)
- [x] The rest of keeping documents in step: before saving, with edits a server makes
      then, and notebook documents (which wait for Vyne to edit notebooks) (started
      2026-11-30: servers are told before a save and may change the file first, waited for a second
      at most; notebook documents are not begun)
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): what remains is notebook documents, which wait for Vyne to
      edit notebooks)
- [x] Going about code: declaration, type definition, implementation, highlights of a
      symbol, links in a document, call and type hierarchies, symbols across the
      workspace with their details, and monikers (started
      2026-11-30: declaration, type definition and implementation) (started
      2026-11-30: symbols across the workspace are searched, without later details)
      (started 2026-11-30: the other uses of a name are marked at a pause) (started
      2026-11-30: links to files are followed, calls and types are listed one step up
      or down, and monikers are shown, checked with a stand-in server; the later
      details of workspace symbols are not asked for) (done 2026-11-30: searches note what a symbol is
      within and whether it is deprecated; resolving a symbol later is left to servers
      to do for themselves, as Vyne does not say it can ask, so each place comes with
      the list)
- [x] Reading aids: semantic tokens (whole, changes only and a range), inlay hints,
      inline values, code lenses, folding and selection ranges, editing linked names
      together and colours in a document (started 2026-11-30: whole documents are
      coloured by their semantic tokens, seen in a window with rust-analyzer; changes
      only, ranges, token modifiers and the other aids are not begun) (started
      2026-11-30: in a buffer without a grammar the server says what folds and what a
      selection grows to, tried with a server written for the test) (started
      2026-11-30: a command selects the names edited together, so that typing changes
      them all, checked with a stand-in server) (started 2026-11-30: inlay hints are
      written at the ends of their lines rather than within them, where a setting
      turns them on, seen in a window with rust-analyzer) (started 2026-11-30: inlay
      hints are drawn within lines where they belong, in windows that do not wrap)
      (started 2026-11-30: tokens as changes only, which clangd offers, tokens of a range
      and token modifiers can be done now and are not begun; inline values wait for a
      debugger (M7), and colours in a document, which Vue's server offers, for the view to
      carry a colour of its own)
      (started 2026-11-30: the token modifiers readonly, defaultLibrary and
      documentation change how a name is drawn, and a server's colouring now shows with
      the built-in themes, which it did not, checked in tests and not in a window; tokens
      as changes only and of a range are not begun)
      (started 2026-12-01: semantic tokens are asked for as changes only where a
      server offers that, and what is tagged deprecated is struck through, checked
      with a stand-in server; tokens of a range are not built, as a server that offers
      them is known to offer whole documents too)
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): what remains cannot be built now: tokens of a range have no
      installed server that offers them without whole documents too, inline values wait for a
      debugger (M16), and colours in a document wait for the view to carry a colour of its own)
- [x] Writing aids: completion with later details and snippets, inline completion,
      signature help, formatting a selection or several and as you type, and checking
      that a rename can be done before asking for the name (started 2026-11-30:
      signature help, one signature at a time, and completion without later details,
      snippets or inline completion) (started 2026-11-30: formatting a selection, and
      checking that a rename can be done) (started 2026-11-30: the further edits a server
      gives only on resolving a completion, such as an import, are made, checked with a
      stand-in server) (started 2026-11-30: snippets are taken as completions, with the
      first of their places selected, checked with a stand-in server; moving between
      places, inline completion, several signatures, formatting as you type and of
      several ranges are not begun) (started 2026-11-30: formatting as you type is
      done where a setting turns it on, checked with a stand-in server) (started
      2026-11-30: asking again steps through the signatures of a name)
      (started 2026-11-30: a completion with a snippet was seen in a window with
      rust-analyzer; moving between the places of a snippet and laying out several ranges at
      once, which clangd offers, can be done now and are not begun; inline completion waits
      for text to be drawn within a line) (started 2026-11-30: TAB and M-TAB move between
      the places of a snippet, checked with a stand-in server; places that repeat a name
      are not edited together) (started 2026-11-30: snippets of your own, from a source
      that needs no server, are offered as completions) (started 2026-11-30: stepping
      through the places of a snippet of three arguments was seen in a window with
      rust-analyzer; text can be drawn within a line now, so inline completion no longer
      waits for that and is not begun)
      (started 2026-11-30: formatting several ranges waits for a way to select several,
      which Vyne does not have yet, and is not built)
      (started 2026-12-01: the places of a snippet that repeat a name are edited
      together, checked with a stand-in server; inline completion is not built until a
      server that offers it is installed, which a search of the installed ones did not
      find; formatting several ranges has no command that makes them)
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): what remains is inline completion, until a server that
      offers it is installed, and formatting several ranges, until Vyne can select several)
- [x] Diagnostics a server is asked for, for a document or the whole workspace, beside
      those it sends, with related places, tags and formatted messages (started
      2026-11-30: open documents are asked about, checked with a stand-in server; the
      whole workspace, related places, tags and formatted messages are not; of the
      servers installed here only rust-analyzer says it is to be asked, and its
      answers were seen in a window beside what it sends) (started 2026-11-30: related
      places are written under a diagnostic, unused code is faded and messages in
      Markdown are read; deprecated code is not marked, and the whole workspace is not
      asked about)
      (started 2026-11-30: asking about the whole workspace waits for a list to show it in,
      the result lists of M28, and marking deprecated code for a face that can strike text
      through, which faces cannot yet)
      (started 2026-12-01: deprecated code is struck through, in the face deprecated,
      checked with a stand-in server and not in a window; asking about the whole
      workspace still waits for result lists)
      (done 2026-12-01, what is left moved to [M31](#m31--lsp-touch-ups): asking about the whole workspace waits for the result lists of M28)
- [x] Changes a server asks for: edits across files with files made, renamed and
      deleted, snippets and notes on edits, commands run on the server, telling servers
      of file operations and showing text a server provides (started
      2026-11-30: edits to files that are there, across files, and commands run on the
      server) (started 2026-11-30: files are created, renamed and deleted within the
      project, never losing unsaved changes, checked with a stand-in server; snippets,
      notes on edits, telling servers of file operations and showing text a server
      provides are not begun) (started 2026-11-30: changes noted as ones to agree to
      are shown before they are made, all of them taken or none, checked in the core's
      tests)
      (started 2026-11-30: a snippet in a change goes in as its text, with no place
      selected, checked with a stand-in server; telling servers of files Vyne renames or
      deletes, which gopls and TypeScript's offer to hear, can be done now and is not begun;
      showing text a server provides is not begun, no installed server having been seen to
      offer it)
      (started 2026-11-30: servers that ask to hear of files made, renamed or deleted in a
      directory listing or the explorer are told afterwards, checked with a stand-in
      server; they are not asked beforehand, so a renamed file's imports are not
      rewritten)
      (started 2026-12-01: servers that ask are asked before files are renamed or
      deleted in a listing or the explorer, and their changes made first, waiting two
      seconds at most, checked with a stand-in server; buffers now follow files
      renamed there; only one server is asked, none before files are made, and showing
      text a server provides is not begun)
      (started 2026-12-01: servers that ask are also asked before files are made, with `willCreateFiles`,
      checked with a stand-in server; one kind of change is asked at a time) (waiting on the owner,
      2026-12-01: showing text a server provides, no installed server having been seen to offer it)
- [x] What a server shows: messages, questions, documents to open, progress and its log;
      what it sends as telemetry goes nowhere (started 2026-11-29: errors, warnings and
      questions are read out) (started 2026-11-30: progress is shown on the status
      line) (started 2026-11-30: what servers log is kept in a buffer of its own)
      (started 2026-11-30: a file asked for while a user's command runs is opened;
      nothing outside Vyne is) (started 2026-11-30: what a question asked then offers
      is chosen from a list; one asked at another time is only read out) (done
      2026-11-30: a question asked at any time can be answered with
      answer-language-server, checked with a stand-in server) (fixed 2026-12-12: what was
      only read out reached no window's message area; it is shown there now, kept in
      `*messages*`, and the same words again within a minute are only logged)
- [x] Documentation written in Markdown is shown formatted rather than as its marks, in
      the signature popup, the documentation buffer and the line beside them, so that it
      is read at a glance, and one renderer serves them all (asked for by the owner on
      2026-11-30) (done 2026-11-30: tables are shown as written)
- [x] The documentation of a completion shown with it, turned on by a setting (asked for
      by the owner on 2026-11-30) (done 2026-11-30: the setting
      completion-documentation; what a server adds on resolving, such as an import, is
      not applied) (done 2026-11-30: what a server adds on resolving is now applied)
- [x] A diff of what a code action or another edit from a server would change, shown to
      be applied or discarded before anything is changed, turned on by a setting (asked
      for by the owner on 2026-11-30) (done 2026-11-30: the setting
      preview-server-changes; one diff waits at a time)
- [x] Code actions listed under their kinds, each with a symbol and what it puts right
      (asked for by the owner on 2026-11-30) (done 2026-11-30: the preferred ones first;
      quick fixes seen in a window with clangd, refactorings only in a test)
- [x] One writer of diffs that other features can use, with the lines around what
      differs coloured by their syntax (asked for by the owner on 2026-11-30) (done
      2026-11-30: set-diff-text!, and the preview of server changes; seen in a window
      with C)
- [x] Diffs drawn as the design has them: headings for the file and each changed part in
      place of @@ lines, a coloured mark in a gutter in place of + and -, the line's
      number in each text, and rows coloured across the window (asked for by the owner
      on 2026-11-30) (done 2026-11-30: seen in a window; the marks and numbers are text
      of the buffer, and are copied with it)
- [x] Commands that go to the next and the previous changed part of a diff (asked for by
      the owner on 2026-11-30) (done 2026-11-30: next-diff and previous-diff, M-n and
      M-p in .diff files and in the server's changes)
- [x] A symbol for the kind of each completion in its popup, turned off by a setting
      (asked for by the owner on 2026-11-30) (done 2026-11-30: the setting
      completion-icons)
- [x] A server that refuses a feature, by an error or by stopping, is started or asked
      again without it, and says so in its log (asked for by the owner on 2026-11-30)
      (started 2026-11-30: errors, and stopping while starting or over a request;
      stopping over a notification is not told apart) (done 2026-11-30: a server that
      stops twice having said nothing since it was told of its settings or of a saved
      file is no longer told, and what one goes without is logged; checked with a
      stand-in server)
- [x] Settings of one server that override those it was declared with, and features
      turned off for one server (asked for by the owner on 2026-11-30) (done 2026-11-30:
      tried with a server written in the tests; the project settings file's way only as
      it is read)
- [x] Markdown files read formatted, with the same renderer (asked for by the owner on
      2026-11-30) (done 2026-11-30: markdown-preview, C-c C-p; tables are shown as
      written)
- [x] A library's file reached by going to a definition, or to another place a server
      names, opened read-only, with a command that lets it be changed and a setting to
      turn it off (asked for by the owner on 2026-11-30) (done 2026-11-30: the setting
      read-only-libraries and C-x C-q, checked with a stand-in server)
- [x] What is at the cursor shown in a popup beside it rather than in the documentation
      buffer (asked for by the owner on 2026-11-30) (done 2026-11-30:
      describe-at-cursor, C-h p; it cannot be scrolled)

**Done when:** rust-analyzer and at least two other servers work from default
configs; a Vue file gets answers from Vue's server and the TypeScript server together; a
hung server does not affect editing; edits computed from stale versions
are rejected.

### M29 — Evil keybindings

**Goal:** let users choose Evil editing beside Emacs's.

The owner asked on 2026-11-30 for Evil to be built straight after M5. This is an
exception to the decision of 2026-11-29 that features which can be packages are built
last: Evil is Scheme that comes with Vyne and uses only the public API, with Rust
helpers where needed, and it becomes a package once the package manager (M8) exists.
Helix stays a part of M26 ([M6](#m6--evil-and-helix-keybindings)).

**Risk:** Evil has a large behaviour surface. Publish the supported subset.

- [x] Evil: states, operators, motions, text objects, registers, macros (done
      2026-11-30: [the supported subset](docs/site/evil.md), with what is left out:
      marks, H M L, selecting a block, replace state, command-line commands and numbers
      before i, a and o; [Scheme over the public API](docs/features/evil.md), tested by
      a script of keys)
- [x] Evil chosen or left while the editor runs, everywhere, with Emacs's keys as the
      other choice (split from M6's presets on 2026-11-30) (done 2026-11-30: the command
      evil-mode, the setting evil, and C-z for one buffer; tested while a server runs
      and seen in drawn windows, not tried by hand)
- [x] Evil bindings for every mode there is by then (split from M6's mode-specific
      bindings on 2026-11-30) (done 2026-11-30: text modes and editable listings get
      normal state; directory listings, help and a server's changes get motions beside
      their own keys; the explorer keeps its keys, which are Vim's; prompts, searching,
      completion and menus keep theirs)
- [x] Evil's capital marks kept between runs (asked for by the owner on 2026-12-01)
      (done 2026-12-01: [with their files](docs/site/bookmarks.md), updated when the file
      is saved, found again by the text about them, and listed and taken away with
      `:marks` and `:delmarks`; digit marks are not; checked by tests)
- [x] Evil's keys as Neovim's by default (asked for by the owner on 2026-11-30) (done
      2026-11-30: marks, jumps, window, scrolling, comment, replace-state and
      insert-state keys and Neovim's own mappings for the language server and lists,
      with what is left out in the item below and in
      [the user page](docs/site/evil.md); C-x, C-c and C-h keep their meaning outside
      insert state; tested by a script of keys while a server runs)
- [x] A leader key and a local leader key, SPC and M-SPC unless set otherwise (asked
      for by the owner on 2026-11-30) (done 2026-11-30: the settings evil-leader and
      evil-local-leader, with evil-leader-bind and evil-local-leader-bind; as in Neovim
      nothing is mapped by default; tested while a server runs and seen in drawn
      windows)
- [x] Default leader keys (asked for by the owner on 2026-12-01, in place of mapping
      nothing) (done 2026-12-01: [files, buffers, windows, projects, code, changes and
      help](docs/site/evil.md#the-leader-keys) under SPC, moved to another leader by
      the first mapping made after it is set; SPC no longer moves the cursor except
      after an operator; tested while a server runs, not tried by hand)
- [x] / and ? say which match they would go to and how many there are as the pattern
      is typed (reported by the owner on 2026-12-01) (done 2026-12-01: tested while a
      server runs, not tried by hand)
- [x] No flicker on a click or on typing a : command such as :g/ (reported by the
      owner on 2026-12-01) (done 2026-12-01: a command is said to be waited for only
      after a quarter of a second, and a prompt says it is reading only while it has
      nothing to offer; tested in the client, not tried in a window; a list of
      suggestions still shrinks as what is typed leaves fewer)
- [x] A command line on : as Neovim's, with suggestions as you type, Vim's short names
      such as :w and :e, and every command of Vyne's (asked for by the owner on
      2026-11-30) (done 2026-11-30: ranges, Vim's common commands and Vyne's by any
      part of their name; :w with a file makes the buffer visit it, and :wqa does not
      wait for its writes; tested while a server runs and seen in drawn windows, not
      tried by hand)
- [x] The rest of Neovim's default keys and commands (found missing on 2026-11-30)
      (done 2026-12-01: [selecting a block, the new operators and
      motions](docs/site/evil.md), filtering through `!`, `:read`, `:global`,
      `:normal`, the argument list and the command-line window; filtering and `:read` run
      programs [given input](docs/site/reference/processes.md); what differs from Neovim
      is in [the user page](docs/site/evil.md#what-is-not-there-or-differs); tested by a
      script of keys while a server runs and by the commands' examples, not tried by
      hand)
- [x] Location lists and the tag list (done 2026-12-05: [a list a
      window](docs/site/evil.md#location-lists) filled by :lgrep, :lbuffer and
      :ldiagnostics with ]l and [l, and [a tag stack](docs/site/evil.md#tags) on C-] and
      C-t over the language server or a ctags file; there is no :lmake; tested by a
      script of keys while a server runs, not tried by hand or seen in a window)
- [x] Spelling, ]s, z= and the rest (done 2026-12-06 with the two additions the owner
      approved the same day, the `spellbook` crate and the SCOWL `en_US` Hunspell
      dictionary, [with their notices](docs/spelling-notices.md) and
      [decision 0031](docs/decisions/0031-spelling.md); [the user page](docs/site/spelling.md)
      and [the feature page](docs/features/spelling.md) say it: words in sight are
      checked as you pause (at most 3,000, beside typing, which showed no delay in a
      debug build), underlined in the new face `misspelling`; `M-g w`/`M-g W` (`]s`,
      `[s`), `M-$` (`z=`) with a menu of corrections, adding the word to a dictionary
      in the state directory (`zg`) and ignoring it (`zG`); in text, Markdown and Git
      commit buffers the whole text, and in code, once `spell-check` is on, only
      comments and strings, by `spell-scopes`; `spell-language` takes the path of any
      Hunspell `.aff` or `.dic`. The decision is that no dictionary but `en_US` is
      downloaded. Not built: grammar checking (it needs a language server for it),
      phonetic suggestions, `zw`, `zug`, `:spellgood` and spell files, and Markdown's
      code blocks are not told from prose. Tested by a script of keys while a server
      runs, the checker's own tests, drawn windows and a terminal; not tried by hand) (the rest of
      the old item, done 2026-12-03: [n and ]n in every state, and CTRL-W H, J, K and L
      move the window you are in to that edge where no popup is up, and the popup where
      one is)

**Done when:** Evil switches on and off at runtime and passes a scripted editing
suite. Milestones after this one ship Evil bindings along with Emacs ones, including
where their items, written before, say that Evil and Helix come with M6.

### M7 — Processes and compilation mode

**Goal:** run external programs and navigate their errors.

**Risk:** fast output can flood the core thread, so it needs batching and
backpressure.

- [x] Process API in Scheme: spawn, stream, signal, kill (done 2026-11-30:
      [`start-process!`, `signal-process!` and
      `kill-process!`](docs/site/reference/processes.md); output goes into a buffer
      and a script is told as it comes, if it asks, and when it ends; nothing can
      be typed to a program; [decision 0026](docs/decisions/0026-processes.md);
      tested with a flood of output, a signal, and the end of a program with its
      child)
- [x] Compilation mode: streamed output, ANSI colors, error parsing, jump to source,
      recompile (done 2026-11-30: [compiling](docs/site/processes.md) with C-x p c,
      M-g e and M-g E to go through errors; the output comes up in a popup at the
      bottom; places are underlined and a click or RET
      goes to them, and the shell is the compile-shell setting (both asked for by the
      owner on 2026-11-30); asked for in the output, it runs where the last one ran;
      checked by tests and in a window; not built: more than one compilation at a
      time, background colours and those beyond sixteen, directories a tool such as
      make moves to, and clicking in a terminal client)
- [x] What was left of compiling (found missing on 2026-11-30, built 2026-12-01):
      [several compilations at once](docs/site/processes.md), in *compilation*, then
      *2 compilation* and so on while one runs; typing to one started with C-u C-x p c
      (i, and C-c C-d to end its input), through a pipe, not a terminal; bright
      colours, colours behind text, and colours by number or by their parts as the
      nearest of sixteen; places found in the directories make says it entered
      (done: checked by tests while a server runs; clicking a place in the terminal client
      done 2026-12-01 with M13)

**Done when:** a command producing heavy output stays responsive and can be killed
along with its child processes.

### M27 — Basic Git

**Goal:** see at a glance what has changed in the files being edited. The owner decided on
2026-11-29 that basic Git features such as change indicators are built early, and only the
Magit-like interface ([M9](#m9--git-and-jj)) waits for the packages.

**Risk:** comparing a large file on every change can delay typing, and running Git in a
repository nobody trusts can run what its configuration names.

- [x] Change indicators beside the line numbers for lines added, changed and removed since
      the last commit, kept up to date as the buffer is edited, in the GUI and (from M13)
      the terminal, in theme faces (started 2026-11-30: [the marks](docs/site/git.md) in
      the GUI, also seen after a commit made outside the editor; the terminal draws
      them beside the numbers since 2026-12-01, checked since 2026-12-01 by a terminal test against a server and a real repository; not seen in a real terminal)
- [x] The branch, and whether the file has changes, in the status line (a segment of M18's
      once that exists) (done 2026-11-30: [the `git` segment](docs/site/git.md), with
      counts of lines added, changed and removed)
- [x] Move between changes, show what a change replaced, and put it back as one step that
      can be undone (proposed) (done 2026-11-30: `C-x v ]`, `C-x v [`, `C-x v =` and
      `C-x v u`, and `] c` and `[ c` with Evil)
- [x] Which files are changed or untracked, shown in file lists and the directory editor
      (M3) (proposed) (done 2026-12-01: file prompts, a project's files, directory
      listings and the explorer, with listings made again after a commit; not the
      prompt for a project's directories; checked by tests, not yet seen in a window)
- [x] Git is run and files compared off the interactive path, and cancelled when out of
      date (done 2026-12-01: file prompts, a project's files, directory listings and the
      explorer are shown at once with Git's marks added after; Git is killed when a
      prompt, a listing or a buffer's file that it was asked about is no longer the one
      wanted; the status line is handed the comparison already made, and a change
      command compares for itself only when that one is behind its text; a comparison
      is stopped when its buffer or the committed text goes, but by design one overtaken
      by typing is let finish, so that a large file still gets marks;
      [typing in a 4,452-line file](docs/features/git.md#delay-while-typing) reached the
      server's view in under 1 ms at the 99th percentile, painting not timed; see
      [decision 0028](docs/decisions/0028-git-changes.md))

Whether Jujutsu repositories get the same indicators here or with M9 is not decided.

**Done when:** editing a file in a repository shows its changes without delay while
typing; they agree with Git after saving and after a commit made outside the editor; a
file outside any repository shows none.

### M8 — Package manager

**Goal:** share and reproducibly install extensions from source control.

**Risk:** packages run arbitrary code, and publishing them freezes the Scheme API
earlier than is comfortable.

- [x] Fetch packages from source control; manifest and lockfile pinned to commits
      (done 2026-12-01: [packages](docs/site/packages.md) from Git, named in
      `packages.lock` beside the init file, their files in the shared data directory
      (`~/.local/share/vyne`); [decision 0029](docs/decisions/0029-packages.md);
      tested with local repositories, not over a network)
- [x] Install, update, remove, rollback (done 2026-12-01: `M-x package-install` and
      the others, with sync, disable, enable and list; each takes effect at once,
      though a package's functions, settings, modes and faces stay until a restart)
- [x] Dependency resolution, load order, API version compatibility check (done
      2026-12-01: requirements by name, one commit of each and no version ranges; each
      new one is named and agreed to before it is fetched)
- [x] Clear warning that packages run arbitrary code (done 2026-12-01: asked before
      anything is fetched, with "no" first; not yet seen in a window)
- [x] Evil, which comes with Vyne until then (M29), turned into a package (asked for by
      the owner on 2026-11-30) (done 2026-12-01: still compiled into Vyne and on unless
      `packages.lock` turns it off, as it has no repository of its own)

**Done when:** a lockfile reproduces the same setup on a clean machine, and a broken
package can be disabled from a safe start mode.

### M12 — Images and embedded browser

**Goal:** view images and web pages inside editor windows.

**Risk:** official GPUI embeds native views on macOS only, so Linux and Windows need
another approach ([decision 0005](docs/decisions/0005-embedded-browser.md)). The editor
must also keep the keys it needs while the web view has focus.

- [x] Image viewing (lower risk, ship first; can be pulled forward). Done 2026-12-01:
      [pictures](docs/site/images.md). Files with a picture extension open as a read-only
      surface of one `image` element; the window draws it with GPUI, a terminal with the
      Kitty protocol (PNG), else lines naming it. Limits 32 MiB, 64 megapixels. Seen
      2026-12-02 in a live macOS window and in Kitty (the screenshot build's blank picture was
      that build, not the window); in Kitty it is drawn at its own pixel size, not scaled up
- [ ] Embedded browser (built 2026-12-02; seen 2026-12-02 in a live macOS window: it draws,
      the command menu and prompts draw over it, editor keys still work after a click in the
      page, and a click on a page link navigates; 2026-12-03: a page's events reach Scheme
      handlers, which they did not before (the core dropped every event of a `browser`
      element), and a link is stopped for the question only where the element names
      `on-link`, so a page without it follows its links: the `browser` element,
      `(browser options)`, the fallback line, and in the window on macOS a `wry` web view
      handed to GPUI's `NativeView` (one allowed `unsafe` call, owner's decision); reserving editor keys while a page has the keyboard done 2026-12-04, see
      [web pages](docs/site/images.md#web-pages), unseen in a window. Open: Linux, where a page
      is shown as its address, needs another web view (a new dependency, and GPUI's
      `NativeView` is macOS only: the owner's decision); Windows waits for M49)
- [x] Two-way communication between the browser and Scheme (built 2026-12-02; seen
      2026-12-03 in a live macOS window: `'url`, `'script` run once for each `'serial`, and
      the `on-message`, `on-navigated`, `on-title` and `on-link` handlers, a message sent at
      load and on a click; `window.vyne.postMessage(text)` in the page): Scheme controls the browser
      and receives actions from it (asked for by the owner on 2026-12-01). Proposed: for
      browsing only, as pages are not a way to build plugin interface (section 1.8), and
      what a page sends is untrusted, reaching only the handlers Scheme declares
- [x] Opening links (done 2026-12-06; asked for by the owner on 2026-12-01, who first said
      Ctrl-click, which a Mac hands to the window as a right click). `C-c RET` and the
      context menu's Open link ask whether to open the address under the cursor, else the
      line's first, in the embedded or the external browser; Enter or a left click on a link
      in a read-only buffer, and Evil's `gx`, ask too. Where text is typed, a left click
      only places the cursor. A right click puts the cursor where it lands, in the window as
      in a terminal, then opens the menu; in a read-only buffer it asks at once. Choosing
      from the menu had done nothing until 2026-12-06. A click, right click or Enter on a
      web link inside a page is stopped by the page's script and asks through `on-link`
      (`browser-link`). Links to places in files, such as compiler messages, keep going to
      them. Checked: the window offscreen (gui-check `link-right-click`), a server test,
      and the page's script in a bare `WKWebView`; a right click on a link inside a page is
      not yet seen in a live window. `browse!` and `open-external!` open one without asking
- [x] Opening any address (done 2026-12-02, asked for by the owner): the bundled package
      `browse-url`, `C-c B`, asks for an address with what was typed first, then those
      visited, latest first (kept between runs with `save-history`), and asks which browser.
      Core gained only primitives: `browser-visited-hook`, `open-link!`, `prompt-history`
      and `prompt-history-add!`

The webview lives in the GUI client; the server only tracks its logical state.

**Done when:** images display in a window; the browser works on macOS inside a
window split with its platform limits documented; Scheme can drive a page and is told what
happens in it; choosing a link opens it in the browser chosen.

### M13 — Terminal UI

**Goal:** use Vyne from a terminal, attached to the same server as the GUI.

**Risk:** terminals differ in key reporting, colors and graphics support, so some
bindings and rich views will not work everywhere.

- [x] `vyne-tui` client: text view, cursor, window splits, mode line, minibuffer, as a
      [renderer](docs/features/client.md) on `vyne-client` (done 2026-12-01: [the
      terminal](docs/site/terminal.md); its own diffed cell grid; panes, splits, floats,
      popups, tab and status lines, workspace bar, prompt, menus, which-key)
- [x] Keyboard, mouse, paste and resize handling (done 2026-12-01: crossterm in
      `terminal.rs` and `input.rs` only; kitty keyboard protocol where spoken; OSC 52
      clipboard writes; the terminal is restored on exit, panic, SIGTERM and SIGHUP)
- [x] Color depth detection and theme fallbacks (done 2026-12-01: 24-bit, nearest of 256,
      nearest of xterm's 16, `NO_COLOR`; `--colours` and `--appearance` override. Themes'
      own ANSI-16 palettes are not used yet: the nearest of xterm's defaults is)
- [x] Text rendering or clear fallbacks for diffs, images and the browser (diffs done
      2026-12-01: they are text with faces; images done 2026-12-01: Kitty where spoken,
      else lines with the name, format and size; the browser done 2026-12-02: a client
      that does not declare `browser` is sent `[web page: label] address` as text)
- [x] Documented key alternatives where a terminal cannot report a binding (done
      2026-12-01: [the table](docs/site/terminal.md#keys))
- [x] Emacs and Evil keybindings both work in the terminal UI (asked for by the owner on
      2026-12-01). Done: with the kitty protocol Escape arrives alone; otherwise crossterm's
      reading stands, and `Esc` followed at once by a key is read as that key with Meta
      (`Esc x` is `M-x`), in the terminal client, not in the keymap

**Decisions made while building M13 (2026-12-01, by the building agent; the owner can
reverse any of them):**

- `crossterm` 0.29 and `unicode-width` 0.2 as direct dependencies, as approved. Also
  `signal-hook` 0.3, which crossterm already depends on, as the only way to catch SIGTERM
  and SIGHUP under `unsafe_code = "forbid"`; it adds no crate beyond crossterm's own tree.
  No ratatui.
- Our own diffed cell grid, with synchronized output (mode 2026) on every frame.
- Its own crate and binary, `vyne-tui`, which also answers `server --socket PATH` so that
  `connect_or_start` can re-run it; not `vyne tui` in `vyne-cli`.
- Escape: crossterm's behaviour, no timer of our own. `Esc` then a key read together is
  Meta. Focus events are not used.
- Clipboard: OSC 52 writes only; reads are answered at once as unavailable.
- Click-to-place-cursor was first left out, then added at the owner's request on
  2026-12-01 as a new optional `Click { window, line, column }` request (the window does
  not send it yet). No other new requests; the tab line stays two rows.
- Colours: `COLORFGBG` for light or dark (no OSC 11 query); the terminal's own background
  unless `--theme-background`; text in the theme's plain colour is left to the terminal's.
- No indent guides in the terminal. The prompt is always drawn on the bottom row,
  whatever `prompt_on_top` says. Fonts, sizes, opacity, blur and title bar are ignored
  (said in the documentation, not through `notices`).
- Settings for colour depth and appearance are command-line options, not Vyne settings.

**Later work noted for M13:** the window sending `Click` too; a one-row tab line a client can ask for; a guard for a paste whose closing mark never comes
(crossterm's parser holds it; needs our own); an OSC 11 query for the background; a
setting for the escape delay if a timer is wanted; images by kitty graphics or sixel;
placeholders for the kinds M12 and M22 add; the theme's own 16 colours; core wrapping that
uses the terminal's width table.

**Done when:** Vyne can edit its own source from a terminal; a GUI and a terminal
client attached to one server stay consistent; unsupported views say so instead of
failing. Running it over SSH on the server's machine uses the same local socket.

### M17 — Project search and replace

**Goal:** search a whole project with live results, and edit the matches in one buffer
to change the files, as with `consult-grep`, export and grep edit mode in Emacs.

Vyne itself gets only the primitives this needs, in Rust behind Scheme functions. Every
feature is in a package written in Scheme that comes with Vyne and is loaded unless
`packages.lock` turns it off, as Evil is (asked for by the owner on 2026-12-01).

**Risk:** writing edited results back can corrupt files, especially if they changed
after the search, are open with unsaved edits, or a replacement touches many of them.

#### Built into Vyne: primitives any package can use

- [x] Project search on workers, started and cancelled from Scheme, with matches handed
      over as they are found (`project-search!` and `project-search-end!`; matches
      come in batches to a command of the script's own)
- [x] Regular expressions and literal text, case options, file filters; ignore files
      are respected; unsaved buffer contents are searched (include and exclude patterns
      are written as in a `.gitignore`; lines are matched one at a time, so a pattern
      cannot span lines)
- [x] Multibuffer drawing: stretches of several files' text in one buffer, under headers
      that cannot be edited, highlighted, with each line's file and place known (buffer
      text with font-lock and decorations, so both clients draw it unchanged; the package
      knows each line's file and place, and edit mode refuses changes to headers and
      numbers when applied, rather than blocking typing on them)
- [x] The lines that open the functions, types and blocks around a line, from its
      tree-sitter tree (M4) (given to each match by the `context` option)
- [x] Changing lines in many files as versioned transactions with one undo, which skips
      and reports lines that changed since they were read (`project-replace-plan!`,
      `-apply!`, `-discard!` and `-undo!`; the files are left unsaved)

#### The package, loaded by default

- [x] Live search in the command menu (M2): results update as you type, run on
      workers and are cancelled when the input changes (`C-x p g`: a prompt source on a
      task thread over `%project-grep`, at most 200 matches or 0.4 s; a search in flight
      is not interrupted, its answer is replaced when the input changes; the prompt
      does not search unsaved buffers, the results buffer does)
- [x] Preview of the selected match, jump to it, next and previous match (`C-o` shows it
      in another window with the prompt open, `RET` jumps, `C-n`/`C-p` choose; the
      preview does not follow the selection by itself)
- [x] Export the results to a persistent results buffer that can be refreshed (`C-c e` in
      the prompt; `g` refreshes)
- [x] The results buffer is drawn as a multibuffer, as in Zed: each file's matches are
      stretches of its text under a header with the file's name, shown with their
      tree-sitter context (M4) and edited right there (asked for by the owner on
      2026-11-29, for the `consult-grep` results and their edit mode). Proposed: the
      context is the lines that open the functions, types and blocks around a match,
      with a few lines either side, and only those few where a file has no grammar;
      stretches are syntax highlighted, can be widened, and are joined when they
      meet; headers cannot be edited and lead to their files; a terminal draws headers
      as lines of text (done except syntax highlighting inside stretches, which needs a
      grammar per stretch; the lines that open blocks are shown and `w` widens)
- [x] Edit mode for that buffer: edit matched lines directly, including with multiple
      selections; show pending changes
- [x] Search and replace across the results, confirming each, by file or all at once
      (`r`: all, this file, this match, or one by one with yes, no, all the rest, stop)
- [x] Preview, then apply or discard; apply as versioned transactions with one undo
      for the whole operation; report and skip lines that changed since the search
      (the preview is `*search changes*` with a yes or no question; `u` undoes)
- [x] Query replace in a buffer: `M-%` and `C-M-%` ask for the text or regular expression
      and its replacement, then step through the matches from the cursor (or in the
      region) with y, n, !, ., q, ^ and u; `\1` and `\&` stand for groups in the regexp
      version, the run is one undo step, and the echo area says how many were replaced
      (done: the matching is Rust, `query-replace-matches`; the answers are noted and the
      buffer changes once at the end, so C-g changes nothing)
- [x] Emacs keybindings (Evil and Helix come with M6), and terminal behaviour (the
      buffer is text, so a terminal draws it as it is; tested against a real server, not
      seen in a real terminal or window)

Whether to call the `rg` program or use its libraries was decided on 2026-12-01:
neither. Searching uses the `regex` crate that searching a buffer already uses, and the
file listing projects use (`vyne_core::walk`, which leaves out what `.gitignore` files
do), so there is no new dependency and unsaved buffers can be searched. Each search
reads one file at a time on one thread; searching files on several is the way to speed
up a very large repository, if one is slow.

**Done when:** a search of a large repository stays responsive while typing; the results
show each file's name over its matches in their context; edits made in the results buffer
reach exactly the intended lines; a file changed after the search is never overwritten;
the whole replacement can be undone; with the package turned off, Vyne starts and Scheme
can still call the primitives.

### M20 — Plugin user interface

**Goal:** plugins add their own panels, views and annotations that look and behave like
the rest of the editor, without a webview.

**Risk:** a UI vocabulary that is too small pushes plugins into workarounds, and one
that is too large is hard to keep stable and to reproduce in a terminal.

- [x] Scheme API to declare elements, update them and handle their events, with a
      versioned schema and a documented compatibility policy
- [x] Places: side and bottom panels, buffers made of elements, status and tab line
      items, popups anchored to text, context menu entries (done: popups that hold
      a surface, 1cce0fc; status, tab line and workspace items take clicks in both clients, and
      since 2026-12-03 a right click opens the context menu, in the window and the terminal
      client; ticked 2026-12-06 after reading the code, not seen anew in a window. Context
      entries are for everywhere, a mode, a buffer or, since 2026-12-06, the kind of a
      surface's element that has the keyboard)
- [x] Elements: text with faces and icons, rows and columns, lists, trees and tables
      (virtualised for large data), buttons, toggles, text fields, selection lists,
      progress indicators
- [x] Text decorations: highlights, gutter marks, inline and end-of-line text, clickable
      lines above code, hover content (done 2026-12-06 with `decorate-hover!`: stored
      Markdown over a range, not a procedure as the plan sketched, so views run no script;
      shown beside the cursor, as Vyne's clients have no mouse hover; with no pause, where the
      plan said after the hover delay; `C-g` does not put it away while the cursor stays in the
      range; off where `documentation-at-cursor` is; seen in the window's drawing, not in the
      terminal client; clicks on rows above
      code with a command and moving with edits done 2026-12-04, see
      [plugin-ui](docs/site/plugin-ui.md#marks-on-text-status-items-and-the-context-menu))
- [x] Images through the support from M12; no free drawing (done 2026-12-01: the `image` element, `(image options)`, drawn by both clients)
- [x] Primitives (text, boxes, spacing, input) and layouts (rows, columns, stacks,
      grids, scrolling and splits) from Scheme, from which components are composed, those
      Vyne comes with among them as examples (asked for by the owner on 2026-11-29)
- [ ] Used for the interface of Vyne's own packages that need layout, and of the feature
      packages (M26), rather than each drawing its own (asked for by the owner on
      2026-11-29). Checked 2026-12-06: the layouts there are (explorer, process monitor, debug,
      agent, package and diagnostics lists, start screen, vc's branches, worktrees and key bar)
      are `define-component`s, and no built-in `.scm` draws boxes by hand. vc's log graph is box characters in its text rows
      (`vclog.rs`, decided with M9's G6: no canvas beside buffer rows). Stays open for the
      parts of M26 not yet written (Helix, M9's rest, M21, M16, Org); Vyne's help, menus and
      popups are M28's
- [x] State: each view keeps its own, a component says how it looks for a state, events
      change the state and what changed is drawn again; it lasts while clients come and
      go, and is dropped with the view (asked for by the owner on 2026-11-29)
- [x] Incremental updates, limits on size and update rate, and cancellation when the
      view closes
- [x] Keyboard navigation and focus, accessible names, theming through named faces
- [x] A plugin that errors or is unloaded leaves no elements behind
- [x] Terminal behaviour for every element
- [x] Examples, user documentation and a function reference
- [x] Graph canvas element (asked for by the owner on 2026-12-01): a canvas in data
      coordinates that a plugin fills with vector primitives (polylines and line series,
      points, rectangles and bars, filled areas, text labels, axes) coloured by faces, for
      M30's usage history, charts and M9's commit graph. Declarative and updated like other
      elements, not a draw callback, within the size and rate limits
  - [x] Canvas model and rasteriser in `vyne-client` (shared logic, tested directly)
  - [x] GUI: painted natively with GPUI paths and quads (`vyne-gui/src/app/surface.rs`:
        strokes, quads and filled paths in the face colours; seen 2026-12-03 in the window's own
        drawing (`vyne --capture`): the process monitor's history as filled areas and lines,
        and the same history in braille cells in the terminal client)
  - [x] Terminal: Kitty graphics where the terminal reports it, else Unicode braille cells
        (2×4 dots) with block characters for bars, one colour per cell, else the text
        placeholder; no sixel (drawn in surfaces by `vyne-tui/src/draw.rs`; `Screen` puts
        pictures after the cell diff and takes them off when they change; checked by tests
        against a real server, not in a real terminal)
  - [x] A Scheme example in the documentation (`docs/site/plugin-ui.md`, run by a test)

Build order (steps of [the plan](docs/m20-plugin-ui-plan.md), section 12.2), one commit each:

- [x] U1 Protocol additions: `Request::Ui`, `Surface` and `Dropped` messages,
      `TextWindow::surface`, `Welcome::accepts` (`Popup::surface`, `Segment::action`,
      `Note::above` and `Click::context` come with U8, which uses them)
- [x] U2 Core: surfaces, state, limits, owners, element buffers (`vyne-core/src/ui.rs`,
      `editor/surfaces.rs`; the server converts trees to nodes in `surfaces.rs` and sends
      them before the view that names them. Owners are all `user` until U6; the render
      scheduler of `beside.rs` is not generalised yet: U3 renders in the command that
      asks, and handlers beside typing come with U5)
- [x] U3 Scheme: `define-component`, `ui-open!` and the first elements (`ui.scm`:
      `ui-open!`, `ui-close!`, `ui-set-state!`, `ui-update!`, `ui-state`, `text`, `column`,
      `row`, `spacer`, `separator`, `canvas` with its `canvas-*` items. The bordered box is
      `framed`, because `box` is Steel's own and cannot be redefined; its kind on the wire
      is still `box`. A render runs in the command that opens or sets, not beside typing)
- [x] U4 Client layout, painted in the GUI and the terminal (`vyne-client/src/surface.rs`
      places boxes in cells; `vyne-tui` and `vyne-gui` paint them. No focus or events yet: U5)
- [x] U5 Models with list and tree, navigation, focus, events (deviations, owner may
      reverse: navigation keys are taken in Rust before the keymap, so a plugin cannot
      rebind them yet, and the previous element is `M-TAB`, not `C-c TAB`; handlers run
      as the command `ui-event`, not beside typing yet; cursor, open nodes and focus are
      per surface, not per window; mouse clicks on rows in the clients are not wired yet)
- [x] U6 Owner cleanup on unload, errors and engine rebuild (slice 1) (the owner of a
      surface is the package that was loading when its component was defined, else `user`;
      unload closes a package's surfaces and takes its components back, which only the
      Scheme side checks, not with a real package in a test; three refused renders stop a
      surface; a rebuilt engine stops every non-`vyne` surface and keeps its state)
- [x] U7 Table, progress, `ui-every!`, `ui-task!` (slice 2). Sorting (`s` cycles the columns) and the substring filter run in Rust over the whole model. A timer fires only while some session's window shows the surface (minimum one second); events go to the handler as the command `ui-event`, as in U5. `progress` takes 0–100 or `#f` (drawn as `…`, not animated). `ui-task!` records the task and `ui-close!` cancels it. Not wired: the sort column is not clickable with the mouse.
- [x] U8 Clickable segments, decorations, context entries (partly). Built: `decorate-line!` (gutter, end of line, above), `decorate-range!` and `undecorate!` with owners and keys, kept in Rust and merged into views as data (a diagnostic's sign wins a line); `segment-action!` makes a status item clickable (wire `Segment::action`/`label`, `UiTarget::Segment`, run by the command `status-item-run`) and `status-items` chooses one from the keyboard; `define-context-entry!` with `context-menu` (`C-c C-SPC`) in the completion interface; an unloaded package's decorations, items and entries go. Not built, owner to say if wanted now: mouse clicks on status items and on `above` rows in either client (the wire carries them; `above` notes are written after the line's text by the clients), a right click for the context menu, decorations that move with edits (lines stay as given), `Popup::surface`, and `decorate-hover!`.
- [x] U9 Buttons, toggles, fields, choices, selections, grid, stack, scroll, split. Keys go to the element with the keyboard in Rust (a field takes plain characters and DEL; toggles, choices and fields change in the stored tree at once so fast typing loses nothing, then the plugin's render takes over). A selection is a column of toggles built in Scheme. Deviations: a scroll draws only boxes that fit whole and its `top` is kept by the component (no scroll keys yet); a split has no dragging; fields have no cursor movement, selection or undo (a line, not a buffer, by design); controls cannot be clicked with the mouse yet.
- [x] U10 Stall and flood tests, accessibility checks, faces. Tested: a handler that never ends is stopped two seconds after it began (the limit is on the command of a surface event, not on typing, and the stop is a Quit with a message, not yet counted as one of the three failures); three thousand updates in one command leave the last state and the editor still takes keys; an element that takes keys or is a drawing needs a `label` or the tree is refused; moving focus says "label, kind, setting" in the message area. `ui-*` faces (`ui-muted`, `ui-border`, `ui-selected`, `ui-heading`, `ui-progress`, `ui-button`, `ui-error`) look as theme faces unless a theme defines them. Not done: a screen reader or the terminal cursor following focus (only the message), contrast checks of the new faces in the design scheme, and a flood checked against a real server and clients.
- [x] U11 Documentation, reference, examples (`docs/site/plugin-ui.md` with seven examples run by a test, the generated reference, `docs/features/ui.md`; images wait for M12)

Decisions taken on 2026-12-01 for the plan's open questions (section 17); the owner can
reverse any: (1) surfaces are a new kind of buffer; (2) handlers run beside typing,
commands only for what must prompt, with a time limit on an event's command; (3) M30 may
start after slice 2; (4) large data lives in Rust models filled from Scheme, sorted and
filtered in Rust; (5) layout is in `vyne-client`, shared by both renderers; (6) context
menus use the completion interface at the bottom; (7) previous element is BackTab if the
key model takes it as a small change, otherwise `C-c TAB`; (8) labels are required and
announced through the message area and the terminal cursor, native screen-reader support
later; (9) M28: edited text stays text with decorations, only navigable structures move;
(10) the limits of section 7.3 are defaults, not settings; (11) a rebuilt engine stops
non-Vyne surfaces and keeps their state; (12) review threads (`block`) are left to M21;
(13) the proposed keys stand.

**Done when:** a sample plugin builds a tree panel with actions, a status item and
gutter marks that work in the GUI and in the terminal client (from M13); everything in
it can be operated from the keyboard; a plugin that stalls or floods updates does not
delay typing.

### M28 — Built-in interface on the UI framework

**Goal:** the directory editor and every other built-in feature that suits it are drawn
with M20's framework, so that Vyne's own interface and plugins' are made of the same
parts, and each part is drawn in one place. Asked for by the owner on 2026-11-29. Not
started: it waits for M20.

**Risk:** a feature can lose what it did well as text (editing it, searching it, its keys,
speed on large lists), and moving it can break users' keys, faces and scripts.

- [x] List every built-in feature that draws an interface, and for each say whether it
      moves, and to which elements, or stays as text, and why. Anything the framework
      lacks for it is added to the framework (M20), not drawn beside it
      (done 2026-12-02 in [ui-inventory](docs/features/ui-inventory.md); the process monitor, debug panel and image view
      were already moved by their milestones)
- [x] Directory editor (M3): the tree explorer is a `ui-tree` surface in the side panel (done 2026-12-02; the
      dired-style listing stays text, since its names are edited in place, see the inventory)
- [x] Help and documentation at the cursor, with links that can be clicked (clicks on help
      links done 2026-12-04, see [help](docs/site/help.md); done 2026-12-06: M20 has a text
      element with inline links, `set-linked-text!` with `ui-link`s among strings, and help's
      pages are drawn with it. The element is the text of a read-only buffer, not a node of a
      surface, so search, copy, the cursor and `RET`, `s` and `o` on any name are as before;
      the editor's special case for `help-follow` on a click is gone. Documentation at the
      cursor holds no links and is the popup of `show-markdown-at-cursor!`, see the popups
      item. Checked by tests, not seen in a window)
- [ ] Transient menus, which-key, prompts and the command menu (M2) (looked at 2026-12-06
      and left: both clients already arrange them with `vyne-client`'s `menu.rs` and
      `status.rs`; a surface is a box in a window or at the cursor and takes its own keys,
      and there is no element for a list at the bottom of the window with its input, matched
      text and side preview. Moving them means building that first, with no gain to the user.
      2026-12-06: the framework part is built: `ui-field`'s `'list` option lets the field drive
      a list's cursor while it is typed in, and a narrowed list marks what matched, see
      [panels and charts](docs/site/plugin-ui.md#a-list-with-an-input-line). It was then built
      with a file prompt's candidates and captured beside `find-file` in the window. Moving the
      built-in menus, which-key, prompts and command menu onto it would lose, as seen: the
      panel under the windows (it takes a window of its own with a status line, and the
      keyboard leaves the text's window), a height that follows the matches, the rounded inset
      panel, the icons of file kinds (a surface draws a character), the count, and a chosen
      row before the first move. From the code: the prompt's input is a buffer, with the
      minibuffer's keys, history and yanking, where a field only appends and deletes at its
      end. So they stay as `prompt!` and `define-menu` draw them, which plugins also have.
      The item stays unchecked, as they are not drawn from surface elements)
- [ ] Popups, completion lists and hover content, including those of language servers (M5)
      (framework done 2026-12-02: `Popup::surface`, `ui-popup!`; the completion, signature and hover popups still draw rows. Looked at 2026-12-06 and left:
      they are rebuilt on every keystroke, and a surface popup would send an element tree each
      time and has no placing above the cursor or back at the word's start, chosen row,
      matched text or icon column; moving only hover would add a second way to draw it and
      remove none of the row drawing. 2026-12-06: the framework part is built: `ui-popup-beside!`
      places `ui-popup!`'s surface above or below and back (a new name, as the
      signature of `ui-popup!` is promised), both clients put it at the cursor, and a list in it has the
      chosen row, the icons and the filter's match. It was captured in the window beside
      completion. Moving completion, signature and hover onto it would lose, as seen: a box
      as wide and as high as its rows (a surface popup is 60 columns wide and as high as the
      list's `'rows`, even with fewer rows) and its text standing under the word (`'back` does
      not allow for the icon column). From the code: completion's detail column, and a
      surface built and sent whole on each key. So they stay in the popup of rows, and the
      item stays unchecked)
- [ ] Status line, tab line and workspace bar (M18)
      (framework done 2026-12-02: a click on a segment with an action runs it, in both clients; the lines themselves are still drawn by `status.rs` and the clients. Looked at 2026-12-06
      and left: they are window chrome laid out each frame by each client from the segments,
      `status.rs` shared between them, while a surface is a tree held by a buffer and laid out
      in cells, so the window's lines would look different and cost more)
- [x] Result lists: diagnostics (M5), compilation (M7) and project search (M17), whose
      results stay editable (decided 2026-12-02: they stay text with decorations, see the
      inventory; the list of all diagnostics has since become a `ui-table` surface)
- [x] Gutter marks and inline text, such as Git's change indicators (M27)
      (plugin marks already go through `decorate.rs`; language server signs and Git's changes stay
      in `view.rs` for speed, see the inventory)
- [x] Reload every view (asked for by the owner on 2026-12-03): each mode names its reload
      command with `define-reload!`; `reload-view` reloads the view at hand and
      `reload-all-views` (`C-x x G`) every open one, files changed on disk among them,
      skipping files with unsaved changes and saying how many (done 2026-12-03 for the
      directory editor, explorer, bookmark list, project search results and file buffers,
      and Evil's `evil-refresh`; a package's entry goes when it is unloaded; checked by
      tests, not seen in a window. Not yet: a command runs only in the buffer the window
      shows, so the window passes through each view and back, which changes the order of
      buffers and runs their hooks; a core helper to run a command in a buffer without
      showing it would end that; the summary is written before the files' own "Reverted"
      lines; the browser, process monitor, debug panel and help have no reload; Git's
      views register theirs with D1. Looked at 2026-12-06 and left: the process monitor
      already reads on its timer and the debug panel on the debugger's events, so a reload
      command, mode and key row would gain at most one interval; help pages are kept as text, so
      there is nothing to read again; reloading the
      browser's page needs a new request to the window client (M12). The core helper and the
      summary's order change how every command and revert runs, for little gain)
- [ ] Features of milestones built meanwhile that fit are added to the list as they come
      (brought up to date 2026-12-06 in the inventory; stays open while milestones are built)
- [ ] Commands, keys, Scheme names, settings and faces keep working, as version 1 of the
      interface [promises](docs/site/stability.md) (holds for the explorer so far: its commands are the same names; `n j p k` are the new
      `explorer-next` and `explorer-previous`, and `RET`, `SPC`, `C-f` and `C-b` are the tree's own)
- [x] The drawing a moved feature replaces is removed from the server and the clients (the explorer's text, rows and
      Git font-lock rules are gone; the process monitor, debug panel and pictures had none left)
- [x] Each moved feature is no slower than before, within the budget of section 2, has the
      same keyboard use, and has terminal behaviour (M13)

**Done when:** every feature listed as moving is drawn only through the framework, in the
GUI and (from M13) the terminal; those that stay say why; the tests of each passed before
and after the move.

### M30 — Process monitor

**Goal:** a view in the style of `btop`, built with the UI framework once that is
complete (M20), that tracks every process Vyne starts and how much memory, CPU and GPU
each uses, and from which certain processes can be stopped. Asked for by the owner on
2026-12-01. Built on M20 (2026-12-01); GPU per process is not readable (macOS needs root), the view says so.

**Risk:** stopping a process the interface depends on takes away what it does. Per-process
GPU use may not be readable without privileges, and what can be read differs between
platforms: find out, macOS first, before building the view. Reading figures may need a
new dependency, which needs the owner's OK, and reading them often costs CPU itself. A
process's number can be given to another by the time it is stopped.

- [x] One list of every process Vyne starts, saying what started it and what it is for:
      language servers, compilations and other processes (M7), Git, package fetches (M8),
      and agents (M10) and terminals (M22) once they exist; the server and its clients
      are listed too, and what any of them starts is shown under it
      (built 2026-12-01: server, language servers, script processes, Git and package
      fetches, and what each started; 2026-12-03: clients, by the process number their
      hello now carries, the `git` and compiler of grammar builds, through
      `vyne_grammar_loader::watch_builds`, and terminals; agents register through
      `monitor::track`)
- [x] Memory, CPU and GPU use of each, read while the view is open and not otherwise; a
      figure that cannot be read says so rather than showing none used
- [x] The view, in the style of `btop`: totals with a short history, and a table that
      can be sorted and filtered, drawn only through the framework, worked by keyboard
      and mouse, with terminal behaviour (M13)
- [x] Stop a chosen process, asking first, and forcibly only if it does not end; which
      kinds can be stopped is decided for each, and nothing Vyne did not start can be
- [x] Tell the user that stopping some services might affect the user interface: a note
      in the view, and before such a process is stopped, what will be affected, such as
      completion and diagnostics going with a language server (asked for by the owner on
      2026-12-01)
- [x] Scheme functions, user documentation and a function reference

**Done when:** every process Vyne has started is listed with its figures, or with why one
cannot be read; one can be stopped from the view; nothing the interface depends on is
stopped without the user being told what will be affected and agreeing.

### M22 — Embedded terminal

**Goal:** run shells and full-screen programs in a Vyne window, as Emacs `vterm` does.

**Plan, to be confirmed by a spike:** use Ghostty's terminal emulation library,
`libghostty-vt` (MIT, released as `vt-1.0.2`, with Rust bindings
[libghostty-rs](https://github.com/uzaaft/libghostty-rs), MIT or Apache-2.0). Vyne
owns the process and its pseudoterminal (from M7) and does the drawing. Rex, the other
option named, is not a basis: it is proprietary beta software, and we found no terms
for embedding or redistributing it and no promise that its interface will stay. It can
be an optional integration with a Rex the user has installed.

**Risk:** the bindings need a Zig toolchain (0.17 according to their notes) and by
default download Ghostty's source during the build, against Vyne's pinned, locked
builds; the library is C code behind `unsafe`, which the workspace forbids outside a
crate that opts in; the bindings are young. A program's output is untrusted.

- [x] Spike (macOS and Linux passed offline, Linux on 2026-12-03; the optional `ghostty` feature
      and `scripts/ghostty.sh` are built): build `libghostty-vt` from pinned sources with no network access on macOS
      and Linux; record the licences, toolchain, binding crate and `unsafe` boundary in
      a decision
- [x] Terminal helpers in Rust: pseudoterminal, emulator and screen state on workers,
      with batching and backpressure; screen changes reach clients as view updates
      (built-in emulator behind the `Emulator` trait; run against a real `sh` through the
      server with both emulators, `crates/vyne-server/tests/terminal.rs`; not yet seen in a
      real window; see `docs/features/terminal.md`)
- [x] Terminal buffers: open (`M-x terminal`, `C-x p s`), split, resize, scrollback (wheel,
      copy mode), copy and paste, and ending the process (`C-] k`, the line under the last
      screen, `q`)
- [x] Terminal mode: keys go to the program without waiting for Scheme, one escape key
      (`C-]`, `C-] C-]` sends it) reaches editor commands, and a copy mode moves by rows and
      copies them (done in Rust, as it must not wait for Scheme; it is not a buffer, so
      search and region commands are not in it)
- [x] Colours from theme faces, cursor shapes, links, mouse, and the keyboard protocols
      programs ask for (done: faces, shapes, text links by click, a click and the wheel
      sent to a program that asked for the mouse; 2026-12-03: the release, drags and motion
      (the `Mouse` request), OSC 8 links to web addresses only, whose target the question
      shows, and `r` reruns an ended terminal; 2026-12-05: the Kitty keyboard protocol's
      five flags and OSC 8 under Ghostty's emulator; not reported to programs: modifier
      keys alone, Super, lock keys, base layout keys)
- [x] A program in the terminal cannot run editor commands or read the clipboard
      without permission (output only changes the screen and a cleaned title; no
      clipboard or command path exists; tested in `vyne-core::terminal`)
- [x] Ports opened from a terminal: when a program in it starts listening on a port, ask
      whether to open it in the embedded browser, in the external browser or not at all
      (asked for by the owner on 2026-12-01, who wrote "terminal" for the two places,
      read here as browser). Proposed: the question takes none of the keys being typed
      into the terminal, and is asked once for each port
- [x] The terminal client (M13) shows terminal windows; so does the window (GPUI)
- [x] Optional: list and attach to the sessions of an installed Rex (2026-12-03,
      `M-x rex-sessions`, run against Rex 0.1.0 (2045): Rex has no command that attaches a
      terminal, so a session is shown in the Rex app or its focused pane's screen copied into
      a buffer; see `docs/features/terminal.md`)
- [x] Interface designed from the design scheme and shown to the owner first, as the
      design has no terminal screen (`docs/design/terminal.md`, awaiting the owner's view)

**Done when:** full-screen programs such as a pager or another editor work; a command
with heavy output does not delay typing; a client that reattaches sees the same
terminal.

### M32 — One `vyne` binary and the window shell

**Bucket B, step 2. Approved 2026-12-02.** The groundwork Vyne Board
needs from the app shell ([spec](docs/board/CLAUDE.md#single-binary-design)). Item sizes
are in brackets.

**Goal:** `vyne` alone opens Vyne's window, and the window process can open more than
one top-level window when asked to.

**Risk:** linking GPUI into the command-line program makes headless commands load GUI
libraries; one GUI process for several windows changes how the window starts today.

- [x] `vyne-gui` folds into `vyne` (`crates/vyne-cli`, which plays the spec's
      `crates/vyne`) behind a `gui` cargo feature that is on by default; `vyne` with no
      subcommand opens the main window, and the existing subcommands stay (M)
- [x] `vyne-tui` becomes the `vyne tui` subcommand (decided by the owner on 2026-12-02, reversing
      M13's binary of its own); `connect_or_start` re-runs `vyne server` as before (S)
- [x] Headless subcommands never load GUI libraries, so a build without `gui` works for
      `relay --remote` on remote hosts (S)
- [x] The window process opens a second top-level window on request, and the server can
      ask a connected window process to open one, which a new protocol request carries (M)
- [x] Documentation: running, and the architecture note on processes (S)

Built on branch `claude/m32-one-binary-694d8e`. Not yet seen in a real window: the hand-off
and the second window were checked only by a server test of `Request::OpenWindow` and by
the build, not on screen. The server's single-instance lock is the existing `flock` of
`vyne_server::socket::claim`, so there is no new lock to test.

**Done when:** `vyne` opens the window; a second `vyne` hands off to the running window
process and exits; a build without `gui` runs every headless subcommand.

### M33 — Board 1: binary skeleton

**Bucket B, step 2.** Spec milestone 1. Depends on M32.

**Goal:** the `vyne` subcommands of the board exist, behind the single-instance lock, and
`vyne board` opens an empty Board window.

**Risk:** the engine must not slow the editor's server down, or keep it alive when the
user expects it to quit.

**Mapping (decided 2026-12-02, see [the integration doc](docs/vyne-integration.md#where-each-piece-runs)):**
the engine runs inside the editor's server process, which already holds the one lock per
user (`vyne_server::socket::claim`, a `flock` released by a crash). `board-ipc` has its
own socket in the same private directory, so board crates need no Vyne types. The lock
stays where it is, as paths of about 100 bytes are refused.

- [x] Subcommands `board`, `mcp`, `hook`, `engine --background`, `relay --remote` and
      `integrations` parse, and say "not yet" until their milestone (S)
- [x] Crates `board-core` (types, no IO, no GPUI), `board-ipc` and `board-ui`, behind a
      `board` cargo feature that is on by default; `board-ui` takes GPUI from the
      workspace's lock, never a pin of its own (M)
- [x] The engine is hosted in the server process; `board-ipc` socket and handshake (M)
- [x] `vyne board [--project ID]` asks the running window process for a Board window,
      starting one if none runs, then exits (M)
- [x] An empty Board window in `board-ui` (S)
- [x] The server stays up after the last window closes while agents are connected or
      "Keep syncing in background" is on, which it is by default (decided by the owner on 2026-12-02);
      the tray's Quit (M37) stops it (S)
- [x] Two-process tests: the lock, the handoff, and a lock left by a killed process (M)

Built on branch `claude/m33-board-skeleton` ([how it is wired](docs/board/wiring.md)). Not
yet seen in a real window: the Board window was built, not drawn on screen. The server
stays by default, and `vyne server --no-keep` turns that off; the setting itself waits for
M37's Settings screen.

**Done when:** `vyne board` opens one Board window whether or not Vyne was running, and a
second `vyne board` does not start a second engine.

### M34 — Packaging: macOS app and Linux build

**Bucket B, step 2.** Nothing packages Vyne yet. Board 2 needs an installed app to
register its launcher entry. Depends on M32.

**Goal:** Vyne installs as an app on macOS, and builds, runs and installs on Linux.

**Risk:** the Linux window has never been built (M25), and the embedded browser on Linux
needs a different web view (M12).

- [x] `Vyne.app` bundle: `Info.plist`, icon, `vyne` as its one executable, built by a
      script (M): `scripts/package-macos.sh`, docs/packaging.md; Vyne's mark as the icon, ad hoc
      signature, not opened from the Dock by hand
- [x] Linux: the window and the terminal build and run, with the browser left out where
      it cannot be drawn; CI builds Linux (L): GPUI with its X11 and Wayland backends, web
      pages shown as their address, CI installs GPUI's libraries; in an arm64 container
      `vyne tui` and its terminal ran, and the window opened and ran under Xvfb but drew
      nothing, as a bare GPUI window there did not either (docs/packaging.md)
- [x] The Linux window seen drawn on a real desktop, opened from its menu entry (S): under
      Wayland (Sway, headless, software drawing) in the arm64 container, installed with
      `scripts/install-linux.sh` and started from `vyne.desktop` by `gio launch`, as a menu
      does; the start screen drew, and `vyne board` opened the Board window beside it. Not on
      X11: under Xvfb GPUI drew nothing, its own bare window included
- [x] Linux install: the binary, `vyne.desktop` and an icon (S): `scripts/install-linux.sh`,
      tried only into a temporary prefix on macOS; the entry opens a build with no window
      until the Linux window item above is done
- [x] One-step install (S): `scripts/install.sh` puts `Vyne.app` in /Applications (or
      ~/Applications) and links `~/.local/bin/vyne` on macOS, and runs
      `scripts/install-linux.sh` on Linux; tried on macOS into scratch directories
- [x] M22's Linux check, which waits for this build (S): Zig 0.15.2 and the pinned Ghostty
      prepared once, then `libghostty-vt-sys` rebuilt with no network in an arm64 container;
      the emulator's test and the terminal tests passed, and a terminal in `vyne tui` ran
      (docs/decisions/0030-embedded-terminal.md)

**Done when:** a built `Vyne.app` opens from the Dock, and Vyne opens from the Linux
application menu.

### M35 — Start screen

**Bucket B, step 2.** Vyne has no start screen. The spec asks for an "Open Board" tile on
it. Depends on M19, M20 and M33.

**Goal:** a start screen in the window with recent projects and an "Open Board" tile.

- [x] A start screen drawn with M20's framework, in Scheme, over a Rust helper that opens
      the Board window (S)
- [x] Recent projects from M19's known-projects list, each opening its project or its
      board; every row chosen by keys (S)
- [x] A setting for whether it shows at start, editable in the UI (S)

Built on branch `claude/cranky-bell-0fb26b` ([how it works](docs/features/start-screen.md)).
The board's key is `C-c v`, as `C-c B` is `browse-url`. The toggle lasts as long as the
server; it is not written to a file. Not yet seen in a real window or terminal.

**Done when:** opening Vyne with no file shows the start screen, and its tile opens the
board.

### M36 — Board 2: launcher entries

**Bucket B, step 2.** Spec milestone 2. Depends on M33, M34 and M35.

- [x] macOS: `Vyne Board.app` inside `Vyne.app/Contents/Library/`, whose stub runs
      `../../MacOS/vyne board`, linked into `/Applications` on first run (M)
- [x] The `vyne://board/<project>/<card>` scheme on macOS and Linux (S): parsed and routed
      through `vyne board --project`; the card is carried and M39 opens it
- [x] Linux: `vyne-board.desktop` with `Exec=vyne board`, and the scheme handler (S)
- [x] Settings: repair and re-register the launcher entries (S). Done as `vyne launchers`
      (also run once on a first run of an installed Vyne); in the Board window it is a row of
      the Settings screen (M39), which runs `vyne launchers`
- [ ] Windows' Start-menu entry waits for M49

Built on branch `claude/m36-launchers` ([how it works](docs/packaging.md#launcher-entries-m36)).
Checked: the bundle's structure, `plutil` and `codesign`. Not seen: a link opened from the
Dock, Launch Services delivering a `vyne://` event, or anything on Linux.

**Done when:** "Vyne Board" opens the board directly from the Dock and from the Linux
application menu, and a `vyne://` link opens a card.

### M37 — Board 3: engine and `vyne mcp`

**Bucket B, step 2.** Spec milestone 3. Depends on M33 and M19.

- [x] `board-store`: SQLite with FTS5, migrations and the event log (M; new dependency)
- [x] `board-sync`: sessions, heartbeats, claims, the command bus and guardrails; only it
      changes state (L)
- [x] `board-core` state machines and claims, with table-driven tests (M)
- [x] `ProjectRegistry` implemented over M19's project API (S)
- [x] `board-mcp`: the MCP server in process and the `vyne mcp` stdio relay, which starts
      `vyne engine --background` when no engine runs (M)
- [x] Background mode and a tray or menu-bar icon with sessions, Needs You, Open Board,
      Pause sync and Quit (M; new dependency). Built for macOS, and not looked at on screen
- [x] The Projects screen: connect, edit and remove a project, through `ProjectRegistry`,
      by keyboard as well as pointer (S). Built in M39: select (RET), add (`a`) and forget (`x`
      twice) by keys; "edit" is remove and add, since a project is its folder. No pointer yet
- [x] The tray and menu-bar menu reachable from the keyboard where the platform allows,
      and each of its actions also a command in the Board window (S). The menu is the
      platform's own, so macOS reaches it by its menu-bar keys. In the Board window: Pause sync
      is `P` on every screen, Needs You is the header and the Workflow's `?` column, and the
      window is Open Board; Quit stays the tray's, since quitting the server from a window
      would end every agent's session
- [x] Settings: keep syncing in background and start at login (S). The engine keeps the
      two settings (`board.settings`, `board.set_setting`) and the Settings screen toggles them.
      M43 acts on them in `vyne-server` (`host.rs`): `start_at_login` writes a macOS
      LaunchAgent plist in `~/Library/LaunchAgents` when it is turned on and removes it when
      off (never at any other time); `keep_background` is read once as the server starts, so
      a change is for the next start
- [x] An end-to-end test with a fake agent (S)

Built on branch `claude/m37-board-engine` ([how it is wired](docs/board/wiring.md#the-engine-m37)).
Not built, since their milestones are later: the orchestrator's tools `submit_plan`,
`assign` and `propose_rule` (M42), and the localhost HTTP endpoint (M46, decided by the
owner on 2026-12-02).

**Done when:** a fake agent connected through `vyne mcp` claims a card with every Vyne
window closed, and the tray shows its session.

### M38 — Board 4: Claude Code integration

**Bucket B, step 2.** Spec milestone 4. Depends on M37.

- [x] Check Claude Code's current MCP and hook configuration first, and record what was
      found in the adapter's module documentation (S)
- [x] `vyne hook <event>` (S)
- [x] `board-integrations` adapter for Claude Code desktop and command line: detect,
      install, uninstall, status and a diff before writing, with the absolute `vyne`
      path (M)
- [x] Fixture test of install, reinstall and uninstall that round-trips (S)
- [x] The Agents screen: detected tools and live sessions by origin, Connect and Disconnect
      with the diff shown first, all by keyboard; `vyne integrations` does the same
      headless (M). Built in M39 for the user scope; "Jump to terminal" waits for M46's
      terminal launcher

**Done when:** Claude Code started in any terminal reports its session and steps to the
board.

### M39 — Board 5: Board UI

**Bucket B, step 2.** Spec milestone 5. Depends on M36 (deep links), M37 and M38.

The screens are designed in [docs/design/board.md](docs/design/board.md) and drawn on the
design canvas (Agents page, Vyne Board row), for the owner to see before building.

- [x] Plan, Build and Test swimlanes with live cards (L). The columns are Queued, Waiting for
      agent, Ongoing, Needs you, Completed and Failed; Completed and Failed show a count until
      focus is in them. The window asks `board.changes` once a second (a push subscription
      would need a channel in `board-ipc`) and refetches when something changed, and on
      every fifth poll
- [x] The Deliverables screen: create and edit deliverables and their acceptance criteria (M).
      M43 added what the engine lacked: `board.deliverables`, `board.set_deliverable` and
      `board.remove_deliverable` (migration 6 keeps them). The screen has the tabs
      Deliverables, Plans (M42) and Import (M40)
- [x] Everything driven by the keyboard (asked for by the owner on 2026-12-02): move between
      lanes, columns and cards, open and close the panel, answer, retry, reassign, turn into a
      rule and cancel by keys, with focus always visible; mouse optional (M). Done for every
      screen, with the keys drawn as keycaps in the sidebar. The mouse came later (below):
      rules are still reordered with `J` and `K` only
- [x] The detail panel: steps, answer box, and retry, reassign and cancel (M). `board.cancel`
      is new: it fails a card whoever holds it, and it can be retried. Not built: "Why this
      agent?", the plan editor and diffs, since the engine keeps no assignment reasons yet
- [x] Needs You, and desktop notifications with deep links (M; new dependency:
      `mac-notification-sys`). A watcher in the window process (any Vyne window, not only a
      Board one) notifies a card that starts needing the user, with its question; the click
      opens `vyne://board/<project>/<card>`, which needs M36's launcher entries. Nothing
      notifies while no window process runs: the tray does not
- [x] The board, Needs You and Knowledge panels docked in Vyne's main window (M): `C-c b b`,
      `C-c b n`, `C-c b k` (`board-dock!`) show a `board_ui::Dock` below the text of an editor
      window, with clickable tabs and a close button; `Esc` hands the focus back. Never seen
      in a real window

Asked for by the owner on 2026-12-03, in build order:

- [x] Drafts and project isolation (M): a card can be a draft (`Status::Draft`), which no
      rule, orchestrator or agent sees until the user promotes it; `board.add_card` takes
      `draft`, and `board.move_card` moves a card among the drafts or out of them. Each
      project keeps its own import settings (`import:<project>`); a session of no project
      is offered and may claim no card; claims warn of shared files only within a project
- [x] Queued cards are picked up (S; reported by the owner the same day: an agent did not
      take a card moved to Queued). A queued card no rule gives an agent waited for the
      orchestrator, which is off by default, so nobody ever had it. With the orchestrator
      off it is now offered by `next_work` to any agent of its project, and claiming it
      assigns it. A session that began before its project was added gets the project on
      its next call (it was offered nothing). Claude Code, which never asks by itself, is
      told of waiting cards as context by its `SessionStart` and new `UserPromptSubmit`
      hooks (`vyne integrations install` again to get the latter). Not done: Vyne starting
      an agent by itself for a waiting card
- [x] Attachments on drafts and cards (M; asked for later the same day): a card or a draft
      carries pictures, files, texts and links (`board.attach`, `board.detach`; store
      migration 9, an `attachments` table with each row's project). A picture or file is
      copied into its project's `.vyne/attachments`, which a `.gitignore` there keeps out of
      git; a project Vyne knows no folder for takes texts and links only. Links must be
      http or https; at most 32 a card. The agent is given them with the card in
      `next_work`, `claim` and `get_context` (pictures and files as absolute paths), so a
      draft's reach its agent once it is promoted. In the panel: pictures shown, texts
      previewed, a click opens a link or file, ✕ removes one (and the kept copy); `A` (or
      the right-click menu) offers the file picker, a text or a link; files dropped from the
      Finder on a card or the panel are attached
- [x] Everything the keys do, the mouse does too (M): click to choose a card, lane, row,
      screen, project, tab or button; double-click to open; a right-click menu of what the
      keys do there; the wheel scrolls
- [x] Drag and drop (M): cards are dragged between lanes, into and out of Drafts, and
      within a column, with a line where the card will land; it saves with
      `board.move_card`, as `J`, `K`, `H` and `L` do. Cards keep the order given
      (migration 8, `cards.position`)
- [x] Vyne's font and settings (M): the window draws with the interface font family, size
      and line height and the theme's faces that Vyne's editor windows use, from the
      server's `Style`, and follows them when they change

Built on branch `board-mouse-drafts` ([how it is wired](docs/board/wiring.md#mouse-drag-and-drop-drafts-look-and-isolation-2026-12-03),
[the user page](docs/site/board.md)). Seen in the real macOS window (`dist/Vyne.app` with the
debug binary, against a scratch engine): two projects kept apart, the Drafts columns, Vyne's
own font and theme, cards promoted, reordered and drafted live, a move across projects
refused. Then, by mouse in that window: a click focuses a card, a double click opens its
panel and a click on its "close" closes it (the panel's hints are buttons), a draft dragged to
Queued is promoted, a drag within Queued reorders, a drop on Ongoing is refused with its
message, the "⋯ Actions" menu opens and a click on its row runs it, a lane title folds, the
sidebar switches projects, and the wheel scrolls. `interface-font-size` and `theme-dark`
changed on the server redrew the open window at once. Not seen: a right click (the tool
would not send one; the menu it opens is the one "⋯ Actions" opens, tested in `state`), and
the tint and line while a drag is held. Attachments, seen the same way: a picture, a text
and a link attached over the board socket show in the panel (a `javascript:` link refused),
the "A attach" button opens its menu, and ✕ removes a link and a picture, whose kept copy
goes too. Not seen: a file dropped from the Finder, the file picker, or a text or link typed
in the window (the tool can neither drag from the Finder nor type into the window); those
paths are tested in `state`.

Built on branch `claude/m39-board-ui` ([how it is wired](docs/board/wiring.md#board-ui-m39)).
Seen: the window against a real engine with seeded cards, in a screenshot of the Workflow
screen (its columns past the screen's edge were cut off). Not seen: the detail panel, the
answer box, the menu, the other screens, Day, a notification, or a click on one.
Not built: the Deliverables screen, "turn into a
rule", "Why this agent?" (pointer handling came on 2026-12-03, below).

**Done when:** an agent's card moves across the board live, a question it asks reaches the
user as a notification that opens the card, and all of it is done without a pointer.

### M40 — Board 5b: initial sync import

**Bucket B, step 2.** Spec milestone 5b, "Initial sync". Depends on M37 and M39.

- [x] `board-import` scanners: planning docs, agent plan files, code markers, skipped
      tests, Git branches and worktrees, Git history (L)
- [x] `ImportCandidate` with provenance and fingerprints, heuristic grouping, and re-scan
      diffing (M). The engine side too (`board-sync`: `board.import_*` commands to scan in
      the background, list, accept, edit, merge, split, reject, bulk accept and auto-accept)
- [x] The Import review screen: accept, edit, merge, split, reject, accept in bulk above
      a threshold, each by a key (M). The Import tab of the Deliverables screen: candidates
      grouped, with their sources and confidence, `SPC` marks, `a x e m S` act, `A` takes a
      second press, `+` and `-` move the threshold, `s` scans
- [x] Read-only by default; write-back is opt-in and only as a commit in a worktree (S).
      `board.import_write_back` ticks the roadmap items of completed imported cards, on a new
      branch in a new worktree, local projects only; it is a command, not run by
      `complete_card`, and "suggest removing a resolved TODO" is not built
- [x] Import settings in the UI: sources, depth of history, the threshold and auto-accept (S).
      Rows of the Settings screen, with write-back
- [x] Fixture repositories in `tests/fixtures/import/` (S): `crates/board-import/tests/fixtures/import/project`,
      with its Git history, branches and worktree built in the tests by `git init`

**Done when:** connecting Vyne's own repository proposes PLAN.md's open items, the
unmerged branches and the ignored tests for review, and a re-scan proposes nothing twice.

### M41 — ACP agent add-on

**Buckets A and B, step 3. New on 2026-12-02**, from SCRATCH.md's agent-shell idea. Board 6
needs its interface. Depends on M7 and M22.

**Goal:** Vyne runs ACP agents itself, and offers the board the `VyneAcpAgent` trait.

**Risk:** an agent's output is untrusted, and an agent can edit files.

- [x] An ACP client over the process API: start an agent, send requests, receive
      structured answers, cancel (L). **Deviation:** built on a thin JSON-RPC layer, not
      the ACP Rust SDK: v2 is behind the SDK's `unstable_protocol_v2` feature and changes
      between alphas, and each version has its own handlers anyway (`crates/vyne-acp`)
- [x] **ACP v1 and v2** (asked for by the owner on 2026-12-02), chosen per connection at
      `initialize`: Vyne asks for version 2; the agent answers with the highest version it
      speaks at or below that; an answer of 1 is accepted and served by the v1 handlers;
      error -32022 (unsupported version) is shown to the user with the versions both
      sides named. A connection then speaks one version only, and nothing is translated
      between them. While v2 is a Preview of the protocol, asking for it is a setting per
      agent, on in this plan (chosen; the owner can change it). Checked against the spec
      on 2026-12-02: see [ACP versions](docs/vyne-integration.md#acp-versions) (M)
- [x] The differences served on each version: turn end from the `session/prompt` answer
      (v1) or an idle `state_update` (v2); `session/load` (v1) or `session/resume` (v2);
      modes (v1) or config options (v2); `authenticate` (v1) or `auth/login` and
      `auth/logout` (v2); `tool_call/cancel` and `terminal/cancel` (v2) (M)
- [x] Files and terminals: on v1 Vyne serves `fs/*` (an agent reads unsaved buffers) and
      `terminal/*` (commands run in M22 terminals); v2 removed both, so the agent owns its
      files and terminals, Vyne shows its terminal output read-only from
      `terminal_update`, and reloads files it changed. On v2, review before a write comes
      only from the agent asking permission, which the panel says (M). **Not as planned:**
      v1 commands run as children of the server, not in M22 terminals; v2 terminal output
      is shown from `terminal_update`. Files the agent changed are reloaded from the diffs of completed
      tool calls, since v2 has no file-change notification (checked against the schema
      2026-12-02); a buffer with unsaved changes is asked about
- [x] Table-driven tests of the negotiation against fake agents that speak v1 only, v2
      only and both, as decision 6 keeps for protocol state (S)
- [x] `VyneAcpAgent` implemented, as [the contract](docs/vyne-integration.md#vyneacpagent)
      says (S)
- [x] The agent's edits are attributed and undoable as a unit, through per-author undo
      (M): accepted writes go into the buffer as the agent's own change, one group per turn,
      and `agent-undo-turn` (`u` in the panel) takes the last turn back in every buffer

- [x] The agent panel, approvals per hunk (v1) and per whole edit (v2) and per command, the
      live plan, the picker and the sessions overview, in Scheme on the M20/M28 surface
      framework (`agent.scm`, `acp.rs`), after the designs on the Agents page (L)
- [x] The designs' leftovers: `@` mentions (`@`, `C-c a @`: a selection, a file or a buffer,
      sent as attachments), plan pause (`p`, `C-c a p`) and edit (`e`, `C-c a e`), a fold per
      step (a button on each step and `f` folds all), the mode-line "N agents need you" item,
      and a resume picker (`C-c a r`). Deviations: the fold is a focusable button and `f`,
      not `TAB` (TAB moves the surface focus); ACP has no pause, so "pause after this step"
      cancels the turn once that plan step completes; vyne-acp has no `session/list`, so
      resume offers only the sessions seen in this run. Terminal agents are M46 (below);
      worktrees and card links are not built
- [x] Run against a real agent and seen in a real terminal (S). 2026-12-03:
      `tests/real_agent.rs` (`VYNE_ACP_REAL="opencode acp"`) passes against OpenCode
      1.19.6 on a free OpenCode Zen model: v1 settles, and asked for v2 it answers 1; the
      reply comes back. In `vyne tui` (tmux, isolated state) the panel showed OpenCode, ACP
      v1, the model, effort and mode, the prompt and the reply "pong". That found a bug: a
      surface's timer ran only while the window with the keyboard showed it, so a panel
      opened beside it never refreshed; any window showing it counts now. OpenCode is one
      of the default agents
- [x] Seen in the GPUI window (S): drawn by the window's own code (`vyne --capture`, attached
      to a session where OpenCode answered "pong"), header, transcript, field, buttons and
      help all shown. It found two layout faults, fixed: empty spacers, rows and columns took
      a gap each, pushing the transcript out of a half-height pane; and wrapped text did not
      wrap in the window
- [x] The panel keeps its latest lines in view in a pane too short for it all (M): a
      surface's outermost column may `'follow #t`, which shows its end when it is taller than
      its window; the panel follows, seen in the window and the terminal at half height

- [x] **Remote agents** (asked for by the owner on 2026-12-05): terminal agents start on
      another machine from the picker's Machine section: `~/.ssh/config` hosts, typed hosts,
      and tailnet machines from `tailscale status --json` (`tailscale ssh` where Tailscale SSH
      is on, else `ssh` to the MagicDNS name) (L). They run as `ssh -t host` in a Vyne
      terminal, through the login shell there; the sessions list shows the host. ACP agents
      stay on this machine (the owner's call on 2026-12-05, after remote ACP was built: serving
      `fs/*` and `terminal/*` over ssh was more than it was worth, and was taken out).
      `command -v` there first, ssh failures said in words, all of it on tasks. Worktrees are
      made there with git there. Also asked for: clone the project there when the folder is
      missing, and carry the uncommitted work over as a git bundle of a snapshot commit,
      never sending what the folder there has (`carry.rs`). A User field (`user@host`), and a
      password, passphrase or host key asked through `vyne askpass` for the one login of the
      shared connection (asked for on 2026-12-05). Tested against a fake `ssh`;
      `VYNE_REMOTE_HOST=ssh:name` runs `tests/remote.rs` against a real host (passed against
      the owner's vps over plain ssh, on the connection the owner's own `ControlPath` shares,
      and over Tailscale SSH once it was on there, with no password).
      The picker is docked at the right, and Browse… asks for the folder in the minibuffer: the
      file prompt for Project, and for Folder there a prompt whose candidates the host lists
      as the input changes (`folder-list`), asked for on 2026-12-05. The Board's `s` starts a card's agent on
      a host when Settings' Agents run on (`agent_host`) is set, in a clone of the project in
      Projects there (`agent_root`), asked for on 2026-12-05; the wake starts stay here.
      The Board's connect and clone ask a password through `vyne askpass` too (asked for on
      2026-12-05). A remote terminal agent runs in a tmux session there when tmux is
      installed (`vyne-<program>-<folder>`, `new-session -A`: started again, it attaches),
      else, or when tmux cannot start, in a plain session (asked for on 2026-12-05; checked on
      the owner's vps: the session outlived a cut connection and a second start attached). **Not as planned:** work is carried only to a new clone or worktree
- [x] **A host per card** (S): a card names the machine its agent runs on (`o` in its
      panel, `board.set_host`, or `host` when it is made), and a deliverable names one for its
      cards (a Host field in its editor): the card's, else the deliverable's, else Settings'
      Agents run on; `local` is this machine. The starts the Board makes by itself for cards
      that arrive go to that host, with the Board's tools over the tunnel; the panel shows
      **Runs on**. Asked for on 2026-12-06. Not run against a real host.
- [x] **The Board's MCP for a remote agent** (M): a card's agent started on a host is given
      the Board's tools. The server opens `board-exec`'s `Session` per host (this `vyne`
      build installed there, the engine's socket tunnelled with `ssh -R`), adds the MCP
      server to Claude Code's or Codex's command line, and the engine's wake starts go to the
      host too ([wiring](docs/board/wiring.md)). Tested with a fake `ssh`; not run against a
      real host, since installing there needs the owner's yes. Not built: a host that asks
      for a password gets no tools (`ssh` runs in batch mode); a build for another OS or CPU
      has to be put in `<data directory>/builds/<triple>/vyne` by hand

**Done when:** the board can ask Vyne's ACP agent for a structured answer with no
external agent open.

### M42 — Board 6: orchestrator on VyneAcp

**Bucket B, step 4.** Spec milestone 6. Depends on M40 and M41.

- [x] Plan, assign and approve, with reasons, confidence and alternatives (L). The engine
      side: `submit_plan`, `assign`, `propose_rule` and `board.approve_plan`
- [x] The plan-approval screen (S). The Plans tab of the Deliverables screen: `SPC` picks
      items, `a` approves them (all if none are picked), `r` rejects after asking; the card
      panel shows "Why this agent?" from `board.card`
- [x] Capability catalogue (M), with outcome stats
- [x] Grouping and classifying import candidates (M), the scanners' heuristic grouping kept
      as the fallback
- [x] Every output validated in `board-sync` against a schema (S), then the guardrails; a
      cost log and the budget checks
- [x] Works over ACP v1 and v2 alike: M41's client hides the version, so the backend sees
      only the `VyneAcpAgent` contract (S). Tested over both with the fake agent
- [x] Orchestrator settings in the UI: backend, model, thresholds and budget (S). Rows of the
      Settings screen, and an on/off row: `enabled` is new in M43 and is off until the user
      turns it on (M42 had no switch)

Built on branch `claude/m42-orchestrator` ([how it is wired](docs/board/wiring.md#orchestrator-m42)).
Not built: the `AgentSession` and `DirectApi` backends (M42 does not list them; the settings
name them and they are refused), and the host that runs the orchestrator inside the server
(see the wiring notes).

### M43 — Board 7: routing rules

**Bucket B, step 4.** Spec milestone 7. Depends on M39 and M42.

- [x] The resolver as a pure function, with table-driven tests (M): `board_core::resolve`.
      The engine applies it before the orchestrator, and a card whose rule names an agent
      with no live session waits (`WaitingForAgent`) and is given when one appears
- [x] The Rules screen, and Waiting for agent; rules reordered by keys as well as by
      dragging (M). Tabs Active, Suggested and Rejected, a form, a preview, coverage, JSON
      export and import (`.vyne/board-rules.json`), and "Turn into rule" (`u` on a card).
      Reordering is by keys (`J` `K`); dragging is not built, as the window has no pointer
- [x] Rules co-authored and suggested by the orchestrator (M): `propose_rule` stores a
      Suggested rule, and only the user's key accepts or rejects it

### M44 — Board 8: knowledge store

**Bucket B, step 4.** Spec milestone 8. Depends on M37.

- [x] Entries, search, and injection at session start (M)
- [x] The Knowledge screen, searched and browsed by keyboard (S). M39 added `board.knowledge`,
      which lists the latest entries or searches the active ones; editing an entry's text is
      not built

Built on branch `claude/m44-knowledge` ([how it is wired](docs/board/wiring.md#knowledge-m44)).

### M45 — Board 9: worktrees, Build and Test

**Bucket B, step 4.** Spec milestone 9. Depends on M39.

- [x] `board-git`: one worktree per deliverable, diffs, commit watching (M). Worktrees are
      made at the first claim of a card of a deliverable; the rules (a completed Build makes
      a Test card, a failed Test makes a Build card) and the guardrails are in the engine
- [x] Test steps with screenshots (M): `attach_screenshot` keeps a copy in the project; the
      panel draws every step, a screenshot under each visual one, and a deliverable's diff
      (the "diffs in the panel" item M39 left open)

Built on branch `claude/m45-worktrees` ([how it is wired](docs/board/wiring.md#worktrees-build-and-test-m45)).
M43 built the Deliverables screen and the card's deliverable (`board.set_deliverable`).
M48 built the commit watcher: `board_sync::CommitWatch` runs on the server's host thread.
Seen: nothing on screen; the panel's Changes section was compiled and its data parsed in a
test. Not built: the Deliverables screen (M39), so a card gets its deliverable only from
`board.add_card`; removing a worktree when a deliverable ends; a Plan card's approval making
Build cards (`submit_plan`, M42); commit watching was a library (`board_git::Watcher`) until M48 ran it on the
server's host thread.

### M46 — Board 10: more agents

**Bucket B, step 4.** Spec milestone 10. Depends on M38 and M22.

- [x] Adapters for Codex and ChatGPT desktop (one shared `~/.codex/config.toml`), Gemini CLI,
      Copilot CLI, Cursor, Amp, Goose and Aider, each checked against the tool's
      documentation first (what was read is in `board-integrations/src/others.rs`), with a
      round-trip fixture test each (L). Aider has no MCP: it is detected and nothing is
      written. Instruction-file blocks only for Amp (`~/.config/amp/AGENTS.md`); no hooks
      for any of them (their payloads were not readable, and `vyne hook` reads Claude Code's)
- [x] OpenCode adapter: written as the files OpenCode reads today put it (`mcp.<name>`,
      `type: "local"`, the command as one list, `enabled`), in `~/.config/opencode/`
      (`opencode.jsonc` if there is one) or the project's `opencode.json`; a `.jsonc` with
      comments is refused. Its docs' "V2" layout (`mcp.servers`) is not written
- [x] The Agents screen's "which ACP version each agent was given": `vyne-acp` publishes
      the agents defined and the version each settled on to `<state>/board/acp-agents`, and
      the screen lists them (`board_ui::AcpAgent`). Not built, on purpose: a generic ACP
      adapter in `board-integrations`. An ACP agent is configured per session by its client
      (`vyne-acp`, M41), not by a file, so there is nothing for an adapter to write or undo
- [x] `TerminalLauncher` implemented over M22, Vyne terminals pre-configured, and "Jump to
      terminal" (M): `VyneTerminals` (`vyne-script/src/terminals.rs`) queues an `env
      VYNE_BOARD_TERMINAL=<tab> <agent>` command that `agent-terminal` (`C-c a t`) runs in
      an M22 terminal; `vyne mcp` sends the tab with `sync_start` and the engine keeps it on
      the session (migration 9); `t` on the Agents screen and in a card's panel asks the
      server (`Request::JumpTerminal`) to show that tab (`agent-terminal-jump`, `C-c a o`).
      Never seen in a real window
- [x] Start an agent on a card (S): `s` in the panel of a card that waits for an agent starts
      its agent (Claude Code if none; `claude` or `codex`) in a Vyne terminal in the project's
      root, told to claim the card (`Request::AgentTerminal`, `agent-terminal-start-queued`).
      A card stayed queued until the user opened an agent there themselves
- [x] Keep an agent going (M): Claude Code that finished a card and stops is told the next
      card waiting in its project (the Stop hook blocks with it), one card at a time, once per
      finished card, up to 5 a session; agents in Vyne terminals are told apart by their tab.
      Agents at once (`max_agents`, default 3) in Settings caps how many hold cards: `claim`
      beyond it is refused and `s` starts none
- [x] Wake an idle agent (M): an agent in a Vyne terminal that waits at its prompt is given a
      card that arrives: every 20 s the server asks the engine (`board.wake`), which picks
      idle sessions and cards under Agents at once, each card offered once in 2 minutes, and
      types the prompt and Enter into the tab. Agents opened outside Vyne cannot be woken
- [x] Vyne starts the agents (M): for a card that waits for an agent, the server starts one
      (Claude Code, or Codex if assigned) in a terminal of the editor in the card's project,
      told to claim it, on the same 20 s tick (`board.wake` answers `starts`): up to Agents at
      once, one agent at a time in a project, each card once in 2 minutes. "Start agents for
      waiting cards" in Settings, on by default
- [x] Cards that need others, one session per card (M): a card waits until the cards it needs
      are completed and is not offered or started while a card another agent holds plans the
      same files; a plan's items say what they need (`after`, else the item before), `N` in
      the card panel edits it (`board.set_needs`). A session that finished a card takes no
      other: each card starts in a new agent with a clean context (replaced by the next item)
- [x] Idle agents are reused (S): a Claude Code or Codex idle in a Vyne terminal is woken with
      its project's next card, also after finishing others, and no new one is started there; a
      card with a picked model goes to a new agent unless the idle one reported that model. Codex needs `vyne integrations install --agent
      codex` and its hooks trusted with `/hooks`; not tried with a live Codex
- [x] Choose the model (S): `m` in the card panel picks the agent and model a card runs with,
      and Settings holds each agent's model; Vyne starts the agent with `--model`
- [x] The MCP endpoint over HTTP on `127.0.0.1` with a bearer token, off until `vyne mcp
      --http PORT` is run; `vyne mcp --rotate-token` rotates the token (M)
- [x] Its port and the token rotation in Settings (S): the port is a setting (`http_port`, 1024
      or more, default 7637) that the engine keeps and the screen edits; rotation runs `vyne
      mcp --rotate-token` after a second RET. Not yet: `vyne mcp --http` still takes its port
      on the command line and does not read the saved one

Built on branch `claude/m46-more-agents` ([how it is wired](docs/board/wiring.md#more-agents-m46)).

### M47 — Board 11: remotes

**Bucket B, step 4.** Spec milestone 11. Depends on M37.

- [x] `board-exec`: the system's OpenSSH, upload of a matching `vyne` build, `vyne relay
      --remote`, tunnels, artifact sync (L) (M23 can reuse its connections later). Built
      against a fake `ssh`, never a real host; artifact sync is `fetch` and `put` of single
      files; no shared connection per host
- [x] The Remotes settings: host, port, user, authentication and jump host (S). A remote is one
      line, `name host [user=U] [port=N] [key=PATH] [jump=J]`, added, edited and removed in the
      Settings screen; the engine validates it

Built on branch `claude/m47-remotes` ([how it is wired](docs/board/wiring.md#remotes-m47)).

### M48 — Board 12: polish

**Bucket B, step 4.** Spec milestone 12. Depends on M42 to M47.

- [x] DirectApi with the key in the OS keychain, budgets, escalation, overlap warnings,
      knowledge export (M; the keychain needs a dependency). Built on branch
      `claude/m48-polish` ([how it is wired](docs/board/wiring.md#polish-m48)); also the
      M45 commit watcher and an ACP v1 turn-ending race. Seen: nothing on screen. HTTP is
      the system `curl`, as no TLS client is in the workspace

### M49 — Windows

**Bucket B, step 4, later: after M48** (decided by the owner on 2026-12-02). Depends on M32 to M36.

- [ ] The server, sockets and processes on Windows; named pipes for `board-ipc` (XL)
- [ ] The installer and the "Vyne Board" Start-menu entry with its own AppUserModelID (M)

### M51 — Board graph 1: agent hosts that outlive Vyne

**Bucket B, step 4.** This begins the rewrite of the Board that the owner asked for on
2026-12-17. In the owner's words, the main goal is "a swarm of agents to achieve a common goal, by
having a single master to control everything and know what's happening". The kanban gives way to
goals. Each goal has a master agent and a graph of nodes that worker agents work on, and every
agent keeps running when Vyne is killed. The plan is
[docs/board/graph-plan.md](docs/board/graph-plan.md), and the screens are in
[docs/design/board-graph.md](docs/design/board-graph.md). Depends on M22 and M37. This comes
first because it is the riskiest part.

- [x] `vyne agent-host <run-dir>`, a hidden subcommand (L). It double-forks, calls `setsid`,
      owns one PTY and starts the agent on it. It logs the output (8 MiB, rotated once), keeps
      the last 256 KiB in memory, and serves `host.sock`: attach, input, resize, tail, status,
      signal and detach. It writes `exit.json` when the agent ends, and touches no store, Scheme
      or GPUI. On Linux it leaves the desktop's systemd scope if that is needed. *Done
      2026-12-17, in the new `board-host` crate with its client. It forks by running `vyne`
      again, as `unsafe` is forbidden, and reads start times from `ps -o lstart`. The Linux
      scope path (`systemd-run --user --scope`) is written but not yet tried on a Linux desktop*
- [x] `agent_runs` in a new migration, and the order of writes: the row and `run.json` first,
      then the host, then the pids (S). *Done 2026-12-17. The migration adds only `agent_runs`;
      `cards.kind`, `review`, `handoff`, `messages` and `attachments.task` come in M52's.
      `agent_started` is text, as `ps` gives it, and an `exit_signal` column was added*
- [x] The reconciler, which runs when the engine starts and before lease expiry (M). It
      reattaches live hosts, records exits, kills orphaned agents (checking each pid's start
      time), marks lost runs, and lists run directories that have no row. *Done 2026-12-17 in
      `board-sync/src/runs.rs`: `Engine::open` runs it, the server runs it every 10 s, and a
      node with a live run keeps its claim. Commands `board.run_start`, `board.runs` and
      `board.run_tail`. A lost run only marks its row: moving the node back to ready, with 3
      attempts before blocked, needs M52's statuses (done in M52)*
- [x] A test with real processes (M): start a fake agent under a host, `kill -9` the server, find
      the agent still running, start the server again, and see the run reattached with its output
      continuing. The same test runs with the host killed instead, and ends in *lost*. *Done
      2026-12-17: `crates/vyne-cli/tests/agent_host.rs`, headless (`--no-default-features
      --features board`). The engine that comes back was tested in `vyne server`; `vyne engine
      --background` opens the engine the same way*

**Done when:** an agent started by the engine survives `kill -9` of `vyne server`, and the
engine that comes back, in the window or headless, reattaches to it.

### M52 — Board graph 2: the goal graph model

**Bucket B, step 4.** Depends on M51. It reuses deliverables as goals, cards as nodes,
`card_needs` as edges, attachments as context and the event log as the master's feed.

- [x] Node statuses in `board-core` (M). Pending and ready come from the edges; running, blocked,
      needs review, done and failed are stored. `node::next` follows the plan's table, and
      table-driven tests also cover who may act: the master or the user, and the master while it
      is held. `Stage` and the lanes leave the state machine. *Done 2026-12-17 in
      `board-core/src/node.rs`, beside the old card machine rather than in its place: `board-ui`
      alone uses the old statuses and stages 111 times, and it goes in M57. A card keeps both
      statuses in step (`Card::node_go`, and the old actions set the node status), so the claim
      tools drive nodes. The 4th lost run blocks a node (`LOST_LIMIT` = 3 attempts behind it);
      the attempt counts sends back and retries too. Pause is not a status*
- [x] A migration (S) that adds `attachments.task`, `cards.kind`, `cards.review`, `cards.handoff`,
      `agent_runs.cursor` and `messages`, and maps the old card statuses onto the new ones.
      *Done 2026-12-17. The mapped status goes in a new `cards.node_status`, beside the old one
      (see the item above). A goal's context is a new `task_context` table, not
      `attachments.task`: `attachments.card` is `NOT NULL`. `agent_runs.cursor` came in M51.
      Messages and context name the goal by project and slug, as slugs are unique per project
      only. Also added: `deliverables.completed_ms` (for `complete_goal`) and, on
      `agent_runs`, the last report, hook event and output time*
- [x] Edges and event kinds (S). Adding an edge that would make a cycle is refused. A goal's
      status comes from its master and nodes. The swarm's events are `decision`, `question`,
      `new_work`, `overlap`, `conflict`, `message` and `user_action`. *Done 2026-12-17: the
      engine's calls `board.goal`, `board.add_node`, `board.add_context`,
      `board.remove_context`, `board.message` and `board.node_action` (by the user, or by the
      master with its reason) in `board-sync/src/goals.rs`. A goal is *proposed* while its
      `plan` node needs review. Holding the master comes in M53*
- [x] The live state of agents (M): `report_status`, Claude Code's hook events, and how long the
      output has been quiet, giving starting, working, thinking, waiting for permission, asked,
      paused, quiet and exited. *Done 2026-12-17. `report_status` is an agent tool for a session
      bound to a run; `vyne hook` passes `VYNE_BOARD_RUN` as `vyne_run`, and tool, permission
      and stop events are kept on the run; the host's `Status` reply says when the agent last
      printed, which the reconciler's 10 s poll stores. `board.runs` gives each run's `live`
      state and report. Nothing pauses a run yet, so *paused* waits for M53*
- [x] `VYNE_BOARD_RUN` (S): `sync_start` binds the session to its run, node and role. A live host
      holds the claim without heartbeats. *Done 2026-12-17. `vyne mcp` passes the variable, and
      the relay drops any `run` the agent names itself. The bound session holds the node's
      claim, which the live host keeps from lapsing. A relay that reconnects binds its new
      session and takes the claim. With M51's follow-ups: starting a run starts its node; the reconciler moves the
      node when its run ends (lost: ready again, and blocked by its 3rd lost run; an exit
      as `node::on_exit` says, with "ended without reporting" and the log's last lines)*

**Done when:** a goal with context, a graph of nodes and messages can be built through the
engine's calls, and every transition in the plan's table is tested.

### M53 — Board graph 3: the master

**Bucket B, step 4.** Depends on M52. This is the owner's main goal: one master owns the goal
and knows everything.

- [x] The master run (M). Making a goal starts the master, a terminal agent of the role `master`,
      in a read-only checkout of the goal branch. It plans with `submit_plan`, and the plan
      carries a worker agent for each node. The engine validates the plan, which then waits for
      approval. If no terminal agent is set up, `board_orchestrator::plan` is the fallback
      *(done 2026-12-17: `board.start_master {project, goal, program, args, env, agent, model}`
      makes the goal's plan node and starts the master on it under `vyne agent-host`, in
      `board_git::ensure_master`'s detached checkout, `.vyne/worktrees/<goal>.master` (the goal's
      branch if it is there, else the default branch), so the goal's branch stays free for
      merges and the node worktrees are not inside it. A `claude` or `codex` master is given the
      board's MCP server on its command line (`vyne mcp --socket <server>`), and
      `VYNE_BOARD_ROLE=master` has that `vyne mcp` offer `submit_plan`. The engine takes a master's `submit_plan` as the
      goal's graph: at most 40 nodes, files inside the project, no cycle, and an optional
      `agent` and `model` per node. The proposal is kept as the plan node's handoff, and the
      plan node in *needs review* is the goal's *proposed*. The user's `accept` on it makes the
      nodes, their edges and each node's agent (as the user's own pick); `send_back` returns
      the note, and the master plans again. The orchestrator's host leaves a goal with a master
      alone, and neither it, `next_work`, waking nor the hook offers anyone the nodes of a goal
      that has a plan node: they are the master's to hand out. The caller gives the master's
      program, prompt and model: the *Master agent* setting comes with M56's New goal form. Not
      done yet: the checkout being read-only (the warning on a master's changes); a direct
      `claim` of a mastered node is still allowed (since M54, only one with no live worker). Known: a send-back raises the plan node's
      `attempt`, which `LOST_LIMIT` counts, so after two send-backs one lost master blocks the
      plan node, and a master lost after approval (its node done) is not counted: item 4
      gives the master a count of its own. The branch was still `deliv/<slug>`; M54 renamed it
      `task/<slug>`*
- [x] What the master knows (M): `swarm_state` (every node, run, live state, file touched,
      question and message), `worker_output`, and `wait_events`, a long poll over the event log
      from the master's stored cursor, so nothing is missed across a restart *(done 2026-12-17,
      in `board-sync/src/swarm.rs`: `swarm_state` is `board.goal` with the goal's runs and
      their live state, open questions, whether the master is held and who accepts nodes;
      `worker_output` reads the node's newest worker run through its host, or its log;
      `wait_events` waits outside the lock, up to 60 s, for events of the goal's nodes or naming
      the goal, past `agent_runs.cursor`, which it moves (the IPC client waits 75 s for it). The
      master's own decisions are left out of its feed. Files touched come with M54's worktrees)*
- [x] What the master does (M): `assign_node`, `revise_graph`, `accept_node`, `send_back`,
      `answer_worker`, `escalate`, `message_worker`, `pause_worker`, `resume_worker`,
      `stop_worker` and `complete_goal`. Each takes a reason, is logged as a decision, and is
      validated by the engine. A change to a done or running node waits for the user. The setting
      *Who accepts nodes* (you, the master, or the master except for listed paths) applies
      *(done 2026-12-17: each is a `decision` event with its reason; they go through
      `node::next` as `Actor::Master`. `revise_graph` adds (with needs on old nodes and `after`
      on new ones), removes (cancels, marked in the review note so `complete_goal` passes over
      them) and rewires, all or nothing, and refuses running and done nodes. `accept_node`
      applies when `who_accepts` is `master`, or `master_except` and the node's planned files
      miss `accept_paths`; otherwise it is kept as a recommendation. `answer_worker` and
      `message_worker` keep a message and type it into the worker's terminal through its host
      (then Enter); `pause_worker` and `resume_worker` send `STOP` and `CONT` and mark the run
      paused; `stop_worker` moves the node first (ready, or failed) and then sends `CONT`,
      `INT`, and `TERM` 5 s later if it is still there, keeping the worktree. `escalate` is an
      `escalated` event for the user. A host that does not answer is said in the result, and
      the decision stands)*
- [x] Hold, replace and restart (S): `H` holds the master; `R` replaces it with a new run that
      rebuilds what it knows from `swarm_state` and the log; a lost master is started again with
      its session resumed, up to 3 times. Workers go on in every case *(done 2026-12-17:
      `board.hold_master {project, goal, held}` (`deliverables.held_ms`); `board.replace_master`
      asks the old one to quit and starts a new run from its `run.json`, reading the log from
      the start; `board.tick`, called by the server every 20 s, reconciles, starts a lost master
      again (Claude Code with `--continue` in the same checkout, from its old cursor) and types
      in undelivered messages. A master's end no longer moves its plan node: lost masters are
      counted on their own, and past 3 the goal shows *needs you*)*
- [x] A test with a fake master and fake workers (M): plan, dispatch, a failure that is
      re-planned, a question answered by the master, one passed on to the user, and a `kill -9`
      in the middle, after which the master reads the events it missed *(done 2026-12-17:
      `master::tests::a_master_knows_its_goal_steers_it_and_reads_what_it_missed_after_a_restart`
      drives a master and a worker session through planning, a question it answers, a hold, a
      revision, the accept settings, and the engine dropped and opened again over the same
      store file, after which `wait_events` gives only what came after its last read; the
      `agent_host` test kills a real master and has the tick start it again. Dispatch, failures
      and the real swarm are M54's test)*

**Done when:** a goal given to a fake master is planned, worked, re-planned and finished,
across a kill of Vyne, with every decision in the log and its reason.

### M54 — Board graph 4: workers and coordination

**Bucket B, step 4.** Depends on M53 and M45.

- [x] Dispatch (S). The engine starts workers on ready nodes, using the agent the master chose,
      up to *Agents at once*. External agents can still take nodes with `next_work`
      *(2026-12-17: `board.tick` starts them (`workers.rs`), one beat at a time, each in its node's
      worktree with role `worker` and the board's tools. The beat now runs every 10 s. Claude
      Code and Codex are started; another kind needs the setting `agent_program:<kind>`, an
      absolute path. A node the master gave a kind the board cannot start is offered to that kind
      in `next_work`. Claiming a node that has a worker the board started is refused)*
- [x] Isolation and merging (M). Each goal gets the branch `task/<slug>`, and each node a worktree
      made from it when the node becomes ready. Accepting a node merges it with `board_git::merge`
      (new). `update_from_goal` brings sibling work into a running node. A conflict becomes an
      event, and the master starts a fixer
      *(2026-12-17: the node's branch is `task/<slug>-node-<id>`, since git cannot hold a branch
      `task/<slug>/<id>` beside `task/<slug>`. Its worktree is `.vyne/worktrees/<slug>.nodes/<id>`.
      The master's checkout is now detached at `task/<slug>`. The merge is `board_git::merge_node`,
      in a short-lived worktree of the goal's branch, and the node's worktree is removed once
      it is merged. A conflict is aborted, blocks the node and becomes a `conflict` event. The
      fixer is the master's new `retry_node` with a note: its next run works in the same
      worktree and brings the goal in. Goals without a master keep `deliv/<slug>`)*
- [x] Handoffs and new work (S). `complete_card` takes a handoff, which dependents get in
      `get_context`. `report_new_work` goes to the master
      *(2026-12-17: `get_context` gains `nodes`: the goal, its context, the handoffs of the
      nodes needed, the review note and the master's messages. `report_new_work` is a
      `new_work` event in the master's feed. A goal's nodes no longer get the old Test/Fix
      follow-up cards)*
      *(2026-12-18: a master's `get_context` gains `master`: its goal's slug, title,
      description and criteria, the goal's context, the plan's review note and the user's
      messages. Before, the master's plan node was left out, so it never saw the description)*
- [x] Overlaps (S). Sibling nodes that list the same files are flagged at plan time. While they
      run, the files each worktree changes are compared every 10 s, and an overlap is an event
      *(2026-12-17: only nodes that may run side by side (neither needs the other) are
      compared. An `overlap` event has `when` set to `plan` or `running`, and each running
      overlap is told once. The master's `swarm_state` shows each live worker's files, and
      `accept_node` checks `accept_paths` against what the worktree changed)*
- [x] Messages, pause and stop (S). A message is kept and typed into the agent's terminal by its
      host. Pause and resume send `SIGSTOP` and `SIGCONT` to the agent's process group. Stop asks
      the agent to quit and keeps its worktree. A worker's question goes to the master
      *(2026-12-17: built in M53. A worker's messages also show in its `get_context`)*
- [x] The exit rules (S): what `complete_card`, `fail_card`, a silent exit and an exit code
      each lead to
      *(2026-12-17: `node::on_exit` from M51, now for workers too. `complete_card` leads to
      review, `fail_card` to failed, an exit with 0 and no report to failed with the last
      lines, any other exit to failed, and a lost run to open again, then blocked after three)*

**Done when:** several fake workers run at the same time on one goal, pass results down
edges, hit an overlap and a merge conflict that the master resolves, and the goal's branch ends
up holding every node's work. *(2026-12-17: done in `vyne-cli/tests/agent_host.rs`,
`workers_run_side_by_side_pass_results_down_and_the_goals_branch_holds_them_all`. Shell
workers run in their own worktrees. Two of them change the same file, which is an overlap at
plan time and while running, and then a conflict. The master retries the node with a note, the
fixer merges, and `task/auth` ends up holding every node's work. The test plays each worker's
board calls over IPC: a shell script cannot speak MCP)*

### M55 — Board graph 5: agent terminals and peek

**Bucket B, step 4.** Depends on M51 and M22.

- [x] A Vyne terminal backed by an agent host (M). Opening it attaches, replays the buffer and
      sends a resize so the agent redraws. Keys go to the host. Killing the buffer only detaches,
      and stopping the agent asks first. It works in the window and the terminal client
      *(2026-12-17: a terminal whose command is `@agent-run <run dir>` (`board_host::ATTACH`) is
      a second backend in `vyne-server/src/terminals.rs`. It speaks the host's socket instead of
      a PTY: what the host streams goes through a pipe to the same emulator thread, keys and
      replies are `Input`, a resize is `Resize`, and signals go through the host. Closing the
      buffer, or the editor, sends `Detach`. `C-c a g` (`agent-run-open`) lists the board's
      live runs (`#3 master auth`, `#4 worker #12 Login`) and opens or shows `*agent …*`. In
      it, `C-] k` runs `agent-run-stop`, which asks before sending `TERM`. Both clients draw it,
      since it is a terminal buffer like any other. M56's screens open it from a run)*
- [x] Peek (S): a headless emulator for each live run, in the engine's process, giving the last
      rows of the screen as text, for the board and for the master's `worker_output`
      *(2026-12-17: `vyne-server/src/peek.rs` attaches to a run's host the first time it is
      asked, without sending a size. It keeps a 120×40 emulator until the host hangs up. The
      engine gets it as `Engine::with_peek`, and `board.run_tail` (and so `worker_output`)
      answers with the screen's last rows and `screen: true`. It falls back to the raw tail
      where there is no engine host or nothing is drawn yet)*

**Done when:** the master's and every worker's terminal can be opened, typed to, left and
reopened across a restart of Vyne, and their last lines show without opening them.
*(2026-12-17: `terminals::tests::an_agents_terminal_replays_its_host_types_to_it_and_only_leaves_it`
covers attach, replay, typing, resize, stop and leave against a host's socket. In
`agent_host.rs`, `a_runs_screen_is_peeked_without_opening_it_across_a_restart` covers Peek
under the real server, typed to and read again after the server is killed and started
again, and M51's tests cover the host outliving Vyne. Not tried by hand in the window or
the terminal client)*

### M56 — Board graph 6: the board's screens in Scheme

**Bucket B, step 4.** Depends on M54, M55 and M50's last item, the UI toolkit, which is built
ahead of the rest of M50 for this. This replaces the GPUI screens of M39. Following the owner's
preference, the screens are Scheme over Rust functions, built with the toolkit's `ui-card`,
`ui-chip`, `ui-keycaps` and `ui-row-button`. Every element follows
[the design](docs/design/board-graph.md) and works from the keyboard, in the window and in the
terminal.

- [x] The layout of the graph in Rust, in `board-core` (M): layers by longest path, the order
      within a layer by barycentre, and the routes of the edges on a grid. It is tested, and
      Scheme only draws it. Done 2026-12-17: `board_core::layout` lays out by longest
      path with a dummy per crossed layer, orders by four barycentre sweeps, and draws text spans
      on a grid of box-drawing cells (solid from done nodes, dashed else), with each node's
      neighbours for `h l j k`
- [x] Rust functions in `vyne-script` (S): goals, a goal's graph and layout, the master's state
      and timeline, nodes, runs, peeks, messages, and the actions on them. Done 2026-12-17: one internal
      `%board-call` sends a hash to the engine's user tools (`board.` only, in a task) and gives
      back Scheme hashes and lists; the engine's new `board.goals`, `board.goal_view` (graph
      laid out, timeline with decisions, peeks), `board.new_goal`, `board.say`,
      `board.run_action`, `board.agents` and `board.orphan` serve the screens
- [x] New goal (S): title, description, context (files, the selection, links and notes), and the
      master agent; `C-c C-c` creates the goal and starts the master. Done 2026-12-17:
      `crates/vyne-script/src/board.scm`'s form takes `C-c f` (a file), `C-c s` (the region of
      the buffer it was opened from), `C-c l` and `C-c n`, `C-c p` for the master, and a choice to
      start the plan at once; `C-c C-c` opens the goal's buffer at once and `board.new_goal`
      makes it on a task. Polished 2026-12-17 to the canvas (`BoardNewTask.dc.html`): labels
      over the fields, a four-row description (`ui-field 'rows`), the choices boxed with their
      labels above (`ui-choice 'hide-label`), a warning notice by the buttons only when one
      applies, one side card for what happens next, the canvas's key row, and no Evil state;
      GUI checks `board-new-goal` and `board-new-goal-notice`. The goals and agents screens
      took the canvases' foot key rows, an empty state in place of an empty table, and a peek
      that fills the screen (GUI checks `board-goals` and `board-agents`)
- [x] A goal's base branch (S): the new goal's form chooses the branch the goal starts from.
      Done 2026-12-18: START FROM lists the project's local and remote-tracking branches
      (`board.branches`, `board_git::branches`), the default one chosen; the field shows the
      chosen one (a long name cut), and `C-c r` or `RET` on it asks in the minibuffer among all
      of them, the chosen one first (the owner's change, 2026-12-18: no ‹ › cycling). A
      folder that is no git repository says so instead. `board.new_goal` refuses a branch that
      is not there and keeps the one chosen as the deliverable's `base`; the master's
      `ensure_master` (through `ensure_goal_from`) cuts `task/<goal>` from it, and the goal's
      header shows `⎇ task/<goal> from <base>`. A goal without `base` starts from the default
      branch. The old deliverable worktrees (`ensure`, `commits`, `changes`, the commit
      watcher) still compare against the default branch: goals never use them
- [x] Paste in forms (S): a paste reaches the focused ui field, and a picture becomes context.
      Done 2026-12-18 (live report: "evil-paste-after did nothing: the buffer is read-only"):
      pasted text (Cmd-V, bracketed paste) and the paste commands (`C-y`, which a field takes
      even under Evil, `yank`, Evil's `p` run by name) go in at the field's caret, a one-row
      field joining the lines (`Surface::paste` in `vyne-core/src/ui.rs`); a picture pasted in
      the GUI with no text on the clipboard goes as `Request::Image`, is kept in
      `~/.vyne/pasted`, and runs the surface root's `'on-paste-image` command, which the
      new goal's form uses to add an `image` context item (tested in `vyne-script/tests/ui.rs`
      and `board.rs`, and `vyne-server/tests/clipboard.rs`; the GUI's clipboard read is not)
- [x] The Goal screen (L): the master panel with its timeline of what it knows and decides, the
      graph, and the swarm of workers with live peeks. It has the keys in
      [the plan](docs/board/graph-plan.md#keys), including `m` to message the master or a worker,
      and an outline view on `v`. Done 2026-12-17: the graph is drawn from the layout's spans,
      each node in its status's glyph and face and the one in focus selected; `h l j k` follow
      the layout's neighbours; `RET a b r p o SPC K P F e + = - A H R M g` as the plan lists, `K`
      asking first. The timeline is lines, not a list, so that `RET` stays the node's. The
      edges of the node in focus are not drawn in the accent: the spans do not say whose edge
      they are
- [x] Goals and Agents (S): the list of goals; runs and orphans, with attach, peek, message,
      pause, stop (which asks first), restart and adopt. Done 2026-12-17: tables whose rows a
      task refreshes every 5 s; `D` drops a goal after asking, `x` dismisses an ended run
      Fixed 2026-12-18: `D` refused any goal with nodes; it now says how many agents stop and
      nodes go, and `board.remove_deliverable` stops the goal's runs, removes its nodes (let go
      of the goal), context and messages in one transaction; branches and worktrees are kept
- [x] Worktrees left behind (S). Done 2026-12-19: a completed goal's master checkout is removed
      when its master's end is recorded, if it is clean, and made again if `R` starts another.
      `W` in the goals (`board-worktrees`) lists the leftovers of every project in
      `*board: worktrees*`: under `.vyne/worktrees`, with no live run, of a goal dropped or
      completed or a node done or removed, each with its branch and what it holds. `m`
      chooses, `a` chooses the clean ones, `x` removes after asking (`board.worktrees`,
      `board.remove_worktrees`, `board_git::remove_worktree`). Nothing is forced: one with
      uncommitted or new files, or with commits on no branch, is kept and named; branches are
      kept. Dropping a goal says how many worktrees it left and names `W`. The one worktree of
      a goal with no master (`deliv/<slug>`) is listed too
- [x] The board in the editor, in buffers (S), asked for by the owner on 2026-12-17. There is no
      Board window. `*board: goals*`, `*board: new goal*`, `*goal: NAME*` and `*board: agents*` open
      in the current window (`C-c b t`, `C-c b n`, `C-c b g`, `C-c b a`, or `M-x board-goals` and the
      like; with `C-u`, in another window) and can be split, switched to with `C-x b` and killed
      like any buffer. `vyne board` and `vyne://board` links open the buffer in the running
      editor's main window, starting it first if it is not running. There is no launcher entry of
      its own: the owner had it removed on 2026-12-17. Done 2026-12-17: the server keeps what a
      link asks for, with its goal's project found among the goals, and runs `board-open-link`
      in a session that has a window, or has the window process open a window that runs it;
      `vyne board` starts the window when none runs. The start screen's tile and `board` rows
      show the goals. Untried by hand, and on Linux
- [x] The keyboard always works (S), asked for by the owner on 2026-12-02 and again on
      2026-12-17. Every element can be reached and used from the keyboard at any time, with
      visible focus that is never lost, no modal dialogs, `C-g` always cancelling, and live
      updates that never take focus. The global keys stay available, and every key is shown as a
      keycap and listed by which-key. Done 2026-12-17: every key is bound in the screens' modes
      and shown as keycaps; refreshes come from tasks, whose commands the editor keeps from
      taking the window; stopping, dropping and killing ask in the minibuffer, where `C-g`
      cancels
- [x] A keyboard-only test of every screen (S), in the window and the terminal client, with no
      pointer events: make a goal, approve its plan, move through the graph, message the master
      and a worker, accept, send back, pause and stop. Done 2026-12-17:
      `crates/vyne-script/tests/board.rs` drives the editor, which both clients draw, by keys
      alone against an engine of its own (CI's board row runs it). Goals' buffers are
      `*NAME · goal*`, not `*goal: NAME*`, as a mode is matched by a buffer name's ending
- [x] The mode-line chip `● master + N workers · N need you`, and `C-c b m` to message the master
      of the goal you are in (S). With the tray gone (2026-12-17), this chip is where running
      agents are counted. Done 2026-12-17: the server's watcher reads the goals every 2 s into
      a count the `board` status segment draws; `C-c b m` asks for a goal outside one
- [x] Notifications (S), asked for by the owner on 2026-12-17: a desktop notification when the
      master or a worker needs you, for a question, a blocked node and a finished goal. Its
      action opens the goal's buffer through a `vyne://board/...` link. They replace the Needs
      You notifications that went with `board-ui`, follow a setting that turns them off, and
      never take focus. Done 2026-12-17: the same watcher tells of a goal with more waiting for
      you (a question, a blocked node or one to review) and of a goal done, not of what was
      there when it started; `M-x board-notifications` sets the board's `notify` setting.
      macOS only (`mac-notification-sys`, as before); other systems have the chip alone

**Done when:** the screens are built as designed, as buffers in the editor's own window and with
no window of their own, they pass the keyboard-only test in the window and the terminal, and the
owner has seen them. *(2026-12-17: built, and the keyboard-only test passes; waiting for the
owner to see them.)*

### M57 — Board graph 7: cut over

**Bucket B, step 4.** Depends on M56.

- [x] Delete the kanban (M): the `board-ui` crate, the Board window and `WindowKind::Board`, the
      Plan, Build and Test lanes, `Stage`, and card positions. The import review screen goes with
      them. *Partly done 2026-12-17, early, at the owner's word: `board-ui` (the window, its docked
      panels, the import review screen and Needs You notifications), `vyne-gui`'s `board`
      feature and `WindowKind::BoardDock` are gone. `vyne board`, `C-c v`, `board-open!`, the
      start screen's Board controls and `vyne://board` links say the window was removed;
      `board-dock!` and the `board-dock-*` commands keep their names (version 1 of the Scheme
      interface promises them) and say the same, and their `C-c b` keys are unbound for M56.
      Also removed the same day, at the owner's word: `board-tray` (the menu-bar icon; running
      agents are counted by M56's mode-line chip), the launcher entries (`vyne launchers`, the
      *Vyne Board* app on macOS and `vyne-board.desktop` on Linux; the `vyne://` scheme stays with
      the main app), `board-import` (imports do not become draft goals; import is dropped), and
      the old screens' engine commands: `board.move_card`, the `board.import_*` review commands
      with the orchestrator's grouping, and the Rules screen's `board.rules`, `board.add_rule`
      and the rest. Kept: the deliverable commands (`board.deliverables`,
      `board.set_deliverable`, `board.remove_deliverable`), which create, list and remove M52's
      goals; the routing of stored rules and `propose_rule`, whose suggestions wait for a rebuilt
      Rules screen; the store's import and rules tables (a schema change is a new migration).
      Left: `WindowKind::Board` (M56 points it at the buffers), `Stage` and card positions (the
      engine and store still use them: `Stage` is every card's lane and `place_card` keeps the
      order of a stage), and draft cards, which can be added but, with `board.move_card` gone,
      no longer promoted* Done 2026-12-17: `place_card`, the ordering the kanban's dragging used, is gone, and
      cards list in the order made (the store's `position` column stays: dropping it would need
      a migration for nothing). `WindowKind::Board` stays as what a link and `vyne board` carry,
      its `card` now `goal` (`vyne board --goal NAME`). `Stage` stays for the owner to decide:
      stored routing rules match on it, a finished Build card makes a Test card, and the old
      orchestrator's plans make Build cards, so removing it changes features that are kept. In
      a goal with a master it does nothing: `follow` makes no Test card there (checked), so no
      stray node appears in a graph. Whether to remove it with those features is a question
      for the owner*
- [x] Docs (S): rewrite [the spec](docs/board/CLAUDE.md), including its rule against a chat
      surface as the owner decides, and its Board window, which becomes buffers in the editor, [the wiring](docs/board/wiring.md),
      [the design](docs/design/board.md) and a site page for the Board *Done 2026-12-17: the
      spec describes goals, the master, workers, runs and the buffers; its chat rule now says
      what was built (one-line messages, the agent's own terminal, no conversation view),
      marked as waiting on the owner's question 1 in graph-plan.md (changed 2026-12-19, see M58). The wiring has an M57
      section; the design notes keep the old window as history and describe the buffers;
      [docs/site/board.md](docs/site/board.md) is rewritten for the screens*
- [x] Agents on remotes (M): `vyne agent-host` runs on the remote through `board-exec`, and the
      engine reaches its socket through the SSH tunnel *Done 2026-12-17, in part: a worker
      whose node's host is another machine starts there (`board_sync::Remotes`, given by the
      server's `remote_board::Agents`): the project readied in the Agents run on folder, the
      build installed, the engine's socket tunnelled for its tools, `vyne agent-host` run over
      `ssh`; the row keeps the host. Each beat looks at those runs over `ssh` (exit, host alive);
      reconciles between beats do not. Accepting a remote node is refused, as its work is not
      in a node branch here. One worker at a time per host and project, as they share the
      project's folder there. `M-x board-agents-run-on` sets the host and the folder (the
      settings had only the old window's Settings screen). Not done, as follow-ups: the host's own socket through a tunnel
      (peek, tail and opening the agent's terminal from here), a worktree per node there and
      bringing its branch back into `task/<goal>`, and the master on another machine. Tested
      with a stand-in for `ssh` and with the scripts run in a local shell; never against a
      real host*
- [x] Put `board` back into `vyne-cli`'s default features, if the owner agrees (S) *The owner
      agreed on 2026-12-17: done in M58*

**Done when:** the kanban is gone, the docs describe the master and the swarm, and the owner has
decided whether the board is turned on. *2026-12-17: built; waiting for the owner's word on
the default features (with the board built in, the board and start examples and the board's
tests pass), on `Stage`, and on bringing remote work back into a goal's branch.*

### M58 — Board graph 8: the owner's decisions and the follow-ups

**Bucket B, step 5.** Depends on M57. The owner answered M57's questions on 2026-12-17: the
board goes back on by default, `Stage` goes, remote nodes get worktrees and are fetched, and
there is no conversation panel (one-line messages and the agent's own terminal stay; changed
2026-12-19: a chat with the master, below).

- [x] Remove `Stage` (L): every goal gets a master; the routing rules' stage match and the old
      Build-to-Test flow go, with a migration for stored data (the owner is asked before any
      data is dropped) *Done 2026-12-17: `Stage`, `Card.stage`, `restage`/`Action::Restage`,
      the rules' `stage` matcher (stored rules that carry it still load), `follow_up` and the
      Build-to-Test follow-up cards, and the `cards.stage` column are gone. Migration 15 drops
      the column and rebuilds `cards_by_project`, and drops every card of no goal, as the
      owner chose: its events stay in the log, knowledge and import candidates keep their rows
      without the link, and its steps, questions, needs, assignments, attachments and runs go.
      Tried on a copy of the owner's store: version 11 to 15, its 4 cards gone, its 3,835
      events kept. A goal with no master shows as `waiting` in the goals list, and `R` there
      (or in the goal) starts its first master. Left: `board.add_card` with no deliverable and
      the old orchestrator's `board.approve_plan` still make cards of no goal; no screen or
      agent tool reaches them (since fixed, below). Outcome stats now group by node kind*
- [x] Remote nodes like local ones (M): a worktree and branch per node on the remote machine,
      fetched here, so a remote node is accepted and merged as a local one is *Done 2026-12-17:
      the goal's branch is pushed to the project's copy there (`board_git::push_goal`), the
      node's worktree made there on `task/<goal>-node-<id>`, its path kept as the run's
      worktree; accepting commits what it left there, fetches its branch
      (`board_git::fetch_node`), merges it as a local node, then removes the worktree there.
      Remote workers run side by side again. Tested with local copies and a local shell, never
      a real host; the fetch runs under the store's lock, as the merge does*
- [x] Remote checks (M): bounded and concurrent, off the beat's other work; a run whose host
      never answers times out, is marked lost and frees its slot; peek and open a remote agent
      *Done 2026-12-17: each remote run is asked on a thread of its own (`watch_remote`), never
      twice at once; one unheard from for 5 minutes (`REMOTE_SILENCE_MS`) is lost. Its host
      socket is forwarded here with `ssh -L` (`board_exec::Tunnel::bring`), so peek, `o`,
      messages and stop reach it as a run here. The goal view's runs now carry `dir`, which
      `o` and its peeks needed even for local runs. Tested with a stand-in ssh, never a real
      host; a forward lasts until its ssh or the server ends (since fixed: it ends with its run)*
- [x] Settings commands (S): the master agent and who accepts nodes *Done 2026-12-17:
      `M-x board-master-agent` (the `master_agent` setting, which the New goal form starts
      with) and `M-x board-who-accepts` (with the paths kept for "the master, but not
      some paths")*
- [x] Notifications on Linux (S)
      *2026-12-17: `notify-send` with an Open action, run on its own thread; a click runs this executable
      with the `vyne://` link; a missing `notify-send` is ignored. Not tried on a real Linux desktop,
      and not compiled for Linux (no Linux target here): CI's Linux job builds it.*
- [x] `vyne board` with no window open opens one window, never two (S) *(2026-12-17: the retry after starting a window could be forwarded to a window process as a request for a new window beside the one it opens itself; it now asks for the board in an open window only, which the server refuses until one shows it. Not tried by hand: tests use a stand-in window.)*
- [x] Peek follows the size of the window it is shown in, not a fixed 120×40 (S) — _2026-12-17: the peek's screen and the agent's terminal follow the window of the screen that asks (`board.goal_view`, `board.agents`, `board.run_tail` take optional `cols`/`rows`); 120×40 only when none is given. A peek and the agent's terminal open in another window took turns at its size (since fixed: the terminal owns it while open)._
- [x] `board` back in `vyne-cli`'s default features (S), and whatever breaks with it on fixed
      *Done 2026-12-17: `default = ["gui", "board"]`; vyne-cli's engine, agent_host, remote and
      board tests pass with it; the start-screen GUI scenario moves one more button, past the
      Open Board tile (not run here: it opens a real window). CI's clients job now runs the
      board's CLI tests too*
- [x] The three leftovers (S), at the owner's word *Done 2026-12-17:*
      - *No card outside a goal: `board.approve_plan` (the old orchestrator's, which nothing of
        the master or workers used) is gone with its tests, and `board.add_card` refuses a
        card that names no goal, and makes the goal it names when it is not there, waiting for
        its master. The tests' cards name one; the `/w` stand-in registry has a repository as
        its root, as a goal's card gets a worktree there.*
      - *A remote run's socket forward ends with the run: reconcile tells `Remotes::let_go` of
        each remote run it finds ended (exited, lost, failed or killed), which drops the
        tunnel (killing its ssh) and its folder; one still being made is dropped once made.*
      - *The agent's size has one owner: its own terminal while one is open
        (`peek::Owner`, held by the attached terminal), which tells the host its size; a peek
        then takes that size without asking for its own. With none open, the peek owns it.*
- [x] A proposed plan can be read before it is approved (S) *Done 2026-12-18:
      `board.goal_view` lays out the proposal's items as a graph while the plan waits and the
      goal has no nodes (item N is id -N, needs from `after`), under a PROPOSED title in the
      pending style; `RET` shows an item, `v` the outline, `b` asks again, and node keys refuse
      an item. GUI scenario `board-goal-proposed`.*
- [x] The goal's graph looks like a graph in the window (S) *Done 2026-12-18: the window paints
      it on a `canvas`: a rounded card per node (status glyph and title, then its second
      line), layers left to right under `LAYER n`, each edge one curve through the slots it
      crosses (the engine's `layout.paths` and `layout.slots`), solid `subtle` from a done node,
      dashed while it waits, `accent` at the node in focus, whose card is selected. A proposed
      plan's items are all pending, so all dashed. The terminal and the `v` outline keep the
      text lines: a canvas's new `'otherwise` is sent in its place to a client that does not
      paint shapes (the window declares canvas 2), and it is what reads out. New canvas items
      `canvas-box` and `canvas-dashed` and the option `'grid` (no stretching), drawn as outlines
      and lines in a terminal. Over about 500 items the window gets the lines too. GUI scenarios
      `board-goal-proposed` and `board-goal-graph`. Not drawn: the dashed border of a node the
      master added, as the view does not say which those are*
- [x] The goal screen and the board's screens fit their window (S) *Done 2026-12-18: the
      goal screen is measured from the window that shows it and shares its rows out: the
      master panel and the graph take what the header, the swarm and the keys leave. The
      timeline shows what fits, says how many are newer and older, and scrolls with `TAB j k`.
      Its rows are cut to one line with …; `t` (or `RET` with the keys on it) shows the whole
      timeline in full, so a long master decision never takes the graph's room.
      Cards take the panel's share for a layer (20 to 44 columns, the text graph's nodes 16 to
      40, `board.goal_view`'s new `node_width`), and a long title wraps to two lines. A graph
      wider or taller than its panel scrolls to keep the node in focus in view, and the panel's
      title says what is left, right, above or below. The legend is a line under it, and the
      node in focus is written out whole beneath. A short window gets one line for the swarm
      and one row of keys. In every surface a column no longer places what is inside it past
      its own height, so a card cut short keeps its border. The window ends a line too long
      for its box with an ellipsis, as the terminal does, and the keys at the foot of a buffer
      do too. `*board: node*` and `*board: peek*` wrap. GUI scenarios `board-goal-long`,
      `board-goal-long-narrow`, `board-node-wrap`, `board-goals-long-narrow` and
      `tui-board-goal-long`*
- [x] Two bugs the owner hit on a real goal (S) *Done 2026-12-18: `r` on a node whose worker
      is still there (it asked, then sat idle with its run running) left the node queued for
      ever, as the dispatcher starts no node with a live run. The user's `r`, the master's
      `retry_node` and the agents screen's restart now stop that run through its host, as `K`
      does (worktree kept; a running node fails first), then ready the node: no y/n prompt, as
      the old run is only stopped and `K` asks nothing either. A `Stop` hook now holds over
      later output (Claude Code repaints while it waits), so an idle agent reads *quiet*, not
      working. Accepting a node stops its worker if it is still there: Claude Code waits after
      `complete_card`, and a live run holds one of *Agents at once*. A node the master removes (`revise_graph`, cancel) is `removed`, not `failed`:
      it holds nothing up, the goal's status, the goals list and the header leave it out (the
      header says `n removed`), and the graph does not draw it; the timeline keeps it. Store
      migration 16 turns the nodes removed before into `removed`. Not done: a "replaced by #n"
      note, as `revise_graph` does not pair removed nodes with added ones*
- [x] What a live test of the board turned up (S) *Done 2026-12-18, the two branches above run
      together in a real window with Claude Code agents: `C-c b n` on a form left open starts at
      its title (`ui-focus!` now takes a field's `'key`) and keeps the form's project when pressed
      in the form. An agent whose screen ends at a dialog, as Claude Code's trust and permission
      prompts do (no hook says so), reads *needs you* and counts with what needs you, on its goal,
      in the goals list and in the mode line. A plan sent back is typed in to its waiting master
      with the note; a node sent back has its
      waiting worker stopped, so a new one starts with the note (the dispatcher starts no node
      with a live run, so it stayed ready for ever); a node the master removes has its worker
      stopped, as an accepted one's is. The timeline says every event in words; the goals list
      counts work nodes done, not the plan. A timer runs as the session showing its surface that
      last had a key, not the first: a closed client's session stays, and the goal screen was laid
      out for its old window. A short window keeps the goal screen's keys one line, leaves out the
      gaps and the graph's legend.*
- [x] The goal screen at 640 by 480 (S) *Done 2026-12-18: the window showed "▾ 2 more below"
      under the panels; the master's card needs 8 rows, which a 14-row window has only without
      the gaps between the screen's parts. A short window now leaves them out with the graph's
      legend, and a test lays the screen out as a client does at 80 by 14 and other small sizes.
      The board's counts say 1 node, 1 worker, 1 goal, 1 master.*
- [x] The goal screen says what needs you (S) *Done 2026-12-18: the header named only the
      goal's status, so a node in review (◆ #10) went unseen with the focus on #11. The header
      now names the first thing that needs you after the chip, with its keys: a node to review
      (a, b), a question (m, RET), an agent at a dialog (o, SPC), a blocked or failed node
      (RET, r), the master past its restarts (R); `+N more` and `n` go to the next. A proposed
      plan keeps its banner with A and b, and counts in the panel. Its words are cut to what
      the row leaves; RET shows the node whole, with the questions it asks. Opening a goal (RET
      in the goals list too) and `g` put the focus on what needs you when the focused node
      needs nothing; the beat never moves it. A failed node counts as needing you in the goals
      list and the mode line, as on the screen. A worker's `files:` listed the project's own
      changes when its node's folder was left without its worktree (git answered for the
      project's checkout): such a folder now lists the planned files.*
- [x] A worker's question is answered from the goal screen (S) *Done 2026-12-18: a worker's
      `ask_user` showed in what needs you, but no screen could answer it since the old board
      went, so the worker waited for ever. `y` answers the question of the node in focus, else
      the first asked, with the question in the prompt (RET on the node shows it whole, with
      `y`): `board.answer_node` closes it, runs the node on, and sends the worker `Answer:
      ...`, as the master's `answer_worker` does, which closes the question too; either way the
      worker's `complete_card` is accepted. Not done: a completing read of the lettered options
      a question offers (free text answers them).*
- [x] What the agents are doing, and panels you can hide (S) *Done 2026-12-18: the master's
      timeline reads as a log: a worker's step is `agent: what it did` (✖ when it failed),
      each row is `age #node words`, and the top entry is marked when the timeline has the
      keys (RET goes to its node). The swarm's cards are replaced by **AGENTS**, one row per
      agent (the master first, then the workers, newest first): its state, `#node` and title,
      kind and model, its latest step (else the last line of its screen) and how long ago. With
      the keys (`TAB`), `j k` choose an agent and focus its node, `RET` goes to it, `o` opens
      its terminal and `m` messages it. It takes up to 6 rows, scrolls, and is one line in a
      short window, which keeps the graph. `T t`, `T g` and `T a` hide or show the timeline,
      the graph and the agents; the keys show each one's state, the rest take the room, and
      with all hidden the screen says which keys bring them back. The choice is the engine
      setting `goal_panels` (a comma list of `timeline`, `graph`, `agents`). RET on a row goes
      to the node in the graph, or to `*board: node*` when the graph is hidden; so does a
      click on an agent's row or a timeline step, in the window. A button's new `'click-only`
      option runs on a click and never takes the keyboard, so the mode keeps RET, TAB and
      `j k`. Not done: clicks in the terminal, which sends a surface no mouse*
- [x] A chat with the goal's master on the goal screen (M) *Done 2026-12-19, at the owner's word,
      which replaces "no conversation panel" above: one chat per goal, beside or under the
      agents, or large in `*NAME · chat*` (`c`). It has the master's words, the user's messages,
      the major actions and a summary, not every message or tool; `i` types and RET sends to the
      master. It follows its end, or stays where it is read and says when there is newer text
      (`G`). The words come from the transcript of Claude Code or Codex, a finished message at a
      time (`board.goal_chat`, `board-sync/src/chat.rs`). The engine chooses a Claude Code
      master's session as it starts it, so no hook is needed; Codex's is known only from Vyne's
      hooks. Without the words it says why, and has the master's steps, status and screen. A surface can now take the wheel (the root's `wheel`), and a field of one
      row leaves the page keys to the mode. Not done: a master on another machine, and Codex
      was not tried live*
- [x] `D` removes a node, and `?` shows every key of a board screen as a menu (S) *Done 2026-12-19,
      at the owner's word. `D` asks first, naming the node, whether its worker is stopped and what
      can then start; its branch and worktree are kept; a done node and the goal's plan are refused.
      `?` is a transient menu on the goal, the goals, the agents and the large chat, made for what is
      in focus, with what cannot act muted and why (`menu-unavailable`). The goal's foot has one line
      of keys, and the panels its other rows. A menu taller than its window scrolls with the chosen
      row, in the window and the terminal. `H` lets a held master go again: the screen never
      saw that it was held. `SPC` peeks in the agents list, where the table took the key, and
      `RET` and `SPC` act on a list just opened, whose first row is now chosen. Every board
      command is in docs/site/keys.md, and the prefixes `T` and `C-c t` have names*
- [x] The master accepts a finished node unless it is marked for the user's review (S) *Done
      2026-12-19, at the owner's word. `w` marks the node in focus (a proposed one too) or takes the
      mark off, `W` every node of the goal, `C-c w` in the New goal form all it will have, and `e`
      asks for it after the title. The master may mark, is told to mark the node before any step
      that leaves the machine or cannot be undone, and can neither take a mark off nor get round one.
      An explicit *Who accepts nodes* still holds; only its unset default is now the master. A node
      that waits for the master is not "needs you", unless the master is held, paused or gone, and a
      master at its prompt is told of it. Goals made before go on waiting for the user (migration 18
      marks their unfinished nodes and those to come; `W` ends it)*
- [x] Claude Code's Remote Control of a goal's master (M) *Done 2026-12-19, at the owner's word.
      `C c` turns it on under the goal's name, or opens the panel that turns it off; `C y`, `C o` and
      `C s` copy, open and show the link, which is on the goal's screen alone. `M-x
      board-remote-control` starts every new master with it; off by default. Kept over a resume and
      `R`. Tried with a stand-in for `claude` only: the owner has yet to try it with their account*
- [x] OpenCode as a goal's master, and as a worker on this machine (S) *Done 2026-12-19, at the
      owner's word. The board's tools come in its environment, its prompt by `--prompt`, and nothing is
      typed at its permission prompt or its questions. Tried with OpenCode 1.19.6 on a stand-in model*
- [x] OpenCode on a par with Claude Code as an agent of the board (L) *Done 2026-12-19, asked for by
      the owner. Its master's words are in the chat, a master started again goes on with its session,
      and whether it works or waits comes from its own server, on 127.0.0.1 behind a password of the
      run. A configuration the user set is merged, workers run on other machines, and cards outside goals
      start it too. Missing: steps of sessions the user starts, which need a plugin
      ([the table](docs/site/board.md#opencode-beside-claude-code), [how and
      why](docs/board/wiring.md#hooks-and-tools-of-one-run)). Tried with OpenCode 1.19.6 on a
      stand-in model; OpenCode 2 is started without live state, and was not tried*
- [x] Agents run the hooks and tools of the build that starts them (M) *Done 2026-12-19, asked
      for by the owner: hooks came only from `vyne integrations install`, so a branch's build ran
      the installed app's. Claude Code agents are now started with `--settings` holding the
      installer's hooks, with the engine's own binary and socket, and nothing else; a master
      started again gets this engine's. The user's installed hooks fire too and are not counted
      for such a run ([how](docs/board/wiring.md#hooks-and-tools-of-one-run)). An agent on another
      machine uses the `vyne` there, over the forwarded socket. Not done: Codex, which stops to
      ask that each new hook be trusted. [A second
      instance](docs/site/running.md#a-second-instance) says how to run a build beside the
      installed app.*
- [x] A conflict and an overlap have their own words and mark in the goal's timeline (S) *Done
      2026-12-20: the timeline looked for `node.conflict` and `node.overlap`, which the engine never
      logged; it logs `conflict` and `overlap`, so the events kept in older boards read right too.*
- [x] `vyne --help` says what the program does (S) *Done 2026-12-20: the Board is in the default
      build, the menu-bar icon is gone, and `call`, `mcp --editor`, `integrations --editor` and
      `--list-fonts` are described. A test holds it to the subcommands and options that are read.*
- [x] A Codex agent on this machine is bound to its run (S) *Done 2026-12-20: Codex gives an MCP
      server only the variables it is told of, and a local master or worker was told of none
      (seen with Codex 0.160.0). `codex_server` in `board-integrations` is the one place that
      names them, for runs here and on other machines.*
- [x] A slow read of the board no longer shows old content over new (S) *Done 2026-12-20: an answer
      asked for before one already shown is dropped, on every board screen; a failure is still said.
      Words the chat could not take, as it had read past their start, are read again at once.*

**Done when:** the board is on by default, no `Stage` is left, remote nodes are accepted like
local ones, and every follow-up M57 listed is done.

### M23 — Remote files over SSH

**Goal:** open, edit and save files on other machines by name, such as
`/ssh:user@host:/path`, covering what Emacs TRAMP does.

**Plan:** the Vyne server stays on the user's machine. Rust helpers run the system's
OpenSSH and read and write over it, so that nothing has to be installed on the other
machine. Opening and saving go through one Rust file interface from M1, so that remote
names can be added without changing their callers. Whether a server running on the other
machine, as in VS Code's remote development, is also wanted is not decided.

**Risk:** a slow or dead connection can stall whatever waits on it; a broken save can
destroy a file; credentials must not leak; some features expect a local filesystem.

- [x] Remote file names, parsed in one place and accepted wherever a file name is:
      opening, saving, completion, recent files and the directory editor (done:
      [`/ssh:user@host#port:/path`](docs/site/remote.md), also `/tailscale:`;
      `vyne_core::remote`)
- [x] Connect with the system's OpenSSH, so the user's configuration, keys, agent and
      jump hosts apply; share one connection per host; ask for passwords and unknown
      host keys in the minibuffer; store no passwords and never weaken host key checks
      (done: through the version control askpass; `ssh` was seen to ask about an unknown
      host through such a program, but the editor's prompt has not been tried by hand
      against a host that asks)
- [x] All remote work runs on workers with timeouts and cancellation (done: threads of
      their own in the server; a command not on a task never logs in and waits at most
      2 s over a connection already there)
- [x] Safe saving: replace atomically, keep permissions and ownership, notice changes
      made on the other machine, and keep the buffer when the connection drops
- [x] Directory editor (M3) on remote directories (done: within one machine)
- [x] From a remote buffer, processes and compilation (M7), search (M17), version
      control (M9) and the terminal (M22) run on that machine (done: Git only, and
      what reads a repository's own files, such as merge and rebase state, does not
      work there; the remote terminal has no automatic test)
- [x] Other methods, such as `sudo` and containers, can be added by Scheme packages
      (done: `add-remote-method!`)
- [x] Autosave copies of remote files stay private on the local machine
- [x] Names and contents from the other machine are untrusted: they cannot run
      anything locally (done: no language servers, `.editorconfig` or local Git for
      them; paths printed there stay there)
- [x] Read GitHub and GitLab repositories without cloning (asked for by the owner on
      2026-12-05) (done: `/github:owner/repo:/path`, `/gitlab:group/project:/path`,
      read-only, through `gh api` and `glab api`, no shell)
- [x] The file prompt completes names (asked for by the owner on 2026-12-05) (done: ssh
      config hosts, tailnet machines, the `gh` login and an owner's or group's
      repositories; user names and added methods are typed by hand)
- [x] Quick connections and hosts kept by name (asked for by the owner on 2026-12-16)
      (done: `ssh:user@host[:port]` and `remote:NAME` after `M-x`, in `C-x C-f`, the
      project switcher and `M-x remote-connect`; a login refused for want of a key asks
      for the key file and keeps its path, with the port, in `remote-hosts.json`; `M-x
      remote-hosts-edit` adds, changes and removes named hosts over ssh or `tailscale ssh`;
      not tried against a real host, as there is no sshd here)
- [x] A workspace for each machine and each project chosen, and agents that run on the
      machine a project is on (asked for by the owner on 2026-12-16) (done: connecting
      goes to the machine's workspace, named after the host kept or `user@host`;
      `C-x p p` runs what is chosen in the project's workspace, as `C-x t P` does; in
      a project on another machine a terminal agent runs there through Vyne's own
      connection, with its port and key file, and an ACP agent is refused with a note)

**Done when:** a file behind a jump host can be edited and saved; losing the network
during a save damages no file and loses no text; an unreachable host never delays
typing.

### M10 — External commands and AI agents

**Goal:** let outside programs and agents drive the server safely.

The owner put this late in the order on 2026-12-01, as it matters less than the
milestones before it.

**Risk:** running commands or Scheme amounts to shell access. Permissions limit
cooperating clients; they are not a sandbox against other processes run by the same
operating system user.

- [x] Documented command API over the protocol, with discovery and typed arguments
      (done 2026-12-05: [Other programs](docs/site/outside.md))
- [x] `vyne-cli` evaluation and command invocation for outside callers (done
      2026-12-05: `vyne call`)
- [x] Per-client permissions: read, edit, run processes, evaluate Scheme (done
      2026-12-05: granted in the editor)
- [x] Authentication, audit log, rate limits (done 2026-12-05)
- [x] Agent edits are attributed, reviewable and undoable as a unit (done 2026-12-05:
      left unsaved for review; `undo-outside-edits`)
- [x] Optional MCP adapter (done 2026-12-05: `vyne mcp --editor`)
- [x] Vyne sets up the outside agents on the machine, writing the adapter's entry into
      their configurations, with a way to see, redo and remove it (asked for on
      2026-12-05) (done 2026-12-05: [`vyne integrations install --editor`](docs/site/outside.md#setting-up-agents),
      run by you; tried in a temporary home directory, not against the agents
      themselves; not Goose or Aider, which has no MCP)
- [x] A way for AI agents to find every feature of the editor, to configure it and build
      packages for it (asked for by the owner on 2026-11-29) (done: [`vyne api` and its
      guide](docs/site/agents.md) list the functions, commands, settings, faces, modes
      and hooks Vyne comes with, with examples and what functions return, as text or
      JSON; not what the user or a package defines)

Until M10 the socket supports only Vyne's own clients. From M10, outside callers
default to read-only.

**Done when:** an external process can edit a buffer while the user types in it,
without lost edits, and cannot exceed its granted permissions through the API.

### M26 — Feature packages

**Goal:** build the features that need no part of the editor to themselves as Steel
packages, installed with M8's package manager. The owner decided on 2026-11-29 that Org is
a package rather than built in, and that every feature which can be a package is done
last, here, after all the other milestones. Evil is the exception: it is built earlier,
as [M29](#m29--evil-keybindings) (decided by the owner on 2026-11-30).

**What belongs here (proposed, apart from Org):** a feature that can be written in Scheme
over the public API, with nothing of its own in the protocol or the clients, and that no
other milestone depends on. The parts below keep the numbers they had as milestones.
Tree-sitter, LSP, the directory editor, projects, search and replace, the terminal and the
browser stay built in, because they need native code or other milestones depend on them.

**Rule:** a package uses only the public Scheme API. What one lacks is added to the
editor as a general helper, available to every package.

**Risk:** these are the first large users of the package API, the plugin interface and the
process API, and will find what those lack.

- [ ] Each part is installed, updated and removed as a package, and the editor works
      without it
- [x] Each part documents the API it uses and the API version it needs (done
      2026-12-05 for the packages there are, browse-url, Evil, search and vc:
      [`api` in the manifest and `api-used.txt`](docs/site/packages.md#what-vynes-packages-use),
      kept by a test which holds parts packaged later to the same)

Suggested order: M6, M15, M9, M21 (which follows M9), M16, M11. Org's folding and
editing of outlines needs M4 and M7, as before.

- [x] Markdown drawn as it reads while it is edited, as Obsidian does: headings at
      their sizes with the `#` hidden, lists with bullets and numbers, check boxes,
      bold, italic, code and links drawn as such with their marks hidden except on the
      line being edited, block quotes and code blocks set apart, and tables laid out in
      columns with borders (asked for by the owner on 2026-12-06; built the same day
      as [decision 0033](docs/decisions/0033-markdown-live.md): a new display
      primitive, concealed ranges of lines drawn as other text or none, which `vyne-core`
      works out from both of Markdown's syntax trees once for each version of the text,
      the server sends in `TextWindow.conceals` leaving out the lines that hold a cursor
      or a selection and any table or code block that does, and the shared client layout
      draws with places in them mapped to their edges; wrapping measures lines as drawn,
      with wrapping on and with folds; the setting `markdown-live`, the command
      `markdown-live-toggle` and the faces `markdown-live-*` are Scheme's;
      [Markdown as it reads](docs/site/syntax.md#markdown-as-it-reads))
- [x] Notes: a knowledge base of Markdown files linked to one another, as Org-roam and
      Obsidian do: links written `[[Note]]`, `[[Note|alias]]` and `[[Note#Heading]]`, so
      that the folder is also an Obsidian vault; completion of note names while a link
      is typed; following a link, and making the note it names if there is none; a
      note's backlinks, the notes that link to it, in a panel beside it; finding a note
      by title, alias or text; links drawn as their names by live Markdown (asked for
      by the owner on 2026-12-06; built the same day as
      [decision 0034](docs/decisions/0034-markdown-notes.md): `notes-find`,
      `notes-insert-link` (also by typing `[[`), `notes-follow` (`C-c C-o`, and `RET` on
      a link, which also follows `[text](file.md)`), `notes-backlinks`, a panel at the
      right laid out as the explorer is, which follows the note shown, `notes-search`
      and `notes-rebuild-index`, in `notes.scm` over `vyne-core`'s `notes` module;
      live Markdown draws links as the words they show, in `markdown-live-link-missing`
      when no note has the name; and tables, which now honour the colons' alignment,
      have a bold header row, a box above and below drawn as rows of their own, and stay
      drawn while a cell is edited, measured with that cell as written, so the
      borders stay aligned, and are raw only on the delimiter row;
      [Notes](docs/site/notes.md))
- [x] The notes are kept in one folder that a setting, `notes-directory`, points at,
      plain files that can be committed to Git or any VCS and carried to another
      machine; the index of titles, links and backlinks is kept outside the folder, in
      Vyne's own cache, never committed, built again from the files when there is none
      (on a new machine) and kept current as files change, by Vyne or outside it such
      as by a `git pull` (asked for by the owner on 2026-12-06; built the same day: the
      index is JSON in the state directory by a hash of the folder's path, brought up to
      date by comparing each file's time and size and reading again only what changed,
      before notes commands answer and when a note is saved, and while Vyne runs by a watcher, and built
      from nothing when it is missing or spoiled, as on a new machine;
      [Notes](docs/site/notes.md#on-a-new-machine))
- [x] Deadlines on headings, as Org's agenda has them: a heading of a note may carry a
      `TODO` or `DONE` keyword and a `DEADLINE: <2026-12-10 Thu>` or
      `SCHEDULED: <…>` line under it, which Obsidian shows as plain text; the agenda
      of [M11](#m11--org-features)'s second phase lists the dated headings of the notes
      as well as of Org files, from the same index, laid out as the Agenda design
      canvas shows (asked for by the owner on 2026-12-06; built the same day: states, tags
      and `SCHEDULED:`/`DEADLINE:` lines read from Markdown and Org files by one parser, the
      agenda on `C-c n a` with the outline of the item's file beside it, and `C-c C-t`,
      `C-c C-s` and `C-c C-d` in notes and Org files; [Agenda and
      deadlines](docs/site/agenda.md), [0035](docs/decisions/0035-agenda.md))
- [x] The prompt for a deadline reads dates as Org's does (asked for by the owner on
      2026-12-12; built the same day: `6pm monday`, `06:00 21/12`, `12/12`, `tomorrow noon`,
      `in 2 weeks`, `21 dec 9-10:30am`, in any order, with the date it reads shown as you
      type; [Typing a date](docs/site/agenda.md#typing-a-date))

#### M6 — Evil and Helix keybindings

**Goal:** add Helix editing, so that users choose among Emacs, Evil and Helix. Evil is
built earlier, in [M29](#m29--evil-keybindings) (decided by the owner on 2026-11-30);
the presets and the mode-specific bindings below are finished here, once there is
Helix's too.

**Risk:** Evil and Helix have large behaviour surfaces and opposite selection
models. Publish the supported subset.

- [ ] Selectable presets: Emacs, Evil, Helix
- [ ] Helix: selection-first editing, multiple cursors, tree-sitter selections
- [ ] Mode-specific bindings for each preset

**Done when:** presets switch at runtime and each passes a scripted editing suite.
This part adds Helix bindings for every mode there is by then, and parts after it ship
them too. Until it, milestones bind Emacs's keys, and from M29 Evil's, which grow in
every one.

#### M15 — Linting and formatting

**Goal:** check and format code with a language server or external tools, with
working defaults per language.

**Risk:** a formatter can rewrite a buffer the user is still editing, and running
tools configured by a project can execute that project's code.

- [x] Formatter and linter registry in Scheme, with default configs for common
      languages, overridable and extendable (done 2026-12-05: `define-formatter!` and
      `define-linter!`)
- [x] Format a buffer or selection, on demand or on save, using LSP or an external
      tool, with several tools chained in order (done 2026-12-05)
- [x] Apply results as minimal edits that keep selections and undo as one step;
      reject or rebase results computed from an old version (done 2026-12-05: line
      edits in one transaction, an old result dropped)
- [x] Run linters on workers on save, on idle or on demand (done 2026-12-05; idle
      linting is off by default and gives each tool one second)
- [x] One diagnostics list for LSP and linters, showing each source, with
      navigation and quick fixes where the tool offers them (done 2026-12-05: `C-c !`,
      over the open files; `lint-fix` for linters that mend. Since 2026-12-12 the files a
      server reports that are not open are listed too, marked once opened, and the open
      list follows changes, through `diagnostics-changed-hook`)
- [x] Respect project configuration files, including EditorConfig (started 2026-11-30:
      how a file is indented is read from its .editorconfig files; since 2026-12-03 the
      final newline and trailing spaces too, on saving; done 2026-12-05: `end_of_line`
      and `charset`, [for new files and on saving](docs/site/syntax.md#editorconfig);
      other tools' files, such as a formatter's, are read by those tools themselves)
- [x] Ask before running tools from a project the user has not trusted (done
      2026-12-05: formatters and linters, with `trust-project-tools`; and a project's debug
      launch files, with their build command, program and arguments, are [asked about once for each
      project](docs/site/debugging.md#trusting-a-project), revocable with
      project-revoke-trust. Apart from those tools, that is the one way a project's files name
      something to run: `.vyne-settings` cannot, tested, and Vyne reads no tasks, compile commands
      or servers from a project. [Not asked
      about](docs/site/projects.md#running-what-a-project-configures), being the user's
      own: typed command lines, declared language servers and adapters, which may run a
      project's code, and Git's and Jujutsu's hooks)

**Done when:** Rust and at least two other languages lint and format from default
configs; a slow or hung tool never blocks typing or saving; a result from an old
version never overwrites newer edits.

#### M9 — Git and JJ

**Goal:** Magit-like version control with readable diffs. Basic features such as change
indicators are not part of this: they are [M27](#m27--basic-git), built in and earlier.

**Risk:** very large scope; parsing command output can break across tool versions,
and partial staging can corrupt the index if patches are wrong.

- [x] Shared VCS interface that still exposes what differs between the two (done 2026-12-04:
      one `vc` package; colocated repositories open as JJ and Git-only keys say they do not
      apply, J1/J2 1ccb466)
- [x] Status buffer, log, diff views with syntax and word-level highlighting (done 2026-12-04:
      G1, G5, G6 381befe, D1; leftovers 388b35b, d69ebe8)
- [x] Git: stage and unstage by file, hunk and line (done 2026-12-04: G2, G3; new and deleted
      files by hunk and line 388b35b)
- [x] JJ: describe, new, split, squash (done 2026-12-04: J2 1ccb466, split -i and squash -i J3
      8686824, rebase 388b35b)
- [x] Commit, branch or bookmark, checkout, worktrees or workspaces (done 2026-12-04: G4, G7
      984e9b0, bookmarks and workspaces 1ccb466, leftovers 388b35b; the worktree for a pull
      request waits for R5)
- [x] Push, pull, fetch, rebase (done 2026-12-04: G8 18ec376 and f427a4e, `vyne askpass` and JJ
      rebase 388b35b, rebase todo leftovers d69ebe8)
- [x] Git and JJ actions and their options offered through transient menus (M2) (done
      2026-12-04: every G and J item's menu)
- [x] Merge editor for conflicts: base, both sides and the editable result shown
      together with word-level differences; take either side, both or neither for
      each conflict or the whole file; move between conflicts; undo; mark resolved
      and continue the merge or rebase (done 2026-12-04: G9 67621d0)
- [x] Merge editor handles conflicts that are not plain text edits (renamed, deleted,
      binary files), shows JJ conflicts, and can be started as Git's merge tool (done
      2026-12-04: G10 817bd87, J3 8686824)
- [x] Nothing is written as resolved without being asked for, and conflict markers
      left in a result are reported first (done 2026-12-04: G9 67621d0)

The owner's design shows the merge editor (section 1.10): check these items against that
screen before building it.

Suggested order: Git status, diff, stage and commit; then the rest of Git and the
merge editor; then JJ.

Build order ([the plan](docs/m9-git-plan.md), agreed by the owner on 2026-12-03 with its
five decisions: status, log and diff are text buffers, M20 for the graph, toolbar and
tables; commands that change things run real Git, asking once per repository before its
hooks run; Magit's keys, motion state under Evil; colocated repositories open as JJ, read
with `--ignore-working-copy`, and get M27's change marks; the design's M9 screens are
wanted before G4). A bundled package, `vc`; one commit each:

- [x] G1 Status, read only: `vcs.rs` parses porcelain v2 status and unified diffs;
      `vc-status` (`C-x g`) with foldable sections, hunks inline, visit, refresh (done
      2026-12-03: [the status buffer](docs/site/vc.md), `vc-root`, `vc-git-status`,
      `vc-git-file-hunks`; checked by parser tests and a test against a real repository,
      not seen in a window. Leftovers done 2026-12-04: the status, the recent commits, the
      counts and the hunks of every open file are read together on a task (`C-x g` and `g` show
      the buffer at once, `vc-status-read` draws what the task read); hunks already had
      `diff.rs`'s syntax and word colours (D1); a staged rename shows its own edits (`vc-git-renamed-hunks`,
      `-M`; a plain move has none, and its hunks are shown, not staged apart); untracked files expand
      (one hunk, all added) and unmerged files expand (a hunk for each conflict, ours removed and theirs
      added); a JJ repository opens as JJ (J1))
- [x] G2 Stage and unstage by file and hunk; discard, after asking (done 2026-12-03: `s`,
      `u`, `S`, `U` and `k` in [the status buffer](docs/site/vc.md); a hunk's patch is
      built in Rust, checked with `git apply --check` and refused if the diff no longer
      holds it; checked by tests against a real repository, CRLF and a missing final
      newline staged byte for byte as `git add` would, not seen in a window. Leftovers done
      2026-12-04: a new file is staged by hunk and by lines (an untracked one is first made known
      with `git add -N`; unstaging all of its lines takes it out of the index); a deleted file's lines
      are staged too, and the last ones stage the deletion; a staged deletion's hunk is not unstaged
      and a deleted file's hunk not discarded, as neither side has its lines: use the file's row
      (impossible by hunk); `k` discards a staged section, its new files going to the Trash; an
      untracked file goes to the system's Trash after one question (`~/.Trash` on macOS, the freedesktop
      trash elsewhere, `vc-trash` to choose), and where no Trash can be used (another disk, or the
      program may not read it) the two questions and a permanent delete stay)
- [x] G3 Stage and unstage by line (done 2026-12-03: with the region in one hunk, `s`,
      `u` and `k` act on the changed lines it touches; the hunk is rebuilt and recounted
      in Rust and checked as in G2; checked by tests against a real repository, CRLF and
      a missing final newline among them, not seen in a window. Leftover done 2026-12-04: a
      line without a final break that would become context before a chosen line stages the change
      that gives it its break along with it, as the chosen line needs it, and is no longer refused)
- [x] G4 Commit, with its transient menu and message buffer (done 2026-12-03, from the
      canvas's screens as the owner chose: `c` opens the Commit menu (`-a -s -n -e`;
      commit, extend; amend, reword, fixup, squash), the message is `COMMIT_EDITMSG` beside
      the staged diff, `C-c C-c` runs real Git as a visible process with `#` lines
      stripped, `C-c C-k` keeps the text, `M-p` the last message; the first commit in a
      repository with hooks asks whether to run them (yes, without, or show them); a
      "Recent commits" section in the status buffer; checked by tests against real
      repositories, not seen in a window. Leftovers built 2026-12-04: the answer about
      hooks is kept per repository in the data directory (`project-data`), asked once and
      remembered between runs, whatever `save-history` says; the 72-character count was
      already done by D1 (the `vc` status segment shows "N / 72" in a message) and so were
      the key hints, which D1 made a line of the key bar, with `C-c C-c`, `C-c C-k`, `M-p`)
- [x] G5 Diff views: unstaged, staged, commit, range, a file's history (done 2026-12-03: the
      `d` menu and `*vc-diff: …*` buffers, each file drawn by `diff.rs` with syntax and
      word colours, read on a task, 50 files or 2 MB shown and the rest listed folded;
      checked by tests against a real repository, not seen in a window. Built 2026-12-04: `- w` (ignore
      whitespace, kept by `g`; Rust leaves lines that differ in spacing alone as they were), a file's
      history follows renames (`--follow`, each commit limited to the names the file had), `f` is the
      file history (D1 had moved it from `h`), `d d` on a hunk opens its file's diff with the cursor on
      that hunk, and `RET` on a left-out heading reads that file and draws it there; the status
      buffer's inline hunks have these colours too (D1))
- [x] D1 Design pass on the status and commit screens, checked by `--capture` against the
      canvas (added by the owner on 2026-12-03): head line with the commit's subject and an
      `Upstream:` line; no line numbers; `+N −M` and `▾`/`▸` on file rows; hunks in the diff
      colours of G5; one key bar for every vc buffer, an M20 bottom panel that follows
      point; a vc status line item and the mode named "Git status"; the summary's count
      out of 72; the hooks question checked against its panel. From here every step ends
      with a capture checked against its canvas screen, and what still differs is listed
      (done 2026-12-03 and seen in the window's own drawing on a clone of this repository:
      head and upstream lines, counts and arrows on file rows, hunks with syntax and word
      colours, the key bar of "Here" and "Menus", "Git status" and its status line item,
      `-n` and `f` fixed; Git's views reload with `C-x x G`. Still differs: keys have no
      box, as M20 spans have no background; the key bar shows a status line of its own;
      it follows point on a one-second tick or `.`, since surfaces may not run beside
      typing; the message and staged diff are stacked, not side by side, and that diff is
      plain text; the summary's count is not redrawn while typing; the hooks question is
      a prompt, not a panel; switches read `- a`, not `-a`; no `-w` or `-s` in the Diff
      menu; a long subject runs past the edge)
- [x] H1 An HTTP client for Scheme, so the editor and packages need no `curl` (asked for by
      the owner on 2026-12-03): HTTPS with `ureq` and `rustls` in Rust, no OpenSSL;
      `http-request` with a method, headers, a body and a time limit, run on a task and
      handing its status, headers and body to a command, with limits on size and redirects,
      cancelled when no longer wanted, listed in the process monitor; no cookies or
      credentials kept by it, and tokens never written to logs. R1's forge API uses it. Board's
      orchestrator, which runs `curl` today, can move to it later. (Not yet: no
      streaming or progress, a body is a string; roots are webpki's compiled-in list, so a
      company root in the system store is not trusted; a cancelled request's thread runs
      on until its time limit; the monitor row can't be stopped; Board still uses `curl`)
- [x] F1 Variable font sizes, M14's item, built here at the owner's word (2026-12-03), with
      its five steps as [M14](#m14--fonts-and-ui-configuration) lists them; the vc
      screens' headings use them, checked by capture.
      F1a (steps 1 and 2 of M14's item) is built: a `scale` on faces, the server fitting
      lines by their heights for the app's window, the window drawing them so, and the vc
      status headings at 1.3, checked by capture with wrapping and a click on a wrapped
      row.
      F1b is built too: the end-of-line cursor, line breaks, indent guides, whitespace
      marks and composed text by the size of the text at them, the server's cursor-following
      counting every face the window's fitting does, and Markdown's `#` and `##` headings
      at 1.4 and 1.2 (diff and help headings stay unscaled). F1d timed typing: 99th
      percentile 1.3 ms with scaled faces, 1.2 ms without, 20,000 lines, once the lines
      were weighed with one syntax query for the window (painting not included). Steps 3 to 5, with
      `gj`/`gk`, paging and a family per face (F1c), were built on 2026-12-05: see M14.
- [x] R1 Code review on the forge, brought forward from
      [M21](#m21--forges-and-code-review) by the owner on 2026-12-03: the forge interface
      with GitHub first, sign-in with the `gh` tool or a token kept in the system keychain,
      a pull request's header (title, branches, checks, commits, changes since your last
      review) and its diff and review threads in G5's diff view; comment on lines and
      ranges, reply, resolve, mark files viewed, keep a pending review that survives
      restarts and submit it as comment, approval or request for changes; nothing sent
      without being asked, and forge text treated as untrusted. The rest of M21 (issues,
      lists, notifications, suggestions, merging) stays there. The interface is one Rust
      trait that each forge implements, chosen from the remote's host, with a setting
      naming the kind of a self-hosted host
      Built 2026-12-03, for GitHub, in two parts. R1a, the reading half: the `Forge` trait;
      GitHub's backend (REST and GraphQL, paged, rate limits said plainly); the forge chosen
      from the remote and the `forge-hosts` setting; the token from `gh` or the keychain,
      kept in Rust; and `R` (or `@` for a number) in the status buffer, which opens
      `*review: owner/repo*` with the header, checks, commits, changes since your last
      review, each file's patch and the threads as `above` decorations. R1b, the writes:
      `c` comments on the line at point or the lines of the region, `r` replies to the
      thread at point, both into a pending review kept in the Git directory
      (`vyne/review-OWNER-REPO-N.json`) that survives restarts and shows as pending above
      the lines; `d` removes one; `x` resolves or reopens a thread and `v` marks a file
      viewed, each asked or at once and sent in a task; `s` submits the review as comment,
      approval or request for changes from a menu, after its summary. Nothing is sent but by
      those keys; forge text is cleaned of escapes and control characters. Not yet: a
      command to store a token (Vyne has no secret prompt); the diff is drawn by the review
      buffer, as G2 draws hunks, and not by G5's diff view; with several threads on a
      line, `r` and `x` take the first; the app's window draws no rows above a line, so
      threads follow their line's text and several on one line run past the window's edge
      (D2's design pass); the "Commits (3)" heading's underline stops at the bracket;
      suggestions are R4; Forgejo and Gitea are R3
- [x] R2 GitLab (gitlab.com and self-hosted): merge requests, their discussions and
      approvals through the same review screens; sign-in with the `glab` tool or a token.
      GitLab has no "request changes" state, so that choice is a comment and an
      unapproval, and viewed files are kept by Vyne, as GitLab's API does not keep them
      Built 2026-12-03: `gitlab.rs` implements the `Forge` trait for gitlab.com and any
      host the `forge-hosts` setting calls gitlab (`/api/v4`, the project by its encoded
      path so subgroups work, `Authorization: Bearer`, the token from `glab config get
      token` else the keychain). The same screens (R, @, c, r, d, x, v, s) read the merge
      request, its jobs as checks, commits, diffs, line and range threads, outdated ones
      and the general discussion (shown under "Discussion", replied to like a thread).
      Submitting sends replies, then each comment as a discussion with its `position`
      (base, start and head commits kept in the pending file when the review begins; the
      other number of an unchanged line and a renamed file's old path found by reading
      the diff), then the summary as a note, approval with the head's sha, and for request
      changes the note (needed) and an unapproval whose 404 is ignored; a comment or reply
      sent is taken out of the pending file, so a retry does not repeat it. `x` is a
      `PUT` of `resolved`; `v` sends nothing, as the pending file keeps the viewed files
      (kept when a review is submitted). Threads' ids are now `N:hex` on GitLab. The
      pending file's new keys are optional, so R1b's files are read as before. Not yet:
      checked only against a fake GitLab, never the real one (the `line_code` of a range
      follows GitLab's `sha1(path)_old_new` as remembered); the screens still say "pull
      request" and `#7`, not "merge request" and `!7`; a merge request from a fork is not
      found by branch (`@` finds it); viewed marks are not reset when a file changes; no
      GUI capture of GitLab's screen; the "Discussion" rows are plain text, not faced
- [x] R3 Forgejo and Gitea (Codeberg and self-hosted): one backend for both, as their APIs
      are the same family; sign-in with the `tea` tool or a token. Bitbucket and others
      are left to packages, over the same trait exposed to Scheme
      Built 2026-12-03: `forgejo.rs` implements the `Forge` trait for codeberg.org and any
      host `forge-hosts` calls forgejo or gitea (`/api/v1`, `Authorization: token`). The
      same screens read the pull request, its commit statuses as checks, commits, the files
      with patches cut from the one `.diff`, and threads made by grouping review comments on
      a path, side and line (a review's own text is a general discussion). Submitting sends
      one review (`event`, the stored `commit_id`, `comments` with `new_position` or
      `old_position`), with replies as comments on the same line, a reply to a review's text
      as a pull request comment, and a range on its last line marked with its lines. Sign-in:
      the token of the `tea` login for the host, read from tea's config file only if it is
      the user's and not writable by others, else the keychain. Not yet: `x` says the API has
      no resolve and sends nothing; `v` is kept by Vyne, as on GitLab; no reply to a comment
      or comment on a range exists in the API (done as above); a comment's line is of its own
      commit, so a moved one may sit on a wrong line; `position` and `original_position`,
      the order of a pull request's commits and tea's file are assumed from the API's
      description, and it is checked only against a fake server, never a real one; the
      screens still say "pull request" and no GUI capture was made
- [x] R4 Suggestions: write one by editing the proposed code in the composer, and apply
      others' suggestions as commits, one or several at once (from M21)
      Built 2026-12-03: `S` in the review buffer opens the comment composer with the line
      or region (added or unchanged lines of one file) in the forge's fence: `suggestion`
      for GitHub and, shown as code, Forgejo and Gitea (the heading says they cannot apply
      it), `suggestion:-N+0` on GitLab, anchored on the last line; it joins the pending
      review and sends nothing. `#` lines are kept inside a fence in composers. Threads
      with a suggestion block (GitHub's, GitLab's `-A+B`, `~~~`, CRLF) say so; `a` applies
      one and `A` all open ones (or those in the region): `suggest.rs` checks that HEAD is
      the pull request's head, that each file is clean (nothing staged, unstaged or
      untracked), is a plain file Git keeps inside the tree, still holds the lines the
      diff shows, and that edits do not overlap, then edits bottom-up and renames temp
      files over the originals; Scheme stages them and opens G4's commit message ("Apply
      suggestions from code review", who suggested what). Nothing is pushed or sent. Not
      yet: a thread's first block of its latest suggestion comment is the only one used;
      GitLab suggestions are checked only against its documented fence, and GitHub's
      "applied" state is not read (a used suggestion simply no longer fits); open buffers
      are read again by `revert-buffer-by-id!`, not by a package write path, and a buffer
      with unsaved text is only named; suggestions on a renamed file's old path and on a
      file not in the shown changes are refused; no GUI capture
- [x] D2 Design pass on the code review screens, drawn on the canvas first and checked by
      capture against them, for each forge of R1 to R4
      D2a (2026-12-03) the review buffer, the composer and the submit screen as the canvas
      draws them: threads are real lines under the changed line they are on (author, when,
      replies, pending marked, a resolved one folded to a line, an outdated one under its
      file) and rows know them, so `r`, `R` and `d` work on any line of a thread and `c`
      and `S` refuse there; a three-line header (number, title, state, forge; branches and
      size; checks counted) over a folded `▸ details`; `▾ path  ✓ viewed` or
      `○ not viewed · N threads` headings that fold; mode-line segments for pending, viewed
      and thread counts; keys n and p (threads), ] and [ (files), RET and TAB (fold), h, o,
      R (x kept), `C-c C-s`, `?` (a menu of everything); the composer says where the text
      goes and `C-c C-k` keeps the text for the same place; `*vc-review: #N*` (`!N`) is the
      submit screen, with c, a and x (u on GitLab), e for the summary, RET and k on
      pending comments and `C-g` to keep it all pending (replaces the transient submit
      menu); `forge-ago`. D2b (2026-12-03) the rest of D2's screens: reviewers, labels and the merge verdict (PrHeader),
      the checks screen with logs read in Rust (`K`, PrChecks), commit by commit (`m`,
      PrCommits), since my last review (`w`, PrSinceLast), the suggestion batch (`B`,
      `C-c C-a`), the sign-in screen (ReviewSignIn; no token is taken typed or pasted, as Vyne has
      no secret prompt: it names the tool, the variables and the keychain command), the buffer
      `*vc-diff: #N*`, the composer's heading above its text and a key bar that wraps. Left, small:
      PrHeader's C, E, L, V and U are display only; checks show no durations and have no re-run;
      commits go oldest first; Forgejo cannot compare commits or read a check's log; the sign-in
      has no forge chooser; "applied in sha" is not read; the batch has no capture; the key bar can keep the review's keys over the checks and sign-in screens, and the mode line keeps its thread counts in a commit view
- [x] G6 Log, with the commit graph (done 2026-12-03: the `l` menu (current, another branch,
      all, local branches, a file, a range; `--first-parent`, `--no-merges`, author and message
      filters) and `*vc-log: …*`; Rust (`vclog.rs`) reads 200 commits a page on a task with a fixed
      NUL format, lays the graph out in lanes as box characters in the rows (there is no M20 canvas
      beside buffer rows, so the window and the terminal draw it alike) with a colour for each lane,
      and the next page is read near the end; RET shows the commit in G5's diff view; `o` checkout
      (detached), `A` cherry-pick, `V` revert and `X` reset (soft, mixed, hard) each ask first, hard
      says it discards, and Git's reason is the message. Built 2026-12-04: the first line counts the
      commits in all (`200 of 1412`, from `rev-list --count`, read with the first page), `- n` (at most
      N), `- G` (no graph) and `- d` (no branch names) in the menu, `h` for HEAD, `--follow` in a
      file's log, and `--topo-order`, so a commit dated before its parent leaves no stray lane. Not
      built, and not wanted: extra connector rows, as the canvas draws none and the cursor, RET and
      paging rely on one line for each commit (a link is drawn on its commit's line). Built 2026-12-04, the last of it: the log is searched
      with C-s (and `/` under Evil), as any buffer is, and `- s` and `- r` in the menu are Git's pickaxe (`-S` and `-G`); a merge asks which
      parent is the mainline (1 by default, the parents listed) before a cherry-pick or a revert, Rust passes `-m N`; the wheel that brings the
      window near the end reads the next page, as `cursor-moved-hook` now runs when the window's top moves too)
- [x] G7 Branches, checkout, worktrees (done 2026-12-04: `b` menu (check out, a local from a remote
      branch, new branch with or without checking out, rename, upstream, delete, delete anyway) and
      `*vc-branches: …*`, a `ui-table` read from one `for-each-ref` on a task, with upstream,
      ahead/behind, last commit, age and the worktree that has each branch; `Z` menu (add for a
      branch or with a new branch, visit, remove, remove with changes, prune) and `*vc-worktrees: …*`,
      with changes, lock and stale state. Rust (`vcbranch.rs`) validates names with `git
      check-ref-format --branch` and paths, runs Git with `--end-of-options`, never forces a checkout
      and refuses a repository that names a filter. `-D` and `worktree remove --force` are only
      their own keys (`D`, `K`), after a plain question; a task's command cannot ask, so the second
      question cannot follow the refusal by itself. Leftovers built
      2026-12-04: the table has a heading row for Local and each remote, with counts (a `ui-table` marks heading rows and
      groups the rows under them, sorting and filtering inside each group); worktrees move, lock, unlock and detached;
      spin-off, reset-to and the forced switch (`- f`, after a question) in the `b` menu; deleting a remote branch
      (`k` on its row, a push `--delete` run as a process, after a question). Not built: a worktree for a pull request:
      it needs the pull request's commits fetched, which R1 to R4 (that only read a forge) do not do, and R5's check out
      is on hold)
- [x] G8 Fetch, pull, push, rebase, merge, stash; the interactive rebase's todo as an
      editable buffer, and a stash list with show, apply, pop and drop
      G8a done 2026-12-04: `f` fetch, `F` pull, `P` push (first push sets the upstream), `m` merge, `r` rebase
      onto a ref, and continue, skip and abort of what is going on, as transient menus of the status
      buffer; Git runs on a task into a buffer of its own with `--progress`, and `*vc-process: …*` keeps
      an entry for each run (command, state, time, summary, folded output, a rejected push's fixes,
      stop with C-c C-c, clear with k). Askpass (2026-12-04): Vyne's own fetch, pull, push and JJ
      `git fetch`/`git push` give Git and ssh `GIT_ASKPASS` and `SSH_ASKPASS` (the `vyne` program, with `VYNE_ASKPASS=1`) and
      `SSH_ASKPASS_REQUIRE=force`; `vyne askpass` asks the running window over the server's socket (a directory only the user can
      enter; `Request::Askpass`, polled) and the window opens `prompt-secret!`, a prompt that shows dots, is kept out of the history
      of answers and hands the text only to Rust (`vcaskpass.rs`), which gives it once on `vyne askpass`'s standard output and
      overwrites it; `C-g` fails the run. Tested with a fake caller against a real server (`crates/vyne-cli/tests/askpass.rs`).
      Not possible: overwriting the Scheme string and the protocol frame the answer passes through; a program path with a space
      or shell character keeps the old no-prompt behaviour. Rust (`vcremote.rs`) checks names and the repository's own
      settings, builds the line (protocols limited to https, ssh, git and file, no prompt, `--end-of-options`,
      (fixed 2026-12-12: a push asks about hooks as a commit does and runs `pre-push` when told to; with
      hooks off one that would send Git LFS pointers without their files is stopped)
      `--force-with-lease` only, a push sent as `HEAD:refs/heads/<branch>`), and reads the summary, the
      operation in progress and the conflicted files. Left for G8b: the interactive rebase's todo
      buffer (room left as an `i` entry in the `r` menu), the `z` stash menu and stash list. Later:
      the merge editor (G9; a
      conflicted file is opened to edit), cherry-pick and revert have continue/abort in the `r` menu
      but no menu of their own, and the process buffer has no live clock between outputs
      G8b done 2026-12-04: `r i` (from the commit at point in a log, or a branch or commit asked for) opens
      `git-rebase-todo`, a read-only buffer of `verb hash subject` lines with the keys p r e s f d, M-p and
      M-n to move, RET to show the commit, u to undo, t to type in it as text, C-c C-c to start and C-c C-k
      to leave with nothing run; the mode line counts commits and drops. Rust (`vctodo.rs`) checks the text
      (verbs pick, reword, edit, squash, fixup, drop and a commit of the range; `exec`, `break`
      and anything else refused, `label`, `reset`, `merge -C` and `update-ref` checked, as below; what follows the hash is replaced by Git's own
      subject), keeps it in a file of a directory only the user enters and checks it again as the command is
      built; Git gets `GIT_SEQUENCE_EDITOR=/bin/cp -- <file>`. `z` is the stash menu (`- u`, `- k`; stash now with
      a message, list, apply, pop, drop after a question, branch) and `*vc-stashes: …*` lists the stashes
      with the changes of the one shown below (Rust: `vcstash.rs`, a stash only ever named `stash@{N}`
      from the list); a stash that conflicts is said plainly and a pop keeps it. Built
      2026-12-04: a squash stops once its chain is folded (Git is given `fixup` and a `break`) and opens the joined message
      in the commit buffer; the status buffer has a Stashes section (folded, RET opens the list at that stash); the todo's mode
      line counts its lines (it said "0 commits"). The stash preview follows any
      motion of the cursor (`cursor-moved-hook` starts a task); the todo has `fixup -C` and `-c` (the latter stops to edit the message as a squash does),
      and `--rebase-merges` and `--update-refs` in the rebase menu, with Git's own todo (read by an editor that copies it out and fails, so nothing is
      changed) checked in Rust for `label`, `reset`, `merge -C` and `update-ref` lines
- [x] G9 Merge editor for text conflicts
      G9 done 2026-12-04: RET on an unmerged file (status buffer and `*vc-process*`) opens the merge editor:
      three read-only panes (ours, the common ancestor, theirs; `merge-*` faces; changed words underlined) over the
      editable Result, header `Rebasing X onto Y · 2/5 commits ‹ conflict N of M ›`, mode line `N conflicts left ·
      M files unmerged`. Rust (`vcmerge.rs`, `vc-merge-*`) builds the conflicts from stages 1 to 3 with a pure diff3
      (no markers parsed, no `merge-file`), chooses ours, theirs, both or neither per conflict or for the file
      (`C-c m`, M-n and M-p move, C-/ undoes through the buffer's own undo), finds markers left, and writes the Result
      atomically (same directory, rename, same mode) before `git add`; C-c C-c asks first when markers are left
      (default no), then offers to continue through G8's helper; C-c C-k leaves the file unmerged and unchanged
      (asks if choices are unsaved). Renamed, deleted, binary and over-4-MiB conflicts open the conflicts buffer (G10). The Result is tagged in the margin (ours, theirs) beside the lines a choice took
      and a conflict not chosen yet has its note, drawn as decorations and never in the written text; the panes
      show three lines of context either side of the conflict and follow the cursor into any conflict (from the key
      bar's tick, from the cached model, no git call). Decisions: the word differences compare each side with
      the ancestor, not ours with theirs; a repository with a filter or a merge driver is refused at the write
- [x] G10 Merge editor for renamed, deleted and binary conflicts, and as `git mergetool`
      G10 done 2026-12-04 (with the G8b reword): a rebase stopped at a todo `reword` opens that commit's
      message in the commit buffer (C-c C-c amends and goes on, C-c C-k goes on as it is; Rust knows the
      rewords from the checked todo). `C` in the status buffer, or RET on a non-text file, opens
      `*vc-conflicts: <repo>*`: Rust (`vcmerge.rs`) classifies each unmerged path from its stages (modified
      or added by both, deleted by us or them, renamed, binary by attributes or a NUL, over 4 MiB) with sizes,
      image dimensions and the deleting commit; keys o, t, e, d, n, p, g, C-c C-c, A; ours and theirs are
      `checkout --ours/--theirs` and `add`, delete is `rm`, all through G9's path checks and never `--force`;
      a delete or take that loses our changes asks first (default no). `vyne mergetool BASE LOCAL REMOTE
      MERGED` asks the running window (starting a server if none runs) to open the merge editor on the four
      files, writes MERGED atomically without `git add`, and exits 0 resolved or 1 left; its git config lines
      are in `docs/site/vc.md` and the conflicts buffer, and Vyne never changes anyone's git config.
      Decisions: the answer goes through a private 0700 directory made per call; the buffers of a mergetool
      are shown by the key bar's tick, which the call opens; the rows are coloured by faced lines because
      font-lock has a cap of 125 rules. Tested end to end with `git -c merge.tool=vyne` in a temp repository.
- [x] G11 Blame: each line's commit, author and age beside the text, and moving to the
      blame before a commit
      G11 done 2026-12-04: `C-x v g` (`vc-blame`) turns on the `vc-blame-mode` minor mode in a file's buffer:
      Rust (`vcblame.rs`, `vc-git-blame`) runs `git blame --porcelain` on a task, with the buffer's text as
      `--contents` so unsaved or uncommitted lines say `not committed`, and parses it into runs of lines with
      commit, author, age ("40 min ago", "yesterday", "2 Dec", UTC days), the pull request from a subject's
      `(#N)` or `Merge pull request #N` (never a forge call per line) and the commit before it (porcelain's
      `previous`). The margin is a new decoration kind, `'margin`, drawn within the line before its text
      (first line of a run only; blank margins keep the width), for the 4,000 lines about the cursor; `'below`
      gives the detail row under the cursor's line. Keys: RET shows the commit, `p` opens the pull request as a
      review (R1's path), `b` blames the file before the commit in `<hash>:<path>` (again for further back), `B`
      back to the newest, `n`/`N` next or previous author (the canvas's `p` is the pull request), `c` copies the
      hash, `q` leaves; the buffer is read-only meanwhile. Decisions: the margin is written inside the line, so a
      window that wraps lines shows none; line numbers stay left of it (the canvas has them right of it).
- [x] G12 Bisect: start, mark good or bad, skip, see the remaining range, reset
      G12 done 2026-12-04: `B` in the status buffer or log (or `C-x v B`) is the bisect menu; `C-x v b` shows
      `*vc-bisect: <repo>*`: the commits of the range tagged bad, skip, testing, good, how many are left and
      about how many steps, the run command, and the first bad commit once found. Git runs as a process
      (`vc-git-command` verbs bisect-start, -good, -bad, -skip, -run, -reset; marks in the bisect's terms,
      Git given full hashes; `run` gives the user's command to `sh -c` as one argument; refused beside another
      operation or with filters or merge drivers in the repository's settings), shown in `*vc-process*`; Rust
      (`vcbisect.rs`, `vc-git-bisect`) reads the refs and `rev-list --bisect-vars` on a task. A mark that starts
      a bisect starts it first; `vc-git-operation` reports `bisect` so the status header says `Bisecting: N
      left, about S steps`; `x` asks (yes first) when reset moves HEAD. Decisions: the header says which
      commits it runs between, not a description, as Git keeps none; marks in the buffer are of the commit
      checked out, in the log of the one at point.
- [x] J1 JJ status and log through the shared interface, and M27's marks in JJ repositories
      J1 done 2026-12-04: a repository with a `.jj` opens `*vc: <repo>*` in the mode "Jujutsu status" (`C-x g`):
      `Working:` and `Parent:` with the unique id prefix set apart, `Changes in @` (files fold to hunks as Git's
      do), `Conflicts` (RET opens the file as it is; J3 later made it the merge editor) and `Log mine() | trunk()` with the
      graph, read a page at a time as you scroll; RET shows a change; the mode line says `xk @ on <bookmark>` and
      the number of conflicts. Rust (`vcjj.rs`, `repository::jj`) runs jj hardened (no pager, colour, editor or
      prompt; reads use `--ignore-working-copy` with an empty config but the user's `user.email`; `g` is the one
      snapshot) and parses jj's templates. Git helpers are refused in a Jujutsu repository (`vcs::full`), and the
      Git-only keys say so. M27's marks come from `@` against its parent. Decisions: a merge change is shown
      against the automatic merge, a renamed file as a new one, a file made since the last snapshot is untracked
      until `g`; CI has no jj, so the tests (`tests/vc_jj.rs`) do nothing there.
- [x] J2 JJ describe, new, squash, split by files, bookmarks, workspaces, fetch, push, undo
      J2 done 2026-12-04: d describe (the G4 message buffer, `C-c C-c` runs `jj describe --message`), n new, s and
      t squash into the parent or a chosen change, m and S split the marked files, e edit, a abandon (asks), b
      bookmarks (create, move, delete asking, follow, stop following), f fetch, P push (the question lists each
      bookmark that moves and how, and asks again if it replaces commits on the remote; the repository's own
      settings naming a program to reach a remote refuse it, as for Git), u undo and o the operation log (`u`
      undoes the last, `r` restores one, each after a question), w workspaces (list, add, forget asking), `?` a
      menu of all. Each is a run in `*vc-process*`, with a message passed as one argument and never through a
      shell. Writes use the user's own jj configuration (name, email, signing) with the editors, pager and
      colour turned off on the command line. Rebase added 2026-12-04: `r` is a transient (`- s` with its
      descendants, `- b` its whole branch, else the change alone; `- A` after, `- B` before, else onto): the
      destination is chosen from the log, a question follows, and `jj rebase` runs in `*vc-process*`.
- [x] J3 JJ conflicts in the merge editor, and Vyne as JJ's diff editor, choosing lines,
      hunks, files or Tree-sitter syntax items
      J3 done 2026-12-04: RET on a 2-sided conflict runs `jj resolve --tool vyne` (tool given on jj's command
      line only) and G10's merge editor opens with jj's labels; 3 or more sides are left for `jj resolve`. `vyne
      diffedit LEFT RIGHT` is jj's diff editor: `i` (and `I` in `?`) runs `jj split -i` / `jj squash -i`, and the
      buffer `*jj split: xk*` chooses by line, hunk, Tree-sitter item (`o`, `O` widens) or file, with a patch
      engine in Rust (partial hunks, no final newline, CRLF) and writes only inside RIGHT.
- [x] D3 Design pass on the core Git and JJ screens (rebase, stash, merge editor, blame,
      bisect and JJ), checked by capture against the canvas. Done 2026-12-04: each screen
      captured and compared; faces, blame margin and detail rows, the rebase todo's window,
      stash and JJ wording fixed. The ssh passphrase prompt is G8's askpass (2026-12-04).

Brought back by the owner (2026-12-06), after the core Git and JJ interface and its design pass
were done (they had been on hold since 2026-12-04):

- [x] R5 Pull requests: create from the current branch, check out, update, request
      reviewers, merge and close (from M21)
      R5 done 2026-12-06 (GitHub only): in the list or a topic, `c` writes a pull request from the branch
      (title and body from its commits and the repository's template; `Base:`, `Draft:` and `Reviewers:` lines;
      asks before it opens), `o`/`b` fetch `refs/pull/N/head` into `pr-N` (never forced) and switch, `e` edits
      the title and text, `v` requests reviewers, `x` closes or reopens (asks), `M` merges (`m`, `s`, `r`,
      `-d` deletes the branch after): the commit message is opened to edit, then a question ("Vyne can't undo a
      merge"), and the head seen is sent so a moved branch is refused. The status buffer says `Pull:` for the
      branch from the local store. Not built: Vyne does not push (a branch not on the remote is told to be
      pushed first, where the canvas offers "Push and create"); "merge when checks pass"; check out into a
      detached head, a worktree or JJ, and no askpass for a remote that wants a password; GitLab, Forgejo and
      Gitea have none of these (their review exists, R2 and R3)
- [x] R6 Lists, issues and notifications: pull requests and issues read into a local store
      on a worker, readable offline, with filters; issues created, edited, commented,
      labelled, assigned, closed and reopened; notifications; topics shown from the status
      buffer (from M21)
      R6 done 2026-12-06 (GitHub only): `N` in the status buffer opens `*forge: OWNER/REPO*` from the store in
      `.git/vyne/forge` (offline; `g` reads what changed in a task, by `since`, with one GraphQL query for checks
      and review state), `t` pull requests/issues, `f` states, `m` mine, `/` filters and `S` sorts, RET opens a topic
      with its comments (`c`, `l`, `a`, `e`, `x`, `o`), `i` writes an issue, and `*forge: notifications*` groups
      what needs you above updates (`d` done, `r` read, `m` mute, `u` unread only). Texts are cleaned of control
      sequences on the way in. Not built: the lists, issues and notifications of GitLab, Forgejo and Gitea (the
      store and calls are GitHub's); a search on the forge's side (`/` filters the rows held); the two-minute
      check of notifications while Vyne is open (they are read on opening and with `g`; a fine-grained token cannot
      read them, which the error says); avatars
- [x] R7 Agent review: an agent (M41) reviews a pull request and drafts comments into the
      pending review, which the user edits and sends; nothing reaches the forge from the
      agent itself
      R7 done 2026-12-06: `i` in a review asks (the changes leave the machine), then runs the agent headless
      (`VyneAcp::run`: nobody can be asked, no tool, no file API) with the changes as text; its JSON answer is
      untrusted: cleaned, cut, kept only on lines the patch shows, at most 30, and written into the pending file
      marked `by` the agent ("A agent drafted"). `forge-submit` is only reached by the user's keys, so the agent has
      no way to send. Not built from the canvas: its allow-once card (the agent never asks to submit), `e` to
      take a draft as yours (drop it with `d` and write your own) and `A` for the key (taken by apply-all; `i`)
- [x] D4 Design pass on the pull request, issue, notification and agent review screens,
      checked by capture against the canvas
      D4 done 2026-12-06: gui-check scenarios `forge-list`, `forge-issue`, `forge-notifications`, `forge-create`,
      `forge-checkout` (the status buffer's `Pull:` line), `forge-merge` and `forge-agent-review`, against a fake
      GitHub (`fake_forge.py`) and the fake agent, compared with the canvases PrList, Issue, Notifications, PrCreate,
      PrCheckout, PrMerge and AgentReview (dark only; light not blessed). Chosen from the captures: the switch of
      pull requests/issues is `t` (TAB is the component's "next control"), the first row has the cursor on
      opening, and the heading line says the counts. The canvases are not in every checkout:
      `VYNE_DESIGN_CANVAS` says where they are for `run.py`

**Done when:** a normal day of work on this repository needs no external VCS tool,
including resolving a conflicted merge and rebase in the merge editor, and large diffs
load without blocking input.

#### M21 — Forges and code review

**Goal:** work with issues and pull requests and review code without leaving Vyne,
covering what Magit Forge and Forge-based review tools do in Emacs.

The forge interface with GitHub, sign-in, and the review of a pull request in the diff
view (comments, threads, viewed files, pending reviews and submitting them) are built
earlier, as step R1 of [M9](#m9--git-and-jj), moved there by the owner on 2026-12-03,
with GitLab (R2) and Forgejo and Gitea (R3) after it. The rest followed the same day, when
the owner's canvas drew it: suggestions (R4), pull requests (R5), lists, issues and
notifications (R6). So M21's items below are built as M9's steps R1 to R6 and ticked as
those land.

**Risk:** each forge's API differs and changes, and a mistake here is public: a wrong
comment, review or merge is seen by others at once.

- [x] One forge interface, with GitHub first, then GitLab; others (Forgejo, Gitea)
      can be added from packages (done 2026-12-06 R1 to R3, except "others from packages": the kinds are Rust (`forge.rs`), a package cannot add a forge yet)
- [x] Sign in with a token or the forge's own command-line tool; store secrets in the
      system keychain, never in settings, buffers or logs (done 2026-12-06: `gh`, `glab`, `tea`, a variable or the keychain; `t` on the sign-in screen tries a typed token and keeps it in the keychain)
- [x] Pull repositories' issues, pull requests, comments and notifications into a
      local store, readable offline, updated incrementally on workers with rate limits
      respected (done 2026-12-06, GitHub only: `.git/vyne/forge`, incremental by `since`, a rate limit says when to try again)
- [x] Lists with filters and search, and topics shown in buffers and from the Git
      status buffer, driven by transient menus (done 2026-12-06 R6; search filters the rows held)
- [x] Issues: create, edit, comment, label, assign, close and reopen (done 2026-12-06 R6)
- [x] Pull requests: create, check out, update, see checks, request reviewers, merge
      and close (done 2026-12-06 R1, R5; see R5 for what is not built)
- [x] Code review in the diff view: comment on lines and ranges, reply to and resolve
      threads, keep a pending review and submit it as comment, approval or request for
      changes, and mark files as viewed (done R1 to R3)
- [x] Code suggestions: write one by editing the proposed code, and apply suggestions
      from others as commits, one or several at once (done R4)
- [x] Review comments stay attached to the right lines as the code changes, and
      outdated ones are marked (done 2026-12-06 in part: a pending comment is pinned to the commit its review began on, which the submission sends, and a thread carries the forge's own outdated mark; Vyne does not re-map lines itself)
- [x] Drafts survive restarts; a failed submission keeps the text (done 2026-12-06: the pending review, and the text of a composer, are files in `.git/vyne`; a failed send keeps the text)
- [x] Nothing is sent to a forge without the user asking; agents (M10) need permission
      to do so (done: every write is a key of the user's, the risky ones ask; an agent only drafts, R7)
- [x] Text from a forge is treated as untrusted: it cannot run commands or fetch
      remote content on its own (done: control sequences are removed on the way in, nothing is run or fetched from it)

**Done when:** a pull request for this repository can be created, reviewed with a
suggestion, updated and merged without leaving Vyne; cached topics can be read without
a network; a slow or unreachable forge never delays typing.

#### M16 — Debugging

**Goal:** debug programs inside the editor through the Debug Adapter Protocol.

**Risk:** adapters differ in behaviour, the interface is large, breakpoints must
follow edits, and launching a program runs code.

- [x] Debug Adapter Protocol client with adapter supervision (done 2026-12-01: Rust frames,
      numbers and matches requests, starts adapters in a process group of their own and
      ends the group with them, and ends one that stops reading; none is restarted by
      itself)
- [x] Default adapter configs for common languages, extendable in Scheme, and
      per-project launch configurations (done 2026-12-01: lldb, debugpy, Dart and Flutter
      declared; `.vyne-launch.json` and `.vscode/launch.json` read,
      [Debugging](docs/site/debugging.md#starting))
- [x] Adapters connected to major modes, with the optional link by a file name regular
      expression that grammars have (M4) (asked for by the owner on 2026-11-29) (done
      2026-12-01: [Debugging](docs/site/debugging.md))
- [x] Launch, attach, restart and stop, optionally building first through
      compilation mode (launch, attach, restart and stop done 2026-12-01; building first
      done 2026-12-03: a configuration's `vyneBuild` command line runs as a compilation,
      whose success alone starts the session, through `run-compilation-then!`)
- [x] Line, conditional, log and exception breakpoints that follow edits and are
      saved with the project (done 2026-12-01: kept per project with `project-data` of
      [the project API](docs/features/projects.md#the-project-api) (M19), sent again on save;
      debugging has no project helpers of its own)
- [x] Continue, pause, step over, into and out (done 2026-12-01:
      [Debugging](docs/site/debugging.md))
- [x] Threads, call stack, variables, watches, debug console and program output (call
      stack, variables, watches, evaluating and output done 2026-12-01 in the
      [panel](docs/site/debugging.md#stepping-and-breakpoints); a thread chosen from the
      adapter's list with `C-c d t` and a console, `C-c d C`, done 2026-12-03: expressions
      are typed at a prompt that comes back after each, as the buffer is Vyne's to write,
      and kept with their values in `*debug console name*`)
- [x] Debug sessions live in the server and survive a client reconnecting (done
      2026-12-01: kept in the core by project; events go to another session once their
      own has left)
- [x] Emacs keybindings (Evil and Helix come with M6), and defined terminal behaviour
      (done 2026-12-01: under `C-c d`, as Vyne has no function keys yet; the panel is M20's,
      drawn in cells in a terminal)
- [x] Several adapters at once in one project, such as a Flutter app and its Dart or Rust
      backend, each with its own threads, stack, breakpoint state and output; the user
      switches the focused session, and commands act on it unless told which (asked for
      by the owner on 2026-12-01) (done 2026-12-01: [Debugging](docs/site/debugging.md))
- [x] Launch and attach configurations kept per project, and running sessions belonging
      to a project, so that two projects each run their own adapters (asked for by the
      owner on 2026-12-01) (done 2026-12-01: [Debugging](docs/site/debugging.md))
- [x] Scheme hooks send any request to a running adapter, custom ones included, and get
      the answer later, whether the adapter was launched or reached over TCP; shipped
      and documented example: Flutter hot reload on saving a Dart file (asked for by the
      owner on 2026-12-01) (done 2026-12-01:
      [Flutter: hot reload on save](docs/site/debugging.md#flutter-hot-reload-on-save))
- [x] New debug adapters registered from Scheme, with a guide to doing so (asked for by
      the owner on 2026-12-01) (done 2026-12-01:
      [Your own adapters](docs/site/debugging.md#your-own-adapters))
- [x] Guides to adding a language: its major mode, its tree-sitter grammar and its
      language server (asked for by the owner on 2026-12-01) (done 2026-12-01:
      [Adding a language](docs/site/adding-a-language.md))
- [x] Follow mode for a session's output, on at first and turned off and on with a key
      (asked for by the owner on 2026-12-16) (done 2026-12-16: `C-c d f`;
      [Following the output](docs/site/debugging.md#following-the-output))
- [x] The debugging panel worked by the keyboard: going to it and back, its sections and
      rows, and its steps as single keys (asked for by the owner on 2026-12-16) (done
      2026-12-16: [In the panel](docs/site/debugging.md#in-the-panel))
- [x] A key that shows the session's output in a pane docked at the bottom, and puts it
      away (asked for by the owner on 2026-12-16) (done 2026-12-16: `C-c d O`, the console
      sharing the pane; [The pane at the bottom](docs/site/debugging.md#the-pane-at-the-bottom))

Design: [docs/m16-debugging-plan.md](docs/m16-debugging-plan.md). Built ahead of the rest
of M26, at the owner's request on 2026-12-01.

**Done when:** a Rust program and one in another language can be debugged from
launch to exit; a hung adapter does not affect editing; reconnecting a client
restores the session view.

#### M11 — Org features

**Goal:** the most used parts of Org mode, delivered in phases.

**Risk:** full Org compatibility is very large. Treat each phase as its own release,
and list the supported syntax explicitly.

- [ ] Phase 1: outlines, folding, links, TODO states, tags
- [ ] Phase 2: tables, timestamps, agenda (the agenda of states and dated headings is built, with notes and Org files read by one parser: [Agenda and deadlines](docs/site/agenda.md); tables, Org's own timestamp editing and its agenda views and properties are not)
- [ ] Phase 3: code blocks and execution, export, capture

**Done when:** each phase round-trips its sample files without altering unrelated text.

### M31 — LSP touch-ups

**Goal:** the parts of [M5](#m5--lsp) that could not be built when it was, each waiting
on something outside it. Moved here on 2026-12-01 so that M5 could close.

- [x] Files a project holds followed, so that servers hear of watched files and
      capabilities registered and dropped while running are taken (done 2026-12-04, see
      [Files that change on disk](docs/site/language-servers.md#files-that-change-on-disk);
      the `notify` crate, which the owner agreed; tested with a fake server in
      `vyne-server/tests/language.rs`; known limits: a registration's `documentSelector` is not
      honoured, and dynamic registration of text synchronisation is accepted but not acted on)
- [ ] Partial results for the questions put to servers (when an installed server sends them)
- [ ] Notebook documents (wait for Vyne to edit notebooks)
- [ ] Semantic tokens of a range (when an installed server offers them without whole
      documents too)
- [x] Inline values (done 2026-12-04, see [Debugging](docs/site/debugging.md#inline-values): a stop writes the frame's locals at the ends of the lines near it, until the program runs on)
- [ ] Colours in a document, as Vue's server offers (wait for the view to carry a colour
      of its own)
- [ ] Inline completion (when a server that offers it is installed)
- [ ] Formatting several ranges at once (waits for a way to select several)
- [ ] Asking servers for the diagnostics of the whole workspace (waits for the result
      lists of M28)
- [ ] Showing text a server provides (when an installed server offers it)
- [x] Asking each server in turn, and for each kind of change, before files are made,
      renamed or deleted, and telling a server only of the files its registered filters
      match (2026-12-03; tested with fake servers in `vyne-server/tests/language.rs`)
- [x] Debug lenses (done 2026-12-04, see [From a code lens](docs/site/debugging.md#from-a-code-lens):
      `rust-analyzer.debugSingle` is announced, the build runs as a compilation and only its
      success starts `lldb`; tested with a scripted build and adapter in
      `vyne-server/tests/debug.rs`, and once for real with `lldb-dap`)
- [x] Running the default configs of Python, shell, HTML and CSS (done 2026-12-04, see
      [What you need](docs/site/language-servers.md#what-you-need): all four ran for real
      from their defaults. Pyright gave nothing until what it registers while running
      was taken (it asks for diagnostics by registering them after it starts); HTML's
      and CSS's find nothing unless given settings, which are now their defaults; shell's
      needs ShellCheck for diagnostics, and answers hover without it)
- [x] Every language there is a grammar for, about 200 as Helix and nvim-treesitter
      list them: a catalogue of each one's grammar source (for `install-grammar`, so
      none is compiled into Vyne), queries, major mode, file patterns, comment form and
      default language server, with a command that installs a grammar the first time
      its file is opened (asked for by the owner on 2026-12-03, and on 2026-12-06 to
      match Helix's catalogue: 314 modes and 280 grammars, each built and its queries
      loaded, written by `scripts/helix-catalogue.py`; Helix's queries are MPL-2.0,
      [0032](docs/decisions/0032-helix-languages.md); Mint and bovex have no grammar
      anywhere; these languages are not indented by their syntax and list no symbols)
- [x] Several language servers declared for a language, of which the one installed is
      started: for Python ty, pyrefly, basedpyright and pyright, in an order the user can
      change, with a setting to name one outright and to run more than one at once;
      the server list says which was picked and why (asked for by the owner on
      2026-12-06; `define-language-server-group!`, the settings `python-language-server`
      and `python-language-servers-together`, and `M-x list-language-servers`; other
      languages' alternatives are not declared yet)
- [x] A list of every language with its Tree-sitter grammar and language servers,
      saying whether each grammar is there and each server's program is installed, as
      `hx --health` does (asked for by the owner on 2026-12-06; `M-x language-health`,
      and `language-servers` for scripts)
- [x] `vyne health` in the terminal: every language with its grammar, language servers
      and debuggers, or one of them in full, those a user's init file or packages add
      marked as theirs, without a server running and without touching one (asked for by
      the owner on 2026-12-12; `M-x language-health` lists debuggers too)
- [x] Colour in pickers: each row's parts told apart by faces in the window and the
      terminal (kind, directory, line and column, code, Git state, what matches), and
      `Go to:` places relative to the project, in columns (asked for by the owner on
      2026-12-12)
- [x] Opened as an app, the server has the environment of the user's login shell, so that
      it finds the language servers, debuggers and other programs a terminal does; a
      language server whose program is missing is said to be, by name (reported by the
      owner on 2026-12-12)

**Done when:** each item above is built, or the owner has dropped it.

### M50 — Chosen features and toolkit

**Goal:** the features the owner chose on 2026-12-17 from a list of what would fit Vyne, and a
full-fledged plugin UI toolkit. Each works with the keyboard alone and in the window and the
terminal.

- [x] Test runner: the test at point, the file's or the project's, rerun and rerun the failed,
      a results panel with links to failures and a status chip; runners for cargo, pytest,
      go, vitest/jest and dart, more with `define-test-runner!` (done 2026-12-17, see
      [Running tests](docs/site/testing.md); only cargo's output parser is tested against
      real output)
- [x] Local history: a snapshot of a file at each save, browsed, diffed and restored (done
      2026-12-17, see [Local history](docs/site/local-history.md); `C-x v H`; files over
      ssh are not kept)
- [x] Session restore: the windows, buffers and workspaces of the last session (done
      2026-12-17, see [Sessions](docs/site/sessions.md); `C-x t R`, `C-x t S`, `C-x t F` and the
      setting `session-restore`; named sessions and dired buffers are not kept)
- [ ] Breadcrumbs and sticky scroll from Tree-sitter
- [ ] Focus mode
- [ ] Regexp builder with live matches
- [x] HTTP client for `.http` files (done 2026-12-17, see [HTTP client](docs/site/http-client.md)):
      requests sent in a task and shown in a panel, environments from
      `http-client.env.json` and `.env`/`.env.NAME` files, `{{$processEnv X}}` and
      `{{$env.X}}`, `C-c C-n` writes a sample environment file, urlencoded and multipart
      bodies with `< ./file`, `C-c C-v` and a lens make a value a variable, each response
      kept masked in `.http-responses` with a history that shows and compares them, and
      OAuth 2.0 (client credentials, password, authorization code with PKCE through the
      browser and a listener on `127.0.0.1`, device authorization, refresh) with tokens in
      memory only
- [ ] UI toolkit: public components and faces, full keyboard use with a focus ring, mouse
      parity in the terminal, free-form drawing and charts, and composing one's own
      components
- [ ] Window layouts: rotate, flip and transpose the windows of a frame, and swap two
      windows, keeping each window's buffer (from Emacs 31) (S)
- [x] Repeat maps: after a command in one, its next keys work alone, such as `o` after
      `C-x o`, for moving between and resizing windows and undo; maps defined in Scheme
      (from `repeat-mode`) (S–M) (done 2026-12-17, see [Repeat maps](docs/site/repeat-maps.md); the hint is the echo area's, shown with the keys the map takes)
- [x] Wrapped lines keep their indentation: with wrapping on, the rest of an indented line
      or list item starts at its indent (from Emacs 30's `visual-wrap-prefix-mode`) (S)
      (done 2026-12-17, see [Long lines](docs/site/themes.md#long-lines))
- [x] Editable reference lists: edit the language server's references in their list and
      apply them to the files, as project search results do (from Emacs 31's xref) (M) (done 2026-12-17, see
      [Editing references](docs/site/project-search.md#editing-references))
- [x] `fold-cycle`: one key cycles all folded, one level, all open (from Emacs 31's
      `hs-cycle`) (XS)
- [ ] A start for newcomers: choose Emacs or Evil keys and a theme on the start screen;
      finishes M26's selectable presets (from Emacs 31's newcomer presets; no Helix
      preset) (M)

Chosen on 2026-12-17 from Emacs 31 and Neovim 0.11 to 0.14:

- [x] Fill a paragraph one sentence per line, and `unfill-paragraph` (Emacs 31) (XS)
- [x] Paste reindented to fit the code around it (Neovim `:iput`, Emacs
      `electric-indent-actions`) (S)
- [x] Delete duplicate lines in the region or buffer (Neovim `:uniq`) (XS)
- [x] `C-w` with no region kills the word before the cursor (Emacs `kill-region-dwim`) (XS)
- [x] `other-window-backward` on `C-x O` (Emacs 31) (XS) (done 2026-12-17, see [Windows](docs/site/windows.md); Evil has `C-w W`)
- [ ] Split and merge tabs: move a window into a new tab, merge two tabs (Emacs 31
      `split-tab`, `merge-tabs`) (S)
- [x] Recent keys: a buffer of the last keys and the commands they ran, updating as keys
      are pressed (Emacs `view-lossage`) (XS) (done 2026-12-17, see
      [Recent keys](docs/site/recent-keys.md); `C-h l`)
- [x] The same file in a sibling worktree or project (Emacs 31
      `project-find-matching-buffer`) (S) (done 2026-12-17, see
      [The same file elsewhere](docs/site/projects.md#the-same-file-elsewhere); `C-x p m`)
- [x] Diagnostics drawn on their own line under the code, pointing at the column (Neovim
      `virtual_lines`, Flymake `fancy`) (M) (done 2026-12-17, see
      [Diagnostics](docs/site/language-servers.md#diagnostics); wide characters and wrapped
      rows are not exact in the column)
- [x] Diagnostics of the whole project from language servers, into the diagnostics list
      (Neovim `workspace_diagnostics`) (M) (done 2026-12-17, see
      [Everything wrong](docs/site/formatting.md#everything-wrong))
- [x] Fold markers in the gutter, the count of hidden lines, and folding by indentation
      where there is no grammar (Emacs 31 hideshow) (M) (done 2026-12-17, see
      [Folding](docs/site/syntax.md#folding); markers are off unless `fold-markers` is set)
- [x] Folds made by hand, from the region, a number of lines, or Evil's `zf` with a motion
      or selection; remembered when opened, nested, forgotten with `zd` and `zE` (asked for
      and done 2026-12-19, see [Folding by hand](docs/site/syntax.md#folding-by-hand); not
      saved between sessions)
- [x] Every place of a symbol highlighted while its new name is typed (Neovim 0.12) (XS)
      (done 2026-12-17, see [Other uses of a name](docs/site/language-servers.md#other-uses-of-a-name))
- [x] Jump between shell prompts in the embedded terminal by OSC 133 marks (Neovim 0.11)
      (S)
- [x] Revert the diff hunk at the cursor, or keep only it (Emacs 31
      `diff-revert-and-kill-hunk`, `diff-delete-other-hunks`) (S)
- [x] What this branch has that its upstream or main lacks (Emacs 31
      `vc-diff-unintegrated`) (S)
- [x] "Process exited" with the exit code in a terminal's buffer and status line when its
      program ends (Neovim 0.12) (XS)

**Done when:** each item above is built, or the owner has dropped it.

## 4. Requirement coverage

| Requirement (INSTRUCTIONS.md) | Milestone |
|---|---|
| Emacs-based text editor in GPUI | M1, M25, M2, M24 |
| Buffers and windows | M1, M24 |
| Directory editor like dired | M3 |
| Configurable in Scheme | M1, M2 |
| Every action a Lisp function, state machine | M1, M2 |
| Client-server | M1 |
| LSP with default and extra config | M5 |
| Tree-sitter | M4 |
| Package manager from source control | M8 |
| Compilation mode | M7 |
| Major and minor modes with keybindings | M2 |
| Evil, Emacs, Helix keybindings | M1 (basic Emacs), M29 (Evil), M26 (part M6, Helix) |
| Git and JJ | M27 (basic Git, such as change indicators); M26 (part M9, the Magit-like interface) |
| Features and modes in Scheme over a Rust core (added) | M1 onwards (section 1.9) |
| Merge editor (added) | M26 (part M9) |
| Forge integration and code review (added) | M26 (part M21) |
| Transient menus as a built-in interface (added) | M2; used by M26 (part M9) |
| Rules in Scheme for where buffers open (added) | M2; one display function for commands from M1; workspaces as a target in M18 |
| Panels and popups for chosen buffers (added) | M2 |
| Embedded browser and image viewing | M12 |
| Org mode features, as a Steel package (owner) | M26 (part M11) |
| External commands and AI agents on the server | M10 |
| Font configuration (added) | M14; groundwork in M1 |
| Configuration of the entire UI (added) | M14; groundwork in M1 |
| Plugin-built UI without a webview (added) | M20; groundwork in M1 |
| Theming, with popular open-source themes built in and Zed theme import (added) | M14; groundwork in M1 |
| Linting (added) | M5 diagnostics, M26 (part M15) |
| Formatting (added) | M5 LSP formatting, M26 (part M15) |
| Debugging (added) | M26 (part M16) |
| Command menu of interactive functions (added) | M2 |
| Which-key (added) | M2 |
| Recently used order in the minibuffer (added) | M2 |
| Prompt history saved between runs (added) | M2 |
| Icons for kinds of entry in the minibuffer (added) | M2 |
| Incremental search with `C-s` and `C-r` (added) | M1; preset bindings in M29 (Evil) and M26 (part M6, Helix) |
| Imenu symbols in the command menu (added) | M4, M5 |
| Eldoc-like documentation buffer (added) | M2, M5 |
| Message area and messages buffer (added) | M1, M25, M2, M24 |
| Help under `C-h` for every function (added) | M2 |
| Example usage for every function in help (added) | Examples from M1; help in M2 |
| Font lock on text from Scheme (added) | M14 |
| Current-line highlight customizable from Scheme (added) | M14 |
| Project search and replace with editable results (added) | M17 |
| Results as a multibuffer with file headers and tree-sitter context (added) | M17 |
| Visual design scheme (added) | [Design scheme](docs/design/design-scheme.md); M25, M24, M14, M18 |
| Status line and tab line (added) | M18 |
| Workspaces (added) | M18 |
| Projects, as in `project.el` (added) | M19 |
| Shared Scheme definitions (added) | M0 decision, M1, M2 |
| Rope text storage like Zed's (added) | M0 decision, M1 |
| Documentation pages, architecture notes and function reference (added) | Every milestone |
| Multithreaded by default (added) | Section 1.3; M0 onward |
| Terminal UI, later phase (added) | M13; protocol groundwork in M1 |
| Embedded terminal using Ghostty or Rex (added) | M22 |
| Editing files over SSH, as TRAMP does (added) | M23 |
| UI built from the owner's design (added) | Section 1.10; every milestone with an interface |
| Vyne Board: agent sync and a kanban in the one binary (added and approved 2026-12-02) | M32 to M49; [spec](docs/board/CLAUDE.md) |
| Vyne Board rewritten: a master agent and a swarm of workers on a goal graph, all outliving Vyne (asked for 2026-12-17) | M51 to M57; [plan](docs/board/graph-plan.md) |

## 5. Main risks

| Risk | Response |
|---|---|
| Scheme runtime pauses or stalls undermine multithreading | M0 spike with a fallback before any API is written |
| Every key press runs Scheme, so a slow collection or runtime bug hurts basic editing | Latency measured in M1 ([decision 0009](docs/decisions/0009-features-in-scheme.md#latency)), though CI does not measure it; keep `C-g` in the core, record any Rust exception |
| GPUI is pre-1.0 and taken from a moving branch | Move the locked commit deliberately, isolate in `vyne-gui` |
| Steel's multithreaded collector has more bugs | Heap soak in tests; fall back to one Scheme thread |
| Concurrent edits corrupt or surprise | Single writer, versioned transactions, per-author undo, randomized tests |
| A plugin UI API that cannot change later | Versioned schema, capability negotiation, try it on built-in panels before calling it stable |
| Scope (Git/JJ, Org) swamps the editor | Phase them; core usability comes first |
| Embedded browser platform limits | Scheduled late, early feasibility check |
| Packages and agents run untrusted actions | Permissions for agents, pinned versions and safe start mode for packages |
| Forge actions are public and hard to take back | Nothing sent unasked, drafts kept, secrets only in the keychain |
| The terminal library brings a second toolchain and C code | Spike with pinned, offline builds; keep `unsafe` in one crate |
| A dropped connection damages a remote file | Atomic replace, keep the buffer, test with a failing transport |
| The board engine keeps the server running, or slows it down | Engine work on its own threads; the server quits as before when no agent is connected and background sync is off |
| Agents' and the orchestrator's output is untrusted | Validated in `board-sync`; agents write only in their deliverable's worktree; importing is read-only |

## 6. Not in scope

Not requested: a Vyne server reached over the network (editing remote files over SSH is
M23; Vyne Board's MCP endpoint over HTTP listens on `127.0.0.1` only, M46), collaborative editing between users,
Emacs Lisp compatibility.
