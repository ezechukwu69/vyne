# CLAUDE.md — Vyne Board & Agent Sync (module of Vyne)

## What this is

**Vyne Board** is a module of **Vyne** (the GPUI app). It is a kanban for agent work, backed by a **sync engine** that hooks into every coding agent the user runs. That includes:

- **Vyne's own agents:** the ACP agent add-on, and terminal agents running inside Vyne.
- **External desktop agents:** Claude Code desktop, and the ChatGPT desktop app (which shares Codex's MCP config).
- **Terminal agents in separate terminals:** Claude Code, Codex, Gemini CLI, Copilot CLI, OpenCode, Amp, Goose, Aider, and any ACP agent.

All of these agents share one **knowledge store** per project. It records what's planned, what's in progress and who holds it, what's done, the decisions made, and the conventions. The engine syncs; it is **not a chat app**.

### Hard requirements

1. **One binary, one install.** The Vyne GUI, the board, the sync engine, the MCP server and the remote relay all ship in the single `vyne` executable. There is no separate daemon package, Node/Python runtime, or helper installer.
2. **The board launches directly.** *(Dropped 2026-12-17: the launcher entries were removed, and the board opens as buffers in the editor, from `vyne board` or a `vyne://board` link.)* It had its own entry in the OS launcher (Start menu, Dock/Launchpad, Linux app menu), labelled **"Vyne Board"**, which opens straight to the kanban. It also opens from Vyne's start screen and from `vyne board`.
3. **Sync keeps running when no window is open.** External agents can keep syncing after the user closes every Vyne window.
4. **Everything is configured in the UI.** That covers projects, remotes, agents, rules and the orchestrator.

---

## Single-binary design

### Process modes (same executable, chosen by subcommand)

| Invocation | What it does |
|---|---|
| `vyne` | Opens the Vyne main window (and starts the engine if it isn't running). |
| `vyne board [--project <id>]` | Opened the **Board window**, which was removed on 2026-12-17; the board comes back as buffers in the editor (M56, see `graph-plan.md`). |
| `vyne mcp [--project <id>]` | Stdio MCP relay. This command goes into every agent's MCP config. It connects to the running engine, or starts one headless if none is running. |
| `vyne hook <event>` | Hook entry point for agents with lifecycle hooks. It reads the event JSON from stdin, forwards it to the engine, and prints the response. |
| `vyne engine --background` | Runs the engine headless (its tray icon was removed on 2026-12-17). Normally started automatically; users rarely run this themselves. |
| `vyne relay --remote` | Runs on a remote host as the agents' MCP endpoint, and tunnels back to the desktop engine over SSH. |
| `vyne integrations install/uninstall/status` | Headless setup for the same actions as the UI, for scripting and CI. |

### Single-instance engine

- **One engine per user.** The first `vyne` process to start takes a lock (`$XDG_RUNTIME_DIR`/`%LOCALAPPDATA%`/`~/Library/Application Support`) and hosts the engine **in-process**. Its services are the store, sync, MCP endpoints and the orchestrator.
- **Later launches hand off.** Later `vyne`, `vyne board`, `vyne mcp` and `vyne hook` processes find the lock, connect over IPC (a Unix socket or Windows named pipe), and either ask the engine to open a window or relay their traffic. Their own process then exits, or stays a thin relay in the case of `mcp`.
- **The engine stays up.** Closing the last window does **not** stop the engine while any agent session is connected, or while "Keep syncing in background" is on (the default). (The tray icon that showed the session count was removed on 2026-12-17; M56's mode-line chip counts agents.)
- **The engine comes back on demand.** If the engine isn't running when an agent starts, `vyne mcp` / `vyne hook` launch `vyne engine --background` and connect to it. This is why agent configs always point at the `vyne` binary path, never at a separate server.
- **Engine endpoints:** IPC socket/pipe (for the GUI and relays), stdio through `vyne mcp`, and localhost Streamable HTTP MCP (for clients that only accept a URL). The HTTP endpoint is bound to `127.0.0.1` and needs a per-install token.

### Board launcher entry

*Removed 2026-12-17, with `vyne launchers`: kept as history. The `vyne://` scheme stays with the main app.*

| OS | How "Vyne Board" is registered |
|---|---|
| **Windows** | A Start-menu shortcut to `vyne.exe board` with its own icon and AppUserModelID, so it groups separately on the taskbar. Created by the installer, and repaired on first run. |
| **macOS** | A tiny `Vyne Board.app` inside `Vyne.app/Contents/Library/`, symlinked into `/Applications` on first run. Its executable is a stub that runs `../../MacOS/vyne board`, so there's still only one real binary. Also registers the `vyne://board` URL scheme. |
| **Linux** | Two `.desktop` files, `vyne.desktop` and `vyne-board.desktop` (`Exec=vyne board`), plus the `vyne://` scheme handler. |

Also:

- Vyne's **start screen** has an "Open Board" tile, along with recent projects, each of which opens straight to its board.
- The `vyne://board/<project>/<card>` deep links open a specific card. Desktop notifications for Needs You use these links.

### Build and packaging

- There is one Cargo workspace and one binary target, `vyne`. The board and engine are library crates linked into it, behind a cargo feature `board` that is on by default.
- MCP, the relay and the hooks are pure Rust (stdio, IPC, HTTP), with no external runtimes.
- **Remote hosts:** the engine uploads a matching `vyne` build to `~/.vyne/bin/` on the remote, and runs `vyne relay --remote` there. Builds are cached per target triple and checked against a hash. If the remote's OS/arch has no build, the UI says so.

---

## Core principles

- **No chat surface.** User→agent communication is structured only: deliverables, plan approval, answers to questions, and card actions.
- **The sync engine doesn't launch coding agents.** Agents pull work over MCP and hooks. *Vyne itself* may launch agents in its own terminals or through ACP, because that's Vyne's job, not the engine's. Those agents then sync like any other.
- **The orchestrator is the narrow exception.** It plans, assigns and suggests rules, with structured output only, and never edits code.
- **Rules beat the orchestrator.** The user's active rules always win.
- **The store is the source of truth.** All state changes go into the event log.

---

## Core concepts

| Concept | Meaning |
|---|---|
| **Project** | A name, a `Location` (local path, or remote + path), a default branch, and its connected agents. Shared with Vyne's own project model, not duplicated. |
| **Remote** | SSH config: host, port, user, auth, and an optional jump host. |
| **Agent** | A connected tool: `AgentKind`, `origin` (`VyneAcp` / `VyneTerminal` / `External`), version, integration status, and the models seen. |
| **Session** | A live agent session: agent, reported model, cwd/worktree, heartbeat, and origin. |
| **Orchestrator** | Backend (`VyneAcp` (default), `AgentSession`, or `DirectApi`), model, policy thresholds, and budget. |
| **Deliverable** | Title, description, acceptance criteria, tags, and an optional agent/model override. |
| **Plan** | Ordered `PlanItem`s, written by the orchestrator by default and approved in the UI. |
| **Card** | A plan, plan item or test scenario, with a stage, status, assignment, claim and steps. |
| **Assignment** | `{agent, model}`, a source (`Override` / `Rule(id)` / `Orchestrator`), the reason, confidence and alternatives. |
| **Rule** | A routing rule with an author (`User` / `Orchestrator`) and a status (`Active` / `Suggested` / `Rejected` / `Disabled`). |
| **Claim** | A session's lease on a card, kept alive by heartbeats. Overlapping files are flagged. |
| **Step** | A progress event: title, detail, kind (`edit`/`command`/`test`/`visual`), status, and an optional screenshot. |
| **Question** | A Needs You item raised by an agent or by the orchestrator. |
| **Knowledge entry** | `Decision`, `Convention`, `ImplementedFeature`, `ModuleNote` or `KnownIssue`, linked to cards and files. |
| **ImportCandidate** | An item found during the initial sync or a re-scan: its text, provenance (file:line / heading / commit / branch), fingerprint, proposed grouping, status and confidence. |
| **Worktree** | One per deliverable: `<project>/.vyne/worktrees/<slug>` on branch `deliv/<slug>`. |

### Card lifecycle

```
Queued → Assigned → Claimed/Ongoing ⇄ NeedsYou → Completed
                                    ↘ Failed (retryable)
Assigned → WaitingForAgent   (no live session matches the assignment)
Queued → NeedsYou            (orchestrator unsure: user picks)
```

The stages are **Plan → Build → Test**. An approved plan creates Build cards, a completed Build creates Test cards, and a failed Test can send its card back to Build. Build cards show what's being built and the steps taken. Test cards show every step, with screenshots on visual steps.

---

## How agents hook in

All agents call the same `vyne` binary.

| Agent | Origin | MCP | Hooks | Notes |
|---|---|---|---|---|
| Vyne ACP agent | `VyneAcp` | native (in-process) | native | The default orchestrator backend. Gets the store tools directly. |
| Agents in Vyne terminals | `VyneTerminal` | `vyne mcp` | per tool | Vyne pre-configures them when launching, and tags the session with its terminal tab. |
| Claude Code (desktop + CLI) | `External` | `vyne mcp` | `vyne hook` (SessionStart, PostToolUse, Stop, …) | One config covers both. |
| ChatGPT desktop / Codex CLI | `External` | `vyne mcp` | check | They share one MCP config, so one adapter covers both. |
| Gemini CLI, Copilot CLI, Cursor, OpenCode, Amp, Goose | `External` | `vyne mcp` | check per tool | Falls back to a managed block in the tool's instructions file. |
| Aider | `External` | ✗ | — | Progress comes from watching the worktree and git log. |
| Any ACP agent | `External` | via ACP | — | Generic adapter. |
| HTTP-only MCP clients | `External` | `http://127.0.0.1:<port>/mcp` + token | — | — |

- Each adapter implements `detect()`, `install(scope)`, `uninstall()`, `status()`, `config_diff()`. Installs write the **absolute path to the `vyne` binary**, and an update rewrites that path if the binary moves.
- **Check each tool's current config format and hook support before writing or changing its adapter.** Don't trust the "check" cells. Record what you verified in the adapter's module docs.
- Installs merge into existing config, are idempotent, show a diff before writing, and can be fully undone.

---

## Initial sync: importing existing work from the codebase

*Removed 2026-12-17 with `board-import` and the engine's import commands, at the owner's word: kept as history.*

When a project is first connected, and whenever the user clicks **Re-scan**, the engine scans the existing codebase. It turns work that's already planned, in progress or done into deliverables, cards and knowledge entries, so the board isn't empty on day one.

### Sources (each one is a `Scanner` in `board-import`)

| Scanner | Finds | Becomes |
|---|---|---|
| **Planning docs** | `ROADMAP*`, `TODO*`, `PLAN*`, `BACKLOG*`, `docs/**/*.md`, the CHANGELOG "Unreleased" section, and task sections in `CLAUDE.md`/`AGENTS.md`. Headings plus `- [ ]` / `- [x]` checklists. | Open items → deliverables/plan items. Ticked items → `ImplementedFeature` |
| **Agent plan files** | Plan and todo files that agents leave in the repo. Check each tool's current location rather than assuming; `.vyne/`, `.claude/` and similar are candidates. | Deliverables with their plan items |
| **Code markers** | `TODO`, `FIXME`, `HACK`, `XXX`, `todo!()`, `unimplemented!()`, with `file:line` and surrounding context | Plan items, grouped by module, or `KnownIssue` |
| **Skipped tests** | `#[ignore]`, `.skip`, `xit`, `@pytest.mark.skip`, and similar | `KnownIssue` or Test-stage cards |
| **Git branches/worktrees** | Unmerged branches and existing worktrees, with their commits ahead of the default branch | In-progress deliverables (Build · Ongoing, unclaimed) |
| **Git history** | Merged branches and recent commits (conventional-commit aware), up to a configurable depth | `ImplementedFeature` entries and `Decision` entries (from messages like "switch to…" or "use X instead of Y") |
| **Issue trackers** *(optional, later)* | GitHub/GitLab issues through an authenticated CLI or token | Deliverables, linked to the issue |

### Pipeline

1. **Scan** (deterministic Rust, no model). Respect `.gitignore` and size limits, and run in the background with progress shown. For remote projects, `vyne relay` runs the scan on the remote host. Every item becomes an `ImportCandidate` with its **provenance** (file:line, heading path, commit or branch) and a stable **fingerprint**.
2. **Group and classify.** The orchestrator clusters candidates into deliverables and plan items, removes duplicates across sources (for example, a TODO comment and a roadmap line describing the same thing), classifies each item as todo, in progress or done, and suggests tags and a kind. Without an orchestrator, a heuristic fallback groups by document heading or module path instead.
3. **Review.** The **Import review** screen is a tree of proposed deliverables, then plan items, then their sources. The user can accept, edit, merge, split or reject items, and can accept everything above a confidence threshold in bulk. Nothing reaches the board without review, unless the user turns on "auto-accept above threshold".
4. **Commit.** Accepted items become cards in the right stage and status. Done items become knowledge entries. Every card keeps links to its sources, shown in the detail panel as clickable `file:line` links that open in Vyne.

### Rules for importing

- **Idempotent.** Fingerprints stop the same item being imported twice. A re-scan shows only new, changed or vanished items. Rejected items stay rejected unless their source changes.
- **Incremental.** After the first import, the engine watches the planning docs and git refs, and queues new candidates as a low-priority Needs You item ("3 new TODOs found"). It doesn't spam the board.
- **Read-only by default.** Importing never changes the repo. An opt-in **write-back** setting ticks the roadmap checkbox when a card completes, or suggests removing a resolved `TODO`. Write-back changes are made as a commit in a worktree, never directly on the default branch.
- **Agents see it.** Imported knowledge (what's implemented, known issues and decisions) is part of the context that `sync_start` and `get_context` return, so agents know about existing work from their first session.
- `board-import` has fixture repos in `tests/fixtures/import/` covering each scanner, dedupe and re-scan behaviour.

### MCP tools

`sync_start`, `next_work`, `claim`/`release`, `get_context`, `search_knowledge`, `record_knowledge`, `report_status` (agents the board started), `report_step`, `attach_screenshot`, `ask_user`, `complete_card`/`fail_card`, plus the orchestrator-only tools `submit_plan`, `assign`, `propose_rule`. (`submit_plan` is also allowed for agents that a rule routes Plan work to.)

---

## Orchestrator

- **Backends:**
  - `VyneAcp` (the default): Vyne's own ACP agent, run in-process by the engine. Works with no external agent open.
  - `AgentSession`: a connected external session takes the orchestrator role.
  - `DirectApi`: a provider API with structured output only, with the key stored in the OS keychain.
- **What it does:** plans deliverables, and assigns cards that no rule covers using the capability catalogue, live availability and outcome history. Each assignment includes a reason, a confidence score and alternatives. Below the confidence threshold, the card goes to Needs You.
- **Rule suggestions:** it suggests rules (`Suggested`) when it sees a pattern, with the evidence attached. It never activates or edits rules, and never overrides the user.
- **Validation:** every output is validated in `sync` against a JSON schema and the guardrails. Every call is logged, with its cost, and the budget limits apply.

## Routing rules (co-authored, UI only)

**Precedence:** card override > active project rules > active global rules > orchestrator.

- **Match on:** stage, tags, file globs, kind, project, attempt.
- **Allow:** an ordered list of `{agent, model}` pairs.
- **Options:** fallback, escalate on retry, max concurrent, require approval.
- **Rules screen:** tabs for Active / Suggested / Rejected. Drag to reorder, with a form editor and a preview ("which rule wins, or what the orchestrator would pick"). Also a coverage view, a "Turn into rule" action on cards, and JSON import/export.
- **Resolver:** a pure function in `core` with table-driven tests.

---

## Architecture

```
crates/
  vyne/            # THE binary: subcommand dispatch, single-instance lock, launcher registration
  board-core/      # Domain types, state machines, resolver, claims. No IO, no GPUI.
  board-store/     # SQLite + FTS5, migrations, event log
  board-sync/      # Engine: sessions, heartbeats, claims, command bus, guardrails
  board-mcp/       # MCP server (in-process, stdio relay, localhost HTTP) + hook endpoint
  board-ipc/       # Socket/named-pipe protocol between vyne processes
  board-integrations/  # Per-agent detect/install/uninstall
  board-orchestrator/  # Backends (VyneAcp, AgentSession, DirectApi), prompts, catalogue, stats, suggester
  board-exec/      # Local/SSH executor, remote binary upload, tunnels
  board-git/       # Worktrees, diffs, commit watching
  board-import/    # (removed 2026-12-17) Scanners, ImportCandidate, fingerprints, re-scan diffing
  board-ui/        # (removed 2026-12-17) GPUI views: Board window + panels; the new board is buffers in the editor
```

- `board-*` crates must not depend on Vyne's editor/terminal crates. Vyne depends on them, not the other way round. Integration points are traits that Vyne implements: `VyneAcpAgent`, `TerminalLauncher`, `ProjectRegistry`.
- `board-ui` exposes the **Board window** (standalone) and **panels** (the board, Needs You and Knowledge) that Vyne can dock in its main window. They share the same entities.
- Only `board-sync` changes state. The UI and orchestrator send commands to it.
- Use the GPUI version pinned by Vyne. Don't pin a different one.

## UI

- **Board window sidebar:** Projects · Agents · Rules · Deliverables · Workflow · Knowledge · Settings.
- **Workflow:**
  - Three swimlanes, Plan / Build / Test. Each has columns Queued · Waiting for agent · Ongoing · Needs You · Completed · Failed.
  - Each card shows an agent·model chip with its source marker and origin (Vyne/external).
  - The detail panel shows steps, diffs, screenshots, the plan editor, an answer box and "Why this agent?". Its actions are retry, reassign, turn into rule, cancel, needs (`N`: the cards it waits for, shown with which are still waiting), model (`m`: the agent and model it runs with), and host (`o`: the machine its agent runs on, over its deliverable's and Settings' Agents run on).
  - The header shows the orchestrator's status and live sessions.
- **Agents:** detected tools and live sessions (grouped by origin), Connect/Disconnect with a diff, the capability catalogue, and outcome stats. For Vyne terminal sessions, there's a "Jump to terminal" action; a waiting card's panel can start its agent in a Vyne terminal (`s`).
- **Settings:** Start agents for waiting cards (on by default), Agents at once (how many sessions may hold cards), the model Claude Code and Codex run with, Orchestrator, Remotes, Background sync (keep running, start at login), Launcher entries (repair/re-register), and HTTP MCP endpoint (port, rotate token).
- **Tray/menu bar:** *(removed 2026-12-17)* session count, Needs You count, Open Board, Pause sync, Quit.

---

## Milestones

1. **Binary skeleton:** the `vyne` subcommands, single-instance lock + IPC, an empty Board window, and the `vyne board` handoff.
2. **Launcher entries:** Windows shortcut, macOS stub app + URL scheme, Linux .desktop files, and the start-screen tile.
3. **Engine + MCP:** store, sync, `vyne mcp` relay with auto-start, background mode + tray. Test end to end with a fake agent.
4. **Claude Code integration:** MCP + `vyne hook`, desktop and CLI.
5. **Board UI:** live cards, detail panel, Needs You, notifications with deep links.
5b. **Initial sync import:** the scanners (planning docs, code markers, skipped tests, git branches/history), heuristic grouping, the Import review screen, and fingerprints with re-scan.
6. **Orchestrator (VyneAcp):** plan, assign, approve, the capability catalogue, and grouping and classification of import candidates by the orchestrator.
7. **Rules:** resolver, Rules screen, Waiting-for-agent, then co-authoring and suggestions.
8. **Knowledge store:** entries, search, injection at session start, the Knowledge screen.
9. **Worktrees + Build/Test:** diffs, test steps, screenshots.
10. **More agents:** Codex/ChatGPT desktop, Gemini, Copilot, Cursor, OpenCode, Amp, Goose, Aider, ACP, HTTP clients, and Vyne terminal pre-configuration.
11. **Remotes:** binary upload, `vyne relay --remote`, tunnels, artifact sync.
12. **Polish:** DirectApi, budgets, escalation, overlap warnings, knowledge export.

Each milestone ships with tests and a demo path.

---

## Working conventions for Claude

- Build with `cargo build -p vyne`. Run `cargo test --workspace`, `cargo clippy --workspace -- -D warnings` and `cargo fmt` before calling a task done.
- **Never add a second binary, a sidecar, or a dependency on an external runtime.** New entry points are subcommands of `vyne`.
- **Never add a chat UI or a prompt box.** Use MCP tools, hooks or structured UI actions.
- Every setting must be editable in the UI.
- Agent configs must point at the absolute `vyne` path, and use `vyne mcp` / `vyne hook`.
- New state transitions, resolver changes and claim logic need table-driven tests in `board-core`.
- Integration adapters need a fixture test of install, then reinstall, then uninstall that round-trips cleanly.
- Test IPC and single-instance behaviour with two real processes in integration tests, including what happens when the lock is stale after a crash.
- Treat orchestrator output as untrusted, and validate it in `board-sync`.
- Don't hardcode model names outside fixtures and docs.
- Agents write only inside their deliverable's worktree.
- Schema changes need a new migration. Never edit an applied one.
- Use `thiserror` in library crates and `anyhow` only in the `vyne` crate.
- GPUI code lives in `board-ui`. Shared types live in `board-core`.
- **Coordinate with the main Vyne codebase.** If a change needs something from Vyne (ACP, terminals, projects), add or extend a trait in `board-core`, and note it in `docs/vyne-integration.md`. Don't reach into Vyne internals.
