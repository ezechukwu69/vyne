# Vyne project plan

Source of requirements: [INSTRUCTIONS.md](INSTRUCTIONS.md), plus two added requirements:
**Vyne is multithreaded by default, unlike Emacs**, and **a terminal UI follows in a
later phase.** Font and entire-UI configuration were added to INSTRUCTIONS.md on
2026-11-28, followed by linting, formatting and debugging, shared Scheme definitions,
a rope for text storage like Zed's, documentation for every feature, a command
menu of interactive functions, project search and replace, a design scheme, status
line and tab line, workspaces, projects, incremental search, imenu, an eldoc-like
display, a message area, `C-h` help, plugin-built UI without a webview, theming
with import of Neovim, Zed and Emacs themes, a merge editor, transient menus, and
forge integration with code review, the rule that features and modes are written
in Scheme over a Rust core, an embedded terminal, editing files on other machines
over SSH, rules in Scheme for where particular buffers open, and example usage for
every function, shown in help, with help previewed from the lists. The owner has also
provided a design for the look and feel (section 1.10).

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

Web pages are plain Markdown with relative links and an index at `docs/site/index.md`,
so GitHub Pages can publish them later. Choosing a site generator and publishing are
separate, later steps. Decisions that cut across features stay in `docs/decisions/`.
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
| `vyne-gui` | GPUI client |
| `vyne-tui` | Terminal client, added in M13 |
| `vyne-cli` | Starts or attaches to a server, runs commands |

Later subsystems (LSP, syntax, VCS and so on) get their own crates when they start.

- Transport is a local Unix socket, accessible only to its owner. No network listener.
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
definitions. It needs four patches, which Vyne carries until upstream fixes the
bugs. The record lists the rules the host must follow and the open risks: further
heap bugs, long worst-case pauses, and redefinition not reaching earlier callers.

Keep editor state in Rust. If heap corruption appears again, fall back to using the
shared engine from a single Scheme thread, and tell the owner, because Scheme would no
longer run concurrently.

### 1.6 GPUI dependency — Decided in M0

[Decision 0002](docs/decisions/0002-gpui.md): official GPUI from the `main` branch of
<https://github.com/zed-industries/zed>, with the commit recorded in `Cargo.lock`. It
needs Rust 1.100 or newer. `gpui-component` and `gpui-wry` build on a third-party
package and cannot be used, so Vyne builds its own widgets. Keep all GPUI types inside
`vyne-gui`.

### 1.7 Other choices — to confirm when first needed

| Need | Starting choice |
|---|---|
| Text storage | `ropey` 2 ([0003](docs/decisions/0003-text-rope.md)) |
| Syntax | `tree-sitter` |
| LSP types | `lsp-types` |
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
- An exception needs a reason that was measured or a thing Scheme cannot do, recorded
  in the decision.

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

| # | Milestone | Size | Depends on |
|---|---|---|---|
| M0 | Spikes and foundations | M | — |
| M1 | Concurrent core and first editor | XL | M0 |
| M2 | Scheme, modes and keymaps | L | M1 |
| M3 | Directory editor | M | M2 |
| M4 | Tree-sitter | M | M2 |
| M5 | LSP | L | M2, M4, M19 |
| M6 | Evil and Helix keybindings | L | M2, M4 |
| M7 | Processes and compilation mode | M | M2 |
| M8 | Package manager | M | M2, M7 |
| M9 | Git and JJ | XL | M4, M7 |
| M10 | External commands and AI agents | L | M2, M7 |
| M11 | Org features | XL | M4, M6, M7 |
| M12 | Images and embedded browser | L | M2, M24 |
| M13 | Terminal UI | L | M2, M24 |
| M14 | Fonts and UI configuration | L | M2, M24 |
| M15 | Linting and formatting | M | M2, M5, M7 |
| M16 | Debugging | XL | M2, M7 |
| M17 | Project search and replace | L | M2, M7, M19 |
| M18 | Status line, tab line and workspaces | L | M2, M19, M24 |
| M19 | Projects | M | M2, M3 |
| M20 | Plugin user interface | XL | M2, M14, M18 |
| M21 | Forges and code review | XL | M9 |
| M22 | Embedded terminal | L | M2, M7, M24 |
| M23 | Remote files over SSH | XL | M2, M3, M7 |
| M24 | Graphical client | L | M2 |

Numbers give the suggested order, except for milestones added later: M24, the graphical
client moved out of M1, should follow M2 directly, M14 should follow M24, M19 should
follow M3 and come before M5, M18 should follow M19, M15 should follow M5, M16 can start
once M7 is done, and M17 needs M7 and M19. After M2, the M3, M4, M7 and M24 tracks can
run in parallel, with M14 after M24. The panels of M9 and M16 should be built from M20's
elements; one that comes first moves its panels onto them later.
M21 follows M9, and uses its diff views. M22 can start once M7 is done, and M23 once
M3 and M7 are.

**Progress (2026-11-28):** M0 and M1 are done and merged into `main`. M0's
[manual checks](docs/decisions/README.md), with a real input method and of the embedded
browser, are still outstanding. No later milestone has started; M2 is next in the
suggested order.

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
[M24](#m24--graphical-client), modes to M2 and interface elements to M20.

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
      ([decision 0002](docs/decisions/0002-gpui.md)) (the position is kept and sent; no
      client draws part of a line yet)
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
      drawn](docs/features/style.md#faces); no client draws with a style yet, so this
      is untested against one that does)
- [x] The view protocol has room for a versioned, extensible tree of UI elements,
      with clients declaring which kinds they support (groundwork for M20) (nothing
      makes any element but one text window yet, so trees are tested on ones built by
      hand; elements have no identity and send nothing back, which is M20's)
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
      which stretches to highlight and the command-line client prints their places, so
      nothing colours them until the graphical client does; the search's behaviour is in
      Rust, not Scheme)
- [x] Message area below the windows for short feedback and errors, which never takes
      focus, and a messages buffer that keeps their history (in the core and the view,
      and shown by the command-line client; drawing it in the graphical client comes with
      that client)
- [x] Autosave and crash recovery, for buffers with a file
      ([how](docs/features/recovery.md); tested by killing a server, not by cutting
      power; `*scratch*` is not covered)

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
  ([notes](docs/features/scheme-runtime.md)).

### M2 — Scheme, modes and keymaps

**Goal:** open the Scheme the editor is written in to users: modes, hooks, live
changes and the completion interface.

**Risk:** calling through Scheme may be too slow for primitive edits such as
inserting a character. Measure it here; if it misses the budget, optimize the
dispatch path rather than bypass the registry.

- [ ] Measure garbage collection pauses with realistic commands before the API grows
- [ ] Redefining a function takes effect for existing callers
- [ ] Extend M1's host API to tasks, to searching text and to reading other buffers,
      and make it stable enough for users' code
- [ ] Init file, live evaluation, error reporting that does not kill the server
- [ ] Async tasks and cancellation from Scheme
- [ ] Major and minor modes, hooks, layered keymaps, with the modes of M1's features
      written in Scheme
- [ ] Buffer display rules in Scheme, like Emacs `display-buffer-alist`: users say in
      their init file where particular buffers open. A rule matches by buffer name,
      name pattern, major mode or a Scheme predicate, and chooses the current window,
      a window already showing the buffer, another window, a split with a direction
      and size, or a panel kept at one edge of the frame; whether it takes focus; and
      what closing it restores. The first matching rule wins, the editor's defaults
      are rules that users can override, a client too small for a rule falls back
      predictably, and a buffer raised by a background task never takes focus. Files
      being opened, the buffer a window shows after its buffer is killed and the buffer
      `write-file` asks about, which the core shows by itself since M1, go through the
      same rules without one session waiting on another's script
- [ ] Interactive marking, like Emacs `(interactive)`: a function declares that users
      can call it and how to read each argument (buffer, file, number, choice and so
      on). Unmarked functions stay callable from Scheme but are not offered to users
- [ ] The completion interface of section 1.4 as a Scheme API: candidate sources,
      annotations, preview, actions, history, matching styles (M1's prompt matches in
      Rust) and export
- [ ] Command menu in the style of Vertico: every interactive function in a vertical,
      filterable list, with history and recent commands first, prompting for arguments
- [ ] Annotations in the style of Marginalia beside each entry: keybinding, category
      and the first line of its description; other completion lists (files, buffers,
      settings) can supply their own annotations
- [ ] Help under `C-h`, able to inspect every function the editor has, whether written
      in Rust or Scheme and whether interactive or not: describe function, key,
      variable or setting, mode and symbol at point; search by name and description
      (apropos); list the keybindings in effect; jump to a definition's source
- [ ] Help for a function shows its example usage. The form that declares a documented
      function, for the editor's own code, users and plugins, requires one; a function
      made with a plain `define` has none, and help says so
- [ ] Help is previewable: in the command menu and the `C-h` lists, the highlighted
      entry's help, with its example, is shown beside the list while moving through
      it, without opening a help buffer or losing the place in the list
- [ ] Help opens in a help buffer with links between entries and back and forward
- [ ] Eldoc-like documentation at the cursor: signature and description of the Scheme
      function being typed, shown in the message area, with the full text in a
      documentation buffer on request; sources are pluggable
- [ ] Message and documentation display callable from Scheme
- [ ] Transient menus (section 1.4): prefix commands that open a panel of grouped
      keys; switches and options that stay set while the menu is open; actions that
      receive them; nested menus and going back; `C-g` to leave; help for any entry
- [ ] Transient arguments can be saved as defaults and recalled from history
- [ ] Define and change transient menus from Scheme, including adding entries to a
      built-in menu; every entry carries a description
- [ ] Transient menus work from the keyboard in the GUI and the terminal client
- [ ] API version number

**Done when:** every function can be found and described from `C-h`, and one without a
description or without an example that runs fails CI; moving through a help list
previews each entry's help; the command menu lists exactly the functions marked interactive,
including ones defined or redefined at runtime, in the GUI and (from M13) the
terminal; a menu with switches, options and actions can be defined entirely in
Scheme; a rule in the init file changes where a buffer opens, whichever command shows
it; every key-bound action resolves to a Scheme command; a mode with its
own keymap can be written without Rust changes; a script in an infinite loop can be
interrupted, and while a background script runs, typing meets the budget of section 2
at the 99th percentile.

### M3 — Directory editor

**Goal:** manage files from inside the editor, as in dired.

**Risk:** applying edited file names can destroy data, for example with swaps,
collisions or a directory that changed on disk since it was listed.

- [ ] Dired-style major mode: navigate, mark, copy, move, delete, rename
- [ ] Edit file names as text and apply the changes after a preview
- [ ] Async listing and file operations, filesystem watching

**Done when:** a very large directory lists without blocking input; destructive
operations ask for confirmation; partial failures are reported per file.

### M4 — Tree-sitter

**Goal:** structural understanding of code without blocking typing.

**Risk:** grammars are native code that must be built and loaded, and their quality
and versions vary.

- [ ] Incremental parsing on workers, against snapshots
- [ ] Highlighting, indentation, folding, structural selection
- [ ] Grammar configuration in Scheme
- [ ] Imenu: list the code symbols of the buffer (functions, types, headings and so
      on) as a hierarchy in the command menu (M2), with annotations, grouping by kind,
      preview while moving through entries, and jump on selection; symbol queries per
      language are configurable

**Done when:** typing in a large file never waits for a parse, and highlights from
old versions are discarded or adjusted.

### M5 — LSP

**Goal:** language intelligence that works with little setup.

**Risk:** servers differ in behaviour, and keeping document versions and position
encodings in step with concurrent edits is error-prone.

- [ ] Client with process supervision and restart
- [ ] Default configs for common languages, overridable and extendable in Scheme
- [ ] Diagnostics, completion, hover, go to definition, references, rename,
      formatting, code actions
- [ ] Several servers per buffer
- [ ] Imenu uses the language server's symbols when available and falls back to
      tree-sitter; the same menu searches symbols across the project
- [ ] Eldoc source from hover and signature help: one line in the message area and
      full text in the documentation buffer, updated after a short idle delay,
      discarding replies for an old cursor position

**Done when:** rust-analyzer and at least two other servers work from default
configs; a hung server does not affect editing; edits computed from stale versions
are rejected.

### M6 — Evil and Helix keybindings

**Goal:** let users choose Emacs, Evil or Helix editing.

**Risk:** Evil and Helix have large behaviour surfaces and opposite selection
models. Publish the supported subset.

- [ ] Selectable presets: Emacs, Evil, Helix
- [ ] Evil: states, operators, motions, text objects, registers, macros
- [ ] Helix: selection-first editing, multiple cursors, tree-sitter selections
- [ ] Mode-specific bindings for each preset

**Done when:** presets switch at runtime and each passes a scripted editing suite.
Later modes ship bindings for all three presets. Emacs bindings grow in every
milestone.

### M7 — Processes and compilation mode

**Goal:** run external programs and navigate their errors.

**Risk:** fast output can flood the core thread, so it needs batching and
backpressure.

- [ ] Process API in Scheme: spawn, stream, signal, kill
- [ ] Compilation mode: streamed output, ANSI colors, error parsing, jump to source,
      recompile

**Done when:** a command producing heavy output stays responsive and can be killed
along with its child processes.

### M8 — Package manager

**Goal:** share and reproducibly install extensions from source control.

**Risk:** packages run arbitrary code, and publishing them freezes the Scheme API
earlier than is comfortable.

- [ ] Fetch packages from source control; manifest and lockfile pinned to commits
- [ ] Install, update, remove, rollback
- [ ] Dependency resolution, load order, API version compatibility check
- [ ] Clear warning that packages run arbitrary code

**Done when:** a lockfile reproduces the same setup on a clean machine, and a broken
package can be disabled from a safe start mode.

### M9 — Git and JJ

**Goal:** Magit-like version control with readable diffs.

**Risk:** very large scope; parsing command output can break across tool versions,
and partial staging can corrupt the index if patches are wrong.

- [ ] Shared VCS interface that still exposes what differs between the two
- [ ] Status buffer, log, diff views with syntax and word-level highlighting
- [ ] Git: stage and unstage by file, hunk and line
- [ ] JJ: describe, new, split, squash
- [ ] Commit, branch or bookmark, checkout, worktrees or workspaces
- [ ] Push, pull, fetch, rebase
- [ ] Git and JJ actions and their options offered through transient menus (M2)
- [ ] Merge editor for conflicts: base, both sides and the editable result shown
      together with word-level differences; take either side, both or neither for
      each conflict or the whole file; move between conflicts; undo; mark resolved
      and continue the merge or rebase
- [ ] Merge editor handles conflicts that are not plain text edits (renamed, deleted,
      binary files), shows JJ conflicts, and can be started as Git's merge tool
- [ ] Nothing is written as resolved without being asked for, and conflict markers
      left in a result are reported first

The owner's design shows the merge editor (section 1.10): check these items against that
screen before building it.

Suggested order: Git status, diff, stage and commit; then the rest of Git and the
merge editor; then JJ.

**Done when:** a normal day of work on this repository needs no external VCS tool,
including resolving a conflicted merge and rebase in the merge editor, and large diffs
load without blocking input.

### M10 — External commands and AI agents

**Goal:** let outside programs and agents drive the server safely.

**Risk:** running commands or Scheme amounts to shell access. Permissions limit
cooperating clients; they are not a sandbox against other processes run by the same
operating system user.

- [ ] Documented command API over the protocol, with discovery and typed arguments
- [ ] `vyne-cli` evaluation and command invocation for outside callers
- [ ] Per-client permissions: read, edit, run processes, evaluate Scheme
- [ ] Authentication, audit log, rate limits
- [ ] Agent edits are attributed, reviewable and undoable as a unit
- [ ] Optional MCP adapter

Until M10 the socket supports only Vyne's own clients. From M10, outside callers
default to read-only.

**Done when:** an external process can edit a buffer while the user types in it,
without lost edits, and cannot exceed its granted permissions through the API.

### M11 — Org features

**Goal:** the most used parts of Org mode, delivered in phases.

**Risk:** full Org compatibility is very large. Treat each phase as its own release,
and list the supported syntax explicitly.

- [ ] Phase 1: outlines, folding, links, TODO states, tags
- [ ] Phase 2: tables, timestamps, agenda
- [ ] Phase 3: code blocks and execution, export, capture

**Done when:** each phase round-trips its sample files without altering unrelated text.

### M12 — Images and embedded browser

**Goal:** view images and web pages inside editor windows.

**Risk:** official GPUI embeds native views on macOS only, so Linux and Windows need
another approach ([decision 0005](docs/decisions/0005-embedded-browser.md)). The editor
must also keep the keys it needs while the web view has focus.

- [ ] Image viewing (lower risk, ship first; can be pulled forward)
- [ ] Embedded browser

The webview lives in the GUI client; the server only tracks its logical state.

**Done when:** images display in a window; the browser works on macOS inside a
window split with its platform limits documented.

### M13 — Terminal UI

**Goal:** use Vyne from a terminal, attached to the same server as the GUI.

**Risk:** terminals differ in key reporting, colors and graphics support, so some
bindings and rich views will not work everywhere.

- [ ] `vyne-tui` client: text view, cursor, window splits, mode line, minibuffer
- [ ] Keyboard, mouse, paste and resize handling
- [ ] Color depth detection and theme fallbacks
- [ ] Text rendering or clear fallbacks for diffs, images and the browser
- [ ] Documented key alternatives where a terminal cannot report a binding

**Done when:** Vyne can edit its own source from a terminal; a GUI and a terminal
client attached to one server stay consistent; unsupported views say so instead of
failing. Running it over SSH on the server's machine uses the same local socket.

### M14 — Fonts and UI configuration

**Goal:** configure fonts and every visible part of the editor from Scheme, with
changes applying live.

**Risk:** a large settings surface is hard to keep consistent between the GUI and the
terminal client, and a bad configuration can leave the editor unusable.

- [ ] Fonts: family, size, weight, style, line height, ligatures and OpenType
      features, fallback fonts (CJK, emoji, symbols), per-face overrides, text
      scaling at runtime, listing installed fonts
- [ ] Themes: named faces and colours, light and dark, following the system
      appearance, themes shareable as packages (once M8 exists)
- [ ] User themes: write or change a theme in Scheme, build on another theme,
      override single faces, and preview and switch themes live from the completion
      interface
- [ ] Theme import from Zed, Neovim and Emacs: each becomes an ordinary Vyne theme
      file the user can edit, with a published mapping to Vyne's faces (including
      syntax and terminal colours) and a report of what could not be carried over
- [ ] Zed themes are JSON and are read directly. Neovim colour schemes (Lua or
      Vimscript) and Emacs themes (Emacs Lisp) are programs (proposed approach: run
      them in the user's own Neovim or Emacs, outside Vyne, and read the resulting
      colours; ask first, because this runs third-party code)
- [ ] Imported themes keep their author and licence notices; Vyne ships one only if
      its licence allows it
- [ ] Text area: cursor shape, colour and blink; line numbers and gutter;
      current-line highlight; wrapping; indent guides; whitespace; scrolling
- [ ] Frame and widgets: mode line and header line contents and layout, minibuffer
      and command palette placement, completion popups, tabs, split dividers,
      scrollbars, spacing and padding, showing or hiding each element
- [ ] Application window: title bar, decorations, opacity, background, initial size
- [ ] Defaults, then global, major mode, minor mode and buffer overrides; each
      setting is typed and documented
- [ ] Invalid settings are reported and ignored; a safe start mode skips user
      configuration
- [ ] A documented terminal behaviour for each setting (a terminal chooses its own
      font)

The server owns the settings and each client applies the ones it supports. Defaults
come from the [design scheme](docs/design/design-scheme.md).

**Done when:** every setting can be changed from the init file or at runtime without
a restart; GUI and terminal clients attached to one server each apply what they
support and say what they ignore; a broken theme or a missing font falls back to
defaults; a theme from each of Zed, Neovim and Emacs imports, applies and reports
what it dropped.

### M15 — Linting and formatting

**Goal:** check and format code with a language server or external tools, with
working defaults per language.

**Risk:** a formatter can rewrite a buffer the user is still editing, and running
tools configured by a project can execute that project's code.

- [ ] Formatter and linter registry in Scheme, with default configs for common
      languages, overridable and extendable
- [ ] Format a buffer or selection, on demand or on save, using LSP or an external
      tool, with several tools chained in order
- [ ] Apply results as minimal edits that keep selections and undo as one step;
      reject or rebase results computed from an old version
- [ ] Run linters on workers on save, on idle or on demand
- [ ] One diagnostics list for LSP and linters, showing each source, with
      navigation and quick fixes where the tool offers them
- [ ] Respect project configuration files, including EditorConfig
- [ ] Ask before running tools from a project the user has not trusted

**Done when:** Rust and at least two other languages lint and format from default
configs; a slow or hung tool never blocks typing or saving; a result from an old
version never overwrites newer edits.

### M16 — Debugging

**Goal:** debug programs inside the editor through the Debug Adapter Protocol.

**Risk:** adapters differ in behaviour, the interface is large, breakpoints must
follow edits, and launching a program runs code.

- [ ] Debug Adapter Protocol client with adapter supervision
- [ ] Default adapter configs for common languages, extendable in Scheme, and
      per-project launch configurations
- [ ] Launch, attach, restart and stop, optionally building first through
      compilation mode
- [ ] Line, conditional, log and exception breakpoints that follow edits and are
      saved with the project
- [ ] Continue, pause, step over, into and out
- [ ] Threads, call stack, variables, watches, debug console and program output
- [ ] Debug sessions live in the server and survive a client reconnecting
- [ ] Keybindings for all three presets, and defined terminal behaviour

**Done when:** a Rust program and one in another language can be debugged from
launch to exit; a hung adapter does not affect editing; reconnecting a client
restores the session view.

### M17 — Project search and replace

**Goal:** search a whole project with live results, and edit the matches in one buffer
to change the files, as with `consult-grep`, export and grep edit mode in Emacs.

**Risk:** writing edited results back can corrupt files, especially if they changed
after the search, are open with unsaved edits, or a replacement touches many of them.

- [ ] Live search in the command menu (M2): results update as you type, run on
      workers and are cancelled when the input changes
- [ ] Regular expressions and literal text, case options, file filters; ignore files
      are respected; unsaved buffer contents are searched
- [ ] Preview of the selected match, jump to it, next and previous match
- [ ] Export the results to a persistent results buffer that can be refreshed
- [ ] Edit mode for that buffer: edit matched lines directly, including with multiple
      selections; show pending changes
- [ ] Search and replace across the results, confirming each, by file or all at once
- [ ] Preview, then apply or discard; apply as versioned transactions with one undo
      for the whole operation; report and skip lines that changed since the search
- [ ] Keybindings for all three presets, and terminal behaviour

Whether to call the `rg` program or use its libraries is decided when the milestone
starts.

**Done when:** a search of a large repository stays responsive while typing; edits made
in the results buffer reach exactly the intended lines; a file changed after the
search is never overwritten; the whole replacement can be undone.

### M18 — Status line, tab line and workspaces

**Goal:** see the state of each window at a glance, switch buffers from tabs, and keep
separate sets of windows and buffers for separate tasks.

**Risk:** a slow status segment delays every frame, and workspace state shared between
several clients can surprise the user.

Appearance follows the [design scheme](docs/design/design-scheme.md).

- [ ] Status line per window, made of Scheme segments with a side and a priority;
      defaults for editing state, buffer, position, mode, diagnostics, version
      control, language server and task progress
- [ ] Segments update from events and cached values, never by doing work while painting
- [ ] Tab line per window: open, close, reorder, move to another window, modified
      mark, distinct names, preview tabs, overflow scrolling
- [ ] Workspaces: create, rename, switch, close and reorder; each keeps its window
      layout, buffer list and working directory; move a buffer between workspaces
- [ ] A workspace per project (M19) on demand, and a workspace bar
- [ ] Buffer display rules (M2) can send a buffer to a named workspace
- [ ] Save and restore workspaces across server restarts, tolerating missing files
- [ ] Each client chooses its workspace; define what two clients on one workspace see
- [ ] Commands marked interactive, keybindings for all three presets, and terminal
      behaviour

**Done when:** switching workspaces restores layout and buffers in both clients (the
terminal client from M13); workspaces survive a restart; a slow segment does not delay
typing.

### M19 — Projects

**Goal:** work with a project as a unit, covering what `project.el` does in Emacs.

**Risk:** detecting the wrong root misleads search, language servers and builds, and
project-local configuration can run untrusted code.

- [ ] Project detection from version control roots and marker files, with nested
      projects and manual overrides
- [ ] Known-projects list: add, switch, forget
- [ ] Find file, find directory and switch buffer within the project, respecting
      ignore files, indexed on workers
- [ ] Project commands: open the root in the directory editor, shell, run command,
      compile (M7), search and replace (M17), version control status (M9), kill all
      project buffers
- [ ] One project API used by language servers, formatters, debugging and the status line
- [ ] Project-local settings, with a trust prompt before running anything from them
- [ ] Extensible detection and command list from Scheme

**Done when:** opening any file in a repository finds the right root; finding a file in
a large project stays responsive; nothing from an untrusted project runs without
consent.

### M20 — Plugin user interface

**Goal:** plugins add their own panels, views and annotations that look and behave like
the rest of the editor, without a webview.

**Risk:** a UI vocabulary that is too small pushes plugins into workarounds, and one
that is too large is hard to keep stable and to reproduce in a terminal.

- [ ] Scheme API to declare elements, update them and handle their events, with a
      versioned schema and a documented compatibility policy
- [ ] Places: side and bottom panels, buffers made of elements, status and tab line
      items, popups anchored to text, context menu entries
- [ ] Elements: text with faces and icons, rows and columns, lists, trees and tables
      (virtualised for large data), buttons, toggles, text fields, selection lists,
      progress indicators
- [ ] Text decorations: highlights, gutter marks, inline and end-of-line text, clickable
      lines above code, hover content
- [ ] Images through the support from M12, once it exists; no free drawing
- [ ] Incremental updates, limits on size and update rate, and cancellation when the
      view closes
- [ ] Keyboard navigation and focus, accessible names, theming through named faces
- [ ] A plugin that errors or is unloaded leaves no elements behind
- [ ] Terminal behaviour for every element
- [ ] Examples, user documentation and a function reference

**Done when:** a sample plugin builds a tree panel with actions, a status item and
gutter marks that work in the GUI and in the terminal client (from M13); everything in
it can be operated from the keyboard; a plugin that stalls or floods updates does not
delay typing.

### M21 — Forges and code review

**Goal:** work with issues and pull requests and review code without leaving Vyne,
covering what Magit Forge and Forge-based review tools do in Emacs.

**Risk:** each forge's API differs and changes, and a mistake here is public: a wrong
comment, review or merge is seen by others at once.

- [ ] One forge interface, with GitHub first, then GitLab; others (Forgejo, Gitea)
      can be added from packages
- [ ] Sign in with a token or the forge's own command-line tool; store secrets in the
      system keychain, never in settings, buffers or logs
- [ ] Pull repositories' issues, pull requests, comments and notifications into a
      local store, readable offline, updated incrementally on workers with rate limits
      respected
- [ ] Lists with filters and search, and topics shown in buffers and from the Git
      status buffer, driven by transient menus
- [ ] Issues: create, edit, comment, label, assign, close and reopen
- [ ] Pull requests: create, check out, update, see checks, request reviewers, merge
      and close
- [ ] Code review in the diff view: comment on lines and ranges, reply to and resolve
      threads, keep a pending review and submit it as comment, approval or request for
      changes, and mark files as viewed
- [ ] Code suggestions: write one by editing the proposed code, and apply suggestions
      from others as commits, one or several at once
- [ ] Review comments stay attached to the right lines as the code changes, and
      outdated ones are marked
- [ ] Drafts survive restarts; a failed submission keeps the text
- [ ] Nothing is sent to a forge without the user asking; agents (M10) need permission
      to do so
- [ ] Text from a forge is treated as untrusted: it cannot run commands or fetch
      remote content on its own

**Done when:** a pull request for this repository can be created, reviewed with a
suggestion, updated and merged without leaving Vyne; cached topics can be read without
a network; a slow or unreachable forge never delays typing.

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

- [ ] Spike: build `libghostty-vt` from pinned sources with no network access on macOS
      and Linux; record the licences, toolchain, binding crate and `unsafe` boundary in
      a decision
- [ ] Terminal helpers in Rust: pseudoterminal, emulator and screen state on workers,
      with batching and backpressure; screen changes reach clients as view updates
- [ ] Terminal buffers: open, split, resize, scrollback, copy and paste, and ending
      the process
- [ ] Terminal mode in Scheme: keys go to the program without waiting for Scheme, one
      escape key reaches editor commands, and a copy mode moves like a buffer
- [ ] Colours from theme faces, cursor shapes, links, mouse, and the keyboard protocols
      programs ask for
- [ ] A program in the terminal cannot run editor commands or read the clipboard
      without permission
- [ ] The terminal client (M13) shows terminal windows
- [ ] Optional: list and attach to the sessions of an installed Rex
- [ ] Interface designed from the design scheme and shown to the owner first, as the
      design has no terminal screen

**Done when:** full-screen programs such as a pager or another editor work; a command
with heavy output does not delay typing; a client that reattaches sees the same
terminal.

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

- [ ] Remote file names, parsed in one place and accepted wherever a file name is:
      opening, saving, completion, recent files and the directory editor
- [ ] Connect with the system's OpenSSH, so the user's configuration, keys, agent and
      jump hosts apply; share one connection per host; ask for passwords and unknown
      host keys in the minibuffer; store no passwords and never weaken host key checks
- [ ] All remote work runs on workers with timeouts and cancellation
- [ ] Safe saving: replace atomically, keep permissions and ownership, notice changes
      made on the other machine, and keep the buffer when the connection drops
- [ ] Directory editor (M3) on remote directories
- [ ] From a remote buffer, processes and compilation (M7), search (M17), version
      control (M9) and the terminal (M22) run on that machine
- [ ] Other methods, such as `sudo` and containers, can be added by Scheme packages
- [ ] Autosave copies of remote files stay private on the local machine
- [ ] Names and contents from the other machine are untrusted: they cannot run
      anything locally

**Done when:** a file behind a jump host can be edited and saved; losing the network
during a save damages no file and loses no text; an unreachable host never delays
typing.

### M24 — Graphical client

**Goal:** draw Vyne in a window with GPUI, as in the owner's design. Moved out of M1 by
the owner (2026-11-28), because what it draws must be checked on a screen.

**Risk:** GPUI is pre-1.0, and nothing a headless test sees shows that the window looks
or feels right.

- [ ] GPUI client that draws text windows, cursors and interface elements; window
      splits, mode line and minibuffer are laid out by Scheme, as in the owner's design
      (section 1.10)
- [ ] Scheme functions for splitting, choosing and closing windows
- [ ] System clipboard: killing and yanking reach it, through messages between the
      server and the client
- [ ] Text is drawn with the server's themes and settings, which no client does yet
- [ ] Search matches are highlighted (the owner has yet to approve the `isearch` and
      `lazy-highlight` faces)
- [ ] The message area is drawn, and never takes focus
- [ ] The view's tree of elements is drawn, with the kinds the client supports declared
- [ ] A window starts part of the way down a line, as the view says
- [ ] Key press to paint is measured against the budget of section 2

**Done when:** Vyne's own source can be edited in the window; a graphical and a
command-line client on one server stay consistent; the owner has seen each screen.

## 4. Requirement coverage

| Requirement (INSTRUCTIONS.md) | Milestone |
|---|---|
| Emacs-based text editor in GPUI | M1, M2, M24 |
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
| Evil, Emacs, Helix keybindings | M1 (basic Emacs), M6 |
| Git and JJ | M9 |
| Features and modes in Scheme over a Rust core (added) | M1 onwards (section 1.9) |
| Merge editor (added) | M9 |
| Forge integration and code review (added) | M21 |
| Transient menus as a built-in interface (added) | M2; used by M9 |
| Rules in Scheme for where buffers open (added) | M2; one display function for commands from M1; workspaces as a target in M18 |
| Embedded browser and image viewing | M12 |
| Org mode features | M11 |
| External commands and AI agents on the server | M10 |
| Font configuration (added) | M14; groundwork in M1 |
| Configuration of the entire UI (added) | M14; groundwork in M1 |
| Plugin-built UI without a webview (added) | M20; groundwork in M1 |
| Theming, with Neovim, Zed and Emacs theme import (added) | M14; groundwork in M1 |
| Linting (added) | M5 diagnostics, M15 |
| Formatting (added) | M5 LSP formatting, M15 |
| Debugging (added) | M16 |
| Command menu of interactive functions (added) | M2 |
| Incremental search with `C-s` and `C-r` (added) | M1; preset bindings in M6 |
| Imenu symbols in the command menu (added) | M4, M5 |
| Eldoc-like documentation buffer (added) | M2, M5 |
| Message area and messages buffer (added) | M1, M2, M24 |
| Help under `C-h` for every function (added) | M2 |
| Example usage for every function in help, with preview (added) | Examples from M1; help and preview in M2 |
| Project search and replace with editable results (added) | M17 |
| Visual design scheme (added) | [Design scheme](docs/design/design-scheme.md); M24, M14, M18 |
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

## 6. Not in scope

Not requested: a Vyne server reached over the network (editing remote files over SSH is
M23), collaborative editing between users,
Emacs Lisp compatibility.
