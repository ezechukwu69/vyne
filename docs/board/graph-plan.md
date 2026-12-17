# Vyne Board, rewritten: task graphs run by terminal agents (M51 to M56)

Written 2026-12-17, for the owner to approve before anything is built. This is a plan and a
design, not an implementation. The milestones are in [PLAN.md](../../PLAN.md#m51--board-graph-1-agent-hosts-that-outlive-vyne)
and the screens in [docs/design/board-graph.md](../design/board-graph.md). Decisions marked
**(chosen)** were made here and can be changed. Questions for the owner are at the end.

## What the owner asked for

1. Drop the kanban. Terminal agents (Claude Code, Codex and the like, in Vyne terminals) do the
   work.
2. A user makes a **task** with a title, a description and **context**: files, notes, links and
   selections.
3. A **planner agent** breaks the task into a **graph**. Each node is a subtask, and each edge is a
   dependency.
4. Agents take the nodes that are ready. Each node shows its status (pending, ready, running,
   blocked, needs review, done, failed) and the live state of its agent.
5. **Every agent keeps running when Vyne is killed.** When Vyne comes back, it reattaches to the
   agents and rebuilds the graph from durable state.

## What exists, and what happens to it

Most of the model is already built. The kanban was a view over cards that already have
dependencies, attachments, claims and progress reports.

| Piece | Today | Verdict |
|---|---|---|
| `board-core` `Deliverable` | Title, description, acceptance criteria, tags | **Keep** as the **Task** |
| `board-store` `attachments` | Files, notes, links and selections attached to a card | **Reuse** as a task's **context** (a new `task` column, below) |
| `board-core` `Card` (`cards` table) | A unit of work with a status, claim, attempt, files and host | **Reuse** as the **Node**. `Stage` and `position` stop mattering |
| `card_needs` table, `waiting_on`, `takeable` | The cards a card needs done first | **Reuse** as the **edges**, and as the readiness rule |
| `board-core` `card::next` | The card's state machine | **Rewrite** as the node's statuses (below), with table-driven tests |
| `PlanItem.after`, `PlanOutput`, `submit_plan` | The orchestrator already plans a graph (`after` names the items that come first) | **Reuse**. `PlanRequest` gains the context |
| `board-orchestrator` `plan`, `assign` | Headless planning and assignment through Vyne's ACP agent | **Keep** as the planner's fallback, and for picking an agent when no rule does |
| Rules resolver (`board-core` `rules`) | Picks `{agent, model}` for a card | **Keep** for picking a node's agent. The Rules screen is rebuilt later, not here |
| MCP tools `sync_start`, `next_work`, `claim`, `release`, `get_context`, `report_step`, `ask_user`, `complete_card`, `fail_card`, `record_knowledge`, `search_knowledge` | How agents report progress | **Keep**. `complete_card` now moves a node to *needs review*. One tool is added: `report_status` |
| `sessions`, heartbeats, `TAB_ENV` | Binds an MCP session to a Vyne terminal tab | **Keep**, plus a second variable, `VYNE_BOARD_RUN`, that binds a session to its run and node |
| `board-git` `ensure`, `changes`, `commits`, `Watcher` | One worktree per deliverable | **Reuse**, with one worktree per node (below) and a new `merge` |
| `board-exec` | Local and SSH executors, remote build upload | **Keep**. The agent host runs on a remote host through it (M56) |
| `board-sync` | The engine: the only writer to the store | **Keep**, and give it the scheduler and the reconciler |
| `board-mcp`, `board-ipc`, `board-integrations`, `board-tray` | Transport, adapters, menu-bar icon | **Keep** unchanged. The tray counts running agents |
| `vyne-acp` | Vyne's ACP agent, and the `VyneAcpAgent` for the orchestrator | **Keep**. It is the planner's fallback |
| `vyne-server` `terminals.rs` | Owns each terminal's PTY, and kills its process group on drop | **Extend**: a terminal can show an agent host instead of owning a PTY |
| `board-ui` (9,911 lines of GPUI) | The kanban window: lanes, columns, panels, the Rules, Import and Agents screens | **Delete** once the Scheme screens replace it (M55, M56) |
| `board-import` | Scanners that turn TODOs and plans into cards | **Keep** the crate. Its review screen goes with `board-ui`, and imports become draft tasks. Rebuilding that screen is left out |
| Plan, Build and Test lanes, `Stage`, card `position` | The kanban's layout | **Delete** |

## Who owns an agent: one host process per agent **(chosen)**

Today the engine runs inside `vyne server`, and so do the PTYs (`vyne-server/src/terminals.rs`).
`Drop for Terminals` kills every process group. So killing the server kills every agent, and so
does losing the PTY master, because the agent then gets SIGHUP.

**Each agent run gets its own host process,** `vyne agent-host <run-dir>`. It is a hidden
subcommand of the one `vyne` binary, so no new binary or sidecar is added and the spec's rule
holds. It works like the existing `__pty-exec` helper:

- It double-forks and calls `setsid`, so it belongs to no Vyne process group and no terminal.
  Killing Vyne's server, window or engine, even with `kill -9`, leaves it running.
- It opens the PTY, owns the master and starts the agent on the slave, with the run's
  environment: `VYNE_BOARD_RUN=<run id>`, the node's worktree as the working directory, and the
  agent's MCP configured to `vyne mcp`.
- It appends everything the agent prints to `output.log`, capped at 8 MiB and rotated once to
  `output.1.log`. It also keeps the last 256 KiB in memory for whoever attaches.
- It serves a Unix socket, `host.sock`, in the run's directory (mode `0700`, beside the store).
  The protocol is one line of JSON per message, as in `board-ipc`: `Hello`, `Attach` (send the
  buffer, then stream), `Input`, `Resize`, `Tail { lines }`, `Status`, `Signal`, `Detach`.
- When the agent exits, the host writes `exit.json` (code, signal and time), keeps its socket
  open for 60 seconds so an engine can collect the result, and then quits.
- It touches nothing else: no store, no Scheme, no GPUI. The less it does, the less can kill
  it.

The run's directory is `<state dir>/board/runs/<run id>/`. It holds `run.json`
(written by the engine before the host starts), `host.pid`, `agent.pid` with the agent's start
time, `host.sock`, `output.log` and `exit.json`.

Rejected alternatives:

- **One daemon that holds every PTY.** If it crashes, every agent dies. With one host per
  agent, a crash takes down only that agent.
- **tmux, dtach or abduco.** These are external programs, which the spec forbids.
- **`nohup`, with output only to a file.** Nobody could type to the agent again, and agents ask
  questions and want permission.

A machine reboot still ends every agent. On Linux, a desktop launcher may put Vyne in a systemd user scope that `setsid` does not leave. If that scope is stopped (some sessions stop it at quit or logout), the agents stop with it. M51 checks this and, where needed, starts each host with `systemd-run --user --scope`. The reconciler below treats that as lost runs and
starts them again.

## Durable state

The store stays where it is, in `<state dir>/board/board.db` (SQLite, WAL). The engine in
`board-sync` stays its only writer. One migration adds:

```sql
-- A task's context: attachments now belong to a task as well as to a node.
ALTER TABLE attachments ADD COLUMN task TEXT;          -- deliverable slug
-- An agent run: one start of one agent on one node.
CREATE TABLE agent_runs (
    id INTEGER PRIMARY KEY,
    node INTEGER NOT NULL REFERENCES cards(id),
    role TEXT NOT NULL,            -- 'planner' | 'worker' | 'fixer'
    agent TEXT NOT NULL,           -- adapter kind, e.g. claude-code
    model TEXT,
    host TEXT,                     -- NULL: this machine; else a remote's name
    dir TEXT NOT NULL,             -- the run directory
    worktree TEXT NOT NULL,
    state TEXT NOT NULL,           -- starting | running | exited | lost | killed
    host_pid INTEGER, agent_pid INTEGER, agent_started INTEGER,
    session INTEGER REFERENCES sessions(id),
    resume TEXT,                   -- the agent's own session id, if it gives one
    exit_code INTEGER,
    started_ms INTEGER NOT NULL, ended_ms INTEGER
);
CREATE INDEX agent_runs_live ON agent_runs(state);
ALTER TABLE cards ADD COLUMN kind TEXT NOT NULL DEFAULT 'work';  -- 'plan' | 'work' | 'check'
ALTER TABLE cards ADD COLUMN review TEXT;  -- the user's note when sent back
```

The SQL table names stay as they are (`cards`, `card_needs`, `deliverables`). In code the types
are renamed to `Node` and `Task`. **(chosen)** Renaming the tables would touch every query for no
gain.

The order of writes is what makes recovery safe:

1. The engine inserts the `agent_runs` row (`starting`) and writes `run.json`. Only then does it
   start the host.
2. The host writes `host.pid` and `agent.pid`. The engine's next check sets the row to `running`.
3. The agent's `vyne mcp` connects with `VYNE_BOARD_RUN`. The engine binds the session to the
   run, and the run's claim on the node no longer needs a heartbeat to stay alive. The host's
   life keeps it instead.

## Reattaching when Vyne comes back

When the engine starts, whether in `vyne server` or headless through `vyne engine
--background`, it runs the **reconciler before anything else**, and before lease expiry in
particular. Otherwise every claim looks stale and running nodes are queued twice. For each
`agent_runs` row in `starting` or `running`:

| What the run directory shows | What the engine does |
|---|---|
| `host.sock` answers `Status: running` | **Reattach**: set the row to `running` and keep the claim. A Vyne terminal that showed it re-attaches when opened |
| `exit.json` is there | Record the exit, then follow the exit rules below |
| No socket, no `exit.json`, but `agent.pid` is alive with the same start time | **Orphan**: the host died, but the agent lives with a closed PTY. Kill its process group, then treat the run as lost |
| Nothing alive (a reboot, or a host killed with `kill -9`) | **Lost**: set the row to `lost` and the node back to *ready*, with its attempt raised and its worktree kept. The next start resumes the agent (`claude --resume <id>`) if the adapter supports that. **(chosen)** After 3 lost attempts, the node goes to *blocked* instead |
| `starting` and older than 30 s, with no host | The host never started: *failed*, with the reason |

The pid check compares start times, so a recycled pid is never taken for the agent. Run
directories with no row (the store was restored from a backup) are listed in the Agents screen as
**orphans**, with *kill* and *adopt*. Adopting one binds it to a node the user picks.

When the engine is gone, an agent that reports progress starts it again: `vyne mcp` already
starts `vyne engine --background`. So the engine that comes back may be headless, with no
window. The scheduler runs there too. The graph keeps moving while every window is closed, which
is the spec's "sync keeps running".

**Exit rules.** An agent that called `complete_card` goes to *needs review*, whatever its exit
code. An agent that called `fail_card` goes to *failed*. An agent that exited 0 without either
goes to *blocked*, with the reason "ended without reporting" and its log's last lines. A non-zero
exit or a signal goes to *failed*, and can be retried.

## The model

```
Task (deliverable)  title, description, criteria, context[], branch task/<slug>, status
 ├─ Node (card)     title, detail, kind, files[], attempt, status, agent choice, review note
 │   └─ AgentRun    role, agent, model, host, dir, worktree, state, pids, session, resume, exit
 └─ Edge (card_needs)  node → node it needs. The engine rejects cycles
```

**Task status** comes from its nodes: *planning* (the planner runs), *proposed* (the graph waits
for approval), *running*, *needs you* (any node blocked or needing review), *done* (every node
done and the task branch ready to merge) or *failed*.

**Node status** is stored, apart from *pending* and *ready*, which come from the edges:

```
            deps not done          all deps done
 pending ──────────────────▶ ready ─────────────▶ running ──complete_card──▶ needs-review ──accept──▶ done
    ▲                          ▲  ◀─lost (≤3)───┘   │  ▲                        │
    │                          │                    │  └──answer──┐             │ send back (note)
    │                          └─────retry──────────┼─────────────┼─────────────┘
    │                                               ├─ask_user──▶ blocked ◀── merge conflict / lost >3 / ended silently
    │                                               └─fail_card / exit≠0──▶ failed ──retry──▶ ready
 a dependency is sent back or fails: dependents stay pending, with the reason shown
```

| From | Action | To |
|---|---|---|
| pending | every node it needs is *done* | ready (derived) |
| ready | the scheduler starts a run, or an external agent claims it | running |
| running | `ask_user` | blocked |
| blocked | the user answers | running (the same run, which reads the answer) |
| running | `complete_card` | needs-review |
| needs-review | accept: merge the node's branch into the task branch | done, or blocked if the merge conflicts |
| needs-review | send back, with a note | ready (attempt + 1; the note goes into the next run's context) |
| running | `fail_card`, an exit that isn't 0, or the user kills it | failed |
| running | the run is lost, attempt ≤ 3 | ready |
| failed, blocked | retry | ready |
| any but done | cancel | failed (cancelled) |

The table becomes the table-driven tests of `board_core::node::next`. The spec already asks for
that of every state machine.

**Agent live status** is shown beside the node's status. It comes from three sources, in order:
the last `report_status` (the agent's own words: "running tests"), the last hook event from
`vyne hook` (for example a tool call, or waiting for permission), and the output: whether it is
printing or has been quiet for N seconds. The states are *starting*, *working*, *thinking*,
*waiting for permission*, *asked you*, *quiet* (for 2 minutes or more) and *exited*.

## The planner

- Making a task starts a **planner run**: a terminal agent on a node of kind `plan`, chosen in
  the form (the default is the setting *Planner agent*). It survives a kill like any other run.
  You can watch it, and answer its questions. **(chosen)** A headless orchestrator call would be
  quicker, but it can't be seen, and it dies with the engine.
- The planner gets the task, its context and the project's knowledge (`get_context`). It
  calls `submit_plan` with `PlanOutput`: items, `after` edges and files.
- `board-sync` validates the plan: every item has a title, the edges form no cycle, there are at
  most 40 items, and every file is inside the project. It stores the plan as *proposed*. The
  task then waits for **approval** in the graph view: accept it, edit nodes and edges, or ask for
  another plan (with a note). The setting *Start a plan without approval* is off by default.
- If no terminal agent is set up, the planner falls back to `board_orchestrator::plan` on
  Vyne's ACP agent.
- **Replan.** On a failed or blocked node, `P` starts a planner run on just that node. Its plan
  replaces the node with a subgraph, and edges into and out of it are rewired.

## The scheduler

It runs in `board-sync`, on every change and every 5 seconds.

1. Reconcile first, at start-up only (above).
2. Find every *ready* node: not started, and every node it needs is *done*.
3. While fewer runs are alive than the setting **Agents at once** allows (the setting exists),
   start one on the oldest ready node of the oldest running task. The agent comes from the
   node's own choice, then an active rule, then `board_orchestrator::assign`, then the setting
   *Default agent*.
4. Making a run: `board_git::ensure` makes the node's worktree. Then the engine inserts the row,
   writes `run.json` and starts `vyne agent-host`.

External agents that are not started by Vyne can still take ready nodes through `next_work` and
`claim`. They show in the graph with an *external* mark and have no output to peek at.

## Isolation: a branch per task, a worktree per node **(chosen)**

- A task has a branch, `task/<slug>`, made from the default branch when its plan is approved.
- A node gets its own worktree, `<project>/.vyne/worktrees/<task>/<node>`, on the branch
  `task/<slug>/<node>`. That branch starts from the task branch as it stands when the node
  becomes ready, so it holds the work of every node it depends on.
- Accepting a node merges its branch into the task branch (`board_git::merge`, new: a
  fast-forward when it can, else a merge commit). The worktree is then removed, and the branch is
  kept until the task is done.
- A merge conflict leaves the task branch as it was. The node goes to *blocked* with the
  conflicting files, and `F` starts a **fixer** run in the node's worktree, with the conflict as
  its context.
- When every node is done, the task offers its branch: open it in Git status, merge it, or make a
  pull request with the forge package. Nothing is merged into the default branch without the
  user.
- Sibling nodes run in parallel in separate worktrees, so they never write to each other's
  files. Files that two siblings plan to touch are flagged in the graph (`overlapping`, which
  exists).

## How agents report back

These are the board's MCP tools as they stand, with one added:

| Tool | Effect on the graph |
|---|---|
| `sync_start` | Binds the session to its run (`VYNE_BOARD_RUN`) and returns the node and its context |
| `get_context` | The task, the node, its dependencies' summaries and diffs, the review note, and knowledge |
| `report_step` | Adds a step to the node (shown in the node detail) |
| `report_status` **(new)** | One line of live status, shown on the node. It is not kept in the log |
| `ask_user` | The node goes to *blocked*, and Needs You lists it |
| `complete_card` | The node goes to *needs review*, with a summary |
| `fail_card` | The node goes to *failed*, with the reason |
| `submit_plan` | The planner's graph (planner runs only) |
| `record_knowledge` | As now |

Claude Code's hooks (`vyne hook`) give the tool-call and permission states without the agent
having to report them.

## Seeing and typing to an agent

- A Vyne terminal can be **backed by an agent host** rather than by its own PTY. Opening it
  attaches to the host, replays the buffered output into the emulator, and sends a resize so the
  agent redraws its screen. Typing goes to the host. Killing the buffer only **detaches**. Ending
  the agent is `K` in the board, which asks first.
- **Peek.** The engine's process keeps a headless emulator (`vyne_core::terminal::Emulator`)
  for each live run, fed from the host's stream. The node shows the last 6 rows of that screen,
  live, as text. In the terminal client it is the same text.

## The screens: Scheme on the UI toolkit **(chosen, reverses a 2026-12-02 exception)**

The board's screens become Scheme on the plugin UI toolkit (`ui-card`, `ui-chip`, `ui-keycaps`,
`ui-row-button`, `ui-fill`), over Rust functions that `vyne-script` exposes. Today they are GPUI
in `board-ui`. The reasons:

- The owner wants package-like features written in Scheme on Rust APIs.
- The toolkit's look is what the owner pointed to.
- The terminal client gets the screens too. Today it says the board needs the window.
- The layout of the graph (layers, the order within each layer, the routes of the edges) is
  Rust in `board-core`, with tests, because it is the critical logic. Scheme only draws it.

The board crates still depend on no Vyne crate. `vyne-script` depends on them, as it already
does for `TerminalLauncher`. `vyne board` and the launcher entry open a Vyne frame on
the `*board*` buffer.

There are four screens, drawn in the [design](../design/board-graph.md): **New task**, **Tasks**,
**Task graph** (with the node detail and a peek) and **Agents**. Every action has a key, shown as
a keycap. Focus is always visible, and the mouse is optional.

## Keys

| Where | Keys |
|---|---|
| Anywhere | `C-c b t` tasks, `C-c b n` new task, `C-c b a` agents; the mode line chip `● 3 agents · 1 needs you` opens the list of what needs you |
| New task | `TAB`/`S-TAB` fields; from any field `C-c f` add a file, `C-c s` add the selection you came from, `C-c l` link, `C-c n` note, `C-c p` planner agent; in the context list, where nothing is typed, the same without `C-c`, and `x` removes the item at point; `C-c C-c` create and plan, `C-c C-k` cancel |
| Tasks | `j`/`k` move, `RET` open the graph, `n` new, `A` approve the plan, `D` drop the task (asks first) |
| Graph | `h`/`l` follow edges to what a node needs and what needs it, `j`/`k` the next node in a layer, `RET` detail, `o` open the agent's terminal, `SPC` peek, `a` accept, `b` send back with a note, `r` retry, `K` kill (asks first), `P` replan, `F` fix a conflict, `e` edit, `+` add a node, `=` add an edge, `-` remove an edge, `v` switch between the graph and an outline, `A` approve the plan, `g` refresh |
| Agents | `j`/`k`, `RET` attach, `SPC` peek, `g` go to the run's node, `K` kill (asks first), `r` restart, `x` dismiss, `a` adopt an orphan |

`v` switches to an **outline**: the nodes in dependency order, with their needs shown as text.
The same keys work there. It is the form a screen reader and a narrow terminal get.

## Remote hosts

A node whose host is a remote runs `vyne agent-host` on that machine (`board-exec` uploads the
build). The run directory and socket live there, and the engine reaches the socket through the
SSH tunnel (`board_exec::Tunnel`) that exists. If Vyne dies, the agent keeps running on the
remote. That comes last, in M56.

## Milestones, in build order

They are written into [PLAN.md](../../PLAN.md) as M51 to M56, riskiest first.

1. **M51: agent hosts that outlive Vyne.** `vyne agent-host`, its socket and log, `agent_runs`,
   the reconciler, and a test that kills `vyne server` with `kill -9` and finds the agent alive and
   reattached.
2. **M52: the task graph model.** Node statuses and `next`, the migration, task context,
   cycle checks, readiness, and live agent status (`report_status`, hooks, output).
3. **M53: planner and scheduler.** The planner run, validation and approval, replanning, the
   scheduler, a worktree per node, merging on accept, the fixer, and the exit rules.
4. **M54: agent terminals and peek.** Vyne terminals backed by a host, attach and detach, the
   headless emulator and peek.
5. **M55: the board's screens in Scheme.** The Rust layout, the Rust functions, the four
   screens, the keys, the mode-line chip, and `vyne board` opening them.
6. **M56: cut over.** Delete the kanban (`board-ui`, the lanes and `Stage`), rewrite the spec,
   wiring and design docs, run agent hosts on remotes, and turn the `board` feature back on (with
   the owner's yes).

## Questions for the owner

1. **The UI in Scheme rather than GPUI.** On 2026-12-02 you made `board-ui` an exception that
   is GPUI. This plan reverses that, so the board uses the toolkit and works in the terminal too.
   Do you agree?
2. **Review before merge.** A node waits for your *accept* before its work goes into the task
   branch. Should there be a setting to accept automatically when the node's checks pass?
3. **Lost agents.** A run that is lost (after a reboot, say) is started again on its own up to 3
   times, resuming the agent's own session where it can. Is that right, or should a lost run
   always wait for you?
4. **Import.** The import review screen goes with `board-ui`. Should imported TODOs become draft
   tasks with no review screen, or should import be dropped for now?
5. **Turning the board back on.** Should M56 put `board` back into the default features, or should
   it stay off until you have tried it?
