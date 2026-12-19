# Vyne Board, rewritten: a master agent and a swarm of workers (M51 to M57)

Written 2026-12-17, for the owner to approve before anything is built. This is a plan and a
design, not an implementation. The milestones are in [PLAN.md](../../PLAN.md#m51--board-graph-1-agent-hosts-that-outlive-vyne)
and the screens in [docs/design/board-graph.md](../design/board-graph.md). Decisions marked
**(chosen)** were made here and can be changed. Questions for the owner are at the end.

## What the owner asked for

1. Drop the kanban. Terminal agents (Claude Code, Codex and the like, in Vyne terminals) do the
   work.
2. A user makes a **task** with a title, a description and **context**: files, notes, links and
   selections.
3. A **planner agent** (now the master) breaks the task into a **graph**. Each node is a subtask, and each edge is a
   dependency.
4. Agents take the nodes that are ready. Each node shows its status (pending, ready, running,
   blocked, needs review, done, failed) and the live state of its agent.
5. **Every agent keeps running when Vyne is killed.** When Vyne comes back, it reattaches to the
   agents and rebuilds the graph from durable state.
6. **The main goal (2026-12-17):** a swarm of agents works toward one goal under a single master,
   which controls everything and knows what is happening. The master plans the graph, assigns
   workers, watches them, re-plans, and decides when the goal is done. You can talk to the master
   and to each worker.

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
| `board-orchestrator` `plan`, `assign` | Headless planning and assignment through Vyne's ACP agent | **Keep** as the master's fallback when no terminal agent is set up. Its prompts are the starting point for the master's |
| Rules resolver (`board-core` `rules`) | Picks `{agent, model}` for a card | **Keep** for picking a node's agent. The Rules screen is rebuilt later, not here |
| MCP tools `sync_start`, `next_work`, `claim`, `release`, `get_context`, `report_step`, `ask_user`, `complete_card`, `fail_card`, `record_knowledge`, `search_knowledge` | How agents report progress | **Keep**. `complete_card` now moves a node to *needs review*. One tool is added: `report_status` |
| `sessions`, heartbeats, `TAB_ENV` | Binds an MCP session to a Vyne terminal tab | **Keep**, plus a second variable, `VYNE_BOARD_RUN`, that binds a session to its run and node |
| `board-git` `ensure`, `changes`, `commits`, `Watcher` | One worktree per deliverable | **Reuse**, with one worktree per node (below) and a new `merge` |
| `board-exec` | Local and SSH executors, remote build upload | **Keep**. The agent host runs on a remote host through it (M57) |
| `board-sync` | The engine: the only writer to the store | **Keep**, and give it dispatch, the event feed, the reconciler and the checks on what the master does |
| `events` table | The engine's event log | **Reuse** as the master's durable feed |
| `board-mcp`, `board-ipc`, `board-integrations` | Transport, adapters | **Keep** unchanged |
| `board-tray` | The menu-bar icon | **Deleted** on 2026-12-17 at the owner's word. Running agents are counted by the mode-line chip (M56) |
| `vyne-acp` | Vyne's ACP agent, and the `VyneAcpAgent` for the orchestrator | **Keep**. It backs the fallback |
| `vyne-server` `terminals.rs` | Owns each terminal's PTY, and kills its process group on drop | **Extend**: a terminal can show an agent host instead of owning a PTY |
| `board-ui` (9,911 lines of GPUI) | The kanban window: lanes, columns, panels, the Rules, Import and Agents screens | **Deleted** on 2026-12-17, ahead of M57 at the owner's word: the board is unavailable until the Scheme screens (M56) |
| `board-import` | Scanners that turn TODOs and plans into cards | **Deleted** on 2026-12-17 at the owner's word, with the engine's import commands and the orchestrator's grouping. Import is dropped |
| The old screens' engine commands | `board.move_card`, `board.import_*`, the Rules screen's `board.rules`, `board.add_rule` and the rest | **Deleted** on 2026-12-17. The deliverable commands stay: they create, list and remove goals. Stored rules still route |
| Launcher entries | `vyne launchers`, the *Vyne Board* app, `vyne-board.desktop` | **Deleted** on 2026-12-17 at the owner's word. The `vyne://` scheme stays with the main app |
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
    role TEXT NOT NULL,            -- 'master' | 'worker' | 'fixer'
    cursor INTEGER,                -- master: the last event it has read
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
ALTER TABLE cards ADD COLUMN review TEXT;  -- the note when sent back
ALTER TABLE cards ADD COLUMN handoff TEXT; -- what the node passes down its edges
-- What the user and the master say to agents, and what agents say back.
CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    task TEXT NOT NULL,
    from_run INTEGER REFERENCES agent_runs(id),  -- NULL: the user
    to_run INTEGER REFERENCES agent_runs(id),    -- NULL: the user
    body TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    delivered_ms INTEGER
);
```

The master's decisions and the swarm's events go into the `events` table that exists, with new
kinds (`decision`, `question`, `new_work`, `overlap`, `conflict`, `message` and the like).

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

The pid check compares start times, so a recycled pid is never taken for the agent. **(built in M51)** The start time is read with `LC_ALL=C ps -o lstart=`, the same on macOS and Linux and with no `unsafe`, and kept as text; so `agent_started` is `TEXT`, not `INTEGER`, and an `exit_signal` column holds the signal. The migration of M51 adds only `agent_runs`: the other columns and `messages` come with M52. The host forks by running `vyne agent-host --detached` from `vyne agent-host`, since `fork` needs `unsafe`. Run
directories with no row (the store was restored from a backup) are listed in the Agents screen as
**orphans**, with *kill* and *adopt*. Adopting one binds it to a node the user picks.

When the engine is gone, an agent that reports progress starts it again: `vyne mcp` already
starts `vyne engine --background`. So the engine that comes back may be headless, with no
window. Dispatch runs there too. The graph keeps moving while every window is closed, which
is the spec's "sync keeps running".

**Exit rules.** An agent that called `complete_card` goes to *needs review*, whatever its exit
code. An agent that called `fail_card` goes to *failed*. An agent that exited 0 without either
goes to *blocked*, with the reason "ended without reporting" and its log's last lines. A non-zero
exit or a signal goes to *failed*, and can be retried.

## The model

```
Task = goal (deliverable)  title, description, criteria, context[], branch task/<slug>, status
 ├─ Master (AgentRun, role master)  one per goal; its cursor into the event log
 ├─ Node (card)     title, detail, kind, files[], attempt, status, agent choice, review note, handoff
 │   └─ AgentRun    role, agent, model, host, dir, worktree, state, pids, session, resume, exit
 ├─ Edge (card_needs)  node → node it needs. The engine rejects cycles
 └─ Message         from and to (a run or the user), body, delivered
```

**Goal status** comes from its master and its nodes: *planning* (the master plans), *proposed* (the graph waits
for approval), *running*, *needs you* (any node blocked or needing review), *done* (the master called `complete_goal` and the branch is ready to merge) or *failed*.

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
| ready | the engine dispatches it (as the plan or `assign_node` says), or an external agent claims it | running |
| running | `ask_user` | blocked (the question goes to the master) |
| blocked | the master or the user answers | running (the same run, which reads the answer) |
| running | pause | running, shown `⏸ paused`; resume undoes it |
| running | `complete_card` | needs-review |
| needs-review | accept (by whoever *Who accepts nodes* says): merge into the goal branch | done, or blocked if the merge conflicts |
| needs-review | send back, with a note | ready (attempt + 1; the note goes into the next run's context) |
| running | `fail_card`, an exit that isn't 0, or the user kills it | failed |
| running | the run is lost, attempt ≤ 3 | ready |
| failed, blocked | retry | ready |
| any but done | cancel | failed (cancelled) |

Who may take each action is tested too: the master's actions go through the same `next` as
the user's, refused while the master is held, and a change to a done or running node waits for
the user.

The table becomes the table-driven tests of `board_core::node::next`. The spec already asks for
that of every state machine.

**Agent live status** is shown beside the node's status. It comes from three sources, in order:
the last `report_status` (the agent's own words: "running tests"), the last hook event from
`vyne hook` (for example a tool call, or waiting for permission), and the output: whether it is
printing or has been quiet for N seconds. The states are *starting*, *working*, *thinking*,
*waiting for permission*, *asked you*, *quiet* (for 2 minutes or more) and *exited*.

## The master: one agent that owns the goal **(the owner's main goal, 2026-12-17)**

> "The main goal is to achieve a swarm of agents to achieve a common goal, by having a single
> master to control everything and know what's happening." (the owner)

A task is a **goal**, and each goal has exactly one **master**. The master is a terminal agent
run, with the role `master`, chosen in the form (the default is the setting *Master agent*).
It is not the headless orchestrator. Like every other run it lives under `vyne agent-host`, so it
survives a kill, and you can open its terminal and watch it think.

**What the master does:**

1. **Plans.** It reads the goal, its context and the project's knowledge, and calls
   `submit_plan`: nodes, edges, files, and a worker agent for each node. The engine validates
   the plan (no cycles, at most 40 nodes, files inside the project), and the graph waits for your
   approval, unless *Start without approval* is on.
2. **Dispatches.** The engine starts a worker on each ready node, using the agent the master
   chose, up to *Agents at once*. The master can change that with `assign_node`. Dispatch is
   carried out by the engine, so a quiet master costs no tokens while workers run.
3. **Watches.** The master works through an **event feed** (`wait_events`, below): nodes
   finishing, failing, blocking or asking, workers going quiet, files that two workers touch, new
   work found, and your messages. For the whole picture at any time it calls `swarm_state`.
4. **Steers.** It can message, pause, resume, redirect or stop any worker. It can answer a
   worker's question itself, or pass it on to you.
5. **Re-plans.** When a node fails, gets blocked or turns up new work, the master changes the
   graph with `revise_graph`: add, split, remove or rewire nodes, or send a node back with a note.
   Every change is validated, and a change to a node that is done or running needs your yes.
6. **Reviews.** It reads each finished node's diff and handoff, and accepts it or sends it back.
   The setting *Who accepts nodes* is **you** by default; the master's verdict is then shown as a
   recommendation. It can also be **the master**, or **the master, and you for nodes that touch
   listed paths**.
7. **Finishes.** It calls `complete_goal` with a summary once every node is done and the checks
   it planned pass. The goal then waits for you to merge its branch.

**Every master action carries a `reason`.** The engine writes each one to the event log as a
**decision**, and the master's timeline shows it (see the design).

**The master edits no code** (as the spec says of the orchestrator). It gets a read-only
checkout of the goal branch. The engine shows anything the master changes there as a warning and
never merges it.

**The user still wins.** Your actions in the board (accept, send back, stop, edit the graph,
answer) apply at once and reach the master as events. `H` **holds** the master. Running workers
go on, but nothing new starts and no master action applies until you release it.

### How the master knows everything

| What | How it reaches the master |
|---|---|
| Every node's status, needs, attempt and review note | `swarm_state`, and an event on each change |
| Every worker's live state, last status line and last steps | `swarm_state` (`report_status`, hooks, how long the output has been quiet) |
| Every worker's output | `worker_output(node, lines)`, which reads the host's buffer |
| Files each worker has touched | `swarm_state`, from `board_git::changes` on each live worktree, polled every 10 s; an `overlap` event when two live workers touch the same file |
| Blockers and questions | `ask_user` from a worker becomes a `question` event for the **master**, not for you |
| What you did and said | `user_action` and `message` events |

**The feed is durable.** Events are the store's event log. The master's cursor (the last event it
has seen) is stored with its run. After a restart, whether its host survived or the master was
started again with `--resume`, its next `wait_events` returns everything it missed, and the
timeline shows `↻ read 6 events it missed`. **Nothing the master has to know is held only in its
own context.** It can be rebuilt from `swarm_state` and the log at any time. That is also how a
replaced master (`R`: a new run, the old one stopped) takes over.

**If the master is gone** (lost, failed, or held), running workers go on and report as usual, and
ready nodes still start if they were assigned in the approved plan. Anything that needs a
decision (a question, a failure, new work, an overlap) waits in the feed. The engine starts the
master again, resuming its session (up to 3 times, then the goal shows *needs you*).

### Talking to the master and to workers

The owner wants to be able to talk to the master and to each worker. **(chosen)** This is done
without a chat surface in the board:

- **`m` sends a message.** On the master panel it goes to the master; on a node or a worker, to
  that worker. It is one line in the minibuffer. The engine keeps it as a `message` row and
  delivers it by typing it into the agent's terminal through its host. That is the same as you
  typing there, so it works for any terminal agent, and an agent that is busy queues it. A
  message to a worker is also an event for the master, so the master never misses what you told
  a worker.
- **`o` opens the agent's own terminal,** for a longer exchange in the agent's own interface.
- The timeline shows each message as one line, with who sent it to whom.
- *Since 2026-12-19, at the owner's word, the goal screen has a chat with the master* (`i` types,
  `c` opens it large): its words, the user's, the major actions and a summary. Workers have none.

## Workers, and how they coordinate

A worker is a run with the role `worker` on one node, in the node's own worktree.

- **Isolation (chosen).** The goal has a branch, `task/<slug>`, made from the default branch when
  its plan is approved. A node's worktree, `<project>/.vyne/worktrees/<goal>/<node>`, is on the
  branch `task/<slug>/<node>`, made by `board_git::ensure` from the goal branch as it stands when
  the node becomes ready. So it holds the work of every node it needs. Workers running at the same
  time never write to each other's worktrees. Nothing goes into the default branch without you.

- **Results flow down the edges.** `complete_card` takes a `handoff` as well as a summary: the
  interfaces made, the decisions taken, the files changed and anything the next node must know.
  A dependent's `get_context` returns the handoffs and diffs of every node it needs. The
  project's knowledge (`record_knowledge`) is shared by the whole swarm.
- **Shared context.** Every worker gets the goal, its context, its own node, the handoffs of its
  needs, and the master's messages to it.
- **New work.** `report_new_work(title, why, files)` from a worker becomes a `new_work` event.
  The master decides whether it becomes a node, and where in the graph.
- **The same files.**
  1. At plan time, the engine marks sibling nodes that list the same files (`overlapping`,
     which exists). The master serializes them with an edge, or accepts the risk with a reason.
  2. While they run, the engine compares the files each live worktree has changed. When two
     overlap, the master gets an `overlap` event and decides: message one worker to keep off the
     file, pause one, add an edge, or let the merge sort it out.
- **Merging back.** Accepting a node merges its branch into the goal branch (`board_git::merge`,
  new: a fast-forward when it can, else a merge commit). The worktree is removed, and the branch
  is kept until the goal is done. A conflict leaves the goal branch as it was and becomes a
  `conflict` event. The master starts a fixer run in the node's worktree, with the conflict as
  its context. A running worker that needs a sibling's merged work gets it with
  `update_from_goal`: the engine merges the goal branch into the node's branch, with the same
  conflict rules. The master can ask a worker to call it.
- **Pause and stop.** Pause sends `SIGSTOP` to the agent's process group through its host, and
  resume sends `SIGCONT`. The node shows `⏸ paused`. Stop asks the agent to quit (`SIGINT`, then
  `SIGTERM`), keeps the worktree, and sets the node to *ready* or *failed*, as the master or you
  choose.

## The MCP tools

The tools that exist stay. Which tools a session is offered depends on its run's role.

| Tool | Who | What it does |
|---|---|---|
| `sync_start`, `get_context`, `report_step`, `record_knowledge`, `search_knowledge` | all | As now. `sync_start` binds the session to its run (`VYNE_BOARD_RUN`) |
| `report_status` **(new)** | worker | One line of live status. It is not kept in the log |
| `ask_user` | worker | The node goes to *blocked*, and the question goes to the master |
| `report_new_work` **(new)** | worker | Proposes work for the master |
| `update_from_goal` **(new)** | worker | Merges the goal branch into the worker's branch |
| `complete_card` | worker | The node goes to *needs review*, with a summary and a `handoff` |
| `fail_card` | worker | The node goes to *failed*, with the reason |
| `submit_plan` | master | The first graph |
| `swarm_state` **(new)** | master | Every node, run, live state, file touched, question and message |
| `wait_events` **(new)** | master | Events after its stored cursor, waiting up to 60 s for one. It moves the cursor |
| `worker_output` **(new)** | master | The last N lines of a worker's screen |
| `assign_node`, `revise_graph`, `accept_node`, `send_back` **(new)** | master | Each takes a `reason`; validated by the engine |
| `message_worker`, `pause_worker`, `resume_worker`, `stop_worker` **(new)** | master | Each takes a `reason` |
| `answer_worker`, `escalate` **(new)** | master | Answer a worker's question, or pass it to you (Needs You) |
| `complete_goal` **(new)** | master | Ends the goal, with a summary |

The orchestrator tools that exist (`assign`, `propose_rule`) stay with the headless
orchestrator. The headless orchestrator is the master's fallback when no terminal agent is set
up. It can plan and assign, but it does not watch.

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
- The screens become buffers in the editor, as the owner asked (Rule 1 below), and no longer a
  window of their own.
- The layout of the graph (layers, the order within each layer, the routes of the edges) is
  Rust in `board-core`, with tests, because it is the critical logic. Scheme only draws it.

The board crates still depend on no Vyne crate. `vyne-script` depends on them, as it already
does for `TerminalLauncher`.

### Rule 1: the board is in the editor, in buffers **(asked for by the owner, 2026-12-17)**

The board has **no window of its own**. Every screen is an ordinary buffer in the editor's own
window. It opens in the window you are in, like any other buffer, and you can split it, switch to
it with `C-x b`, kill it, or keep it beside code.

- **The buffers.** `*board: goals*`, `*board: new goal*`, `*goal: <name>*` (one for each goal) and
  `*board: agents*`. An agent's terminal is a normal terminal buffer, `*agent: <goal> · <node>*`, and
  the master's is `*master: <goal>*`.
- **Opening one.** `C-c b t`, `C-c b n` and `C-c b a`, or `M-x board-goals`, `board-new-goal`,
  `board-goal` (which completes a goal's name) and `board-agents`. Each opens the buffer in the
  current window, or switches to it if it is already open. `C-u` first opens it in another
  window, as `C-x 4 b` does. The buffers follow the display rules in Scheme like any other.
- **From outside the editor.** `vyne board [--goal NAME]` and a `vyne://board/...` link both ask
  the running editor to open the buffer in its main window, and they start the editor first if
  it is not running. **Neither opens a separate Board window.** This drops the spec's "the board
  launches directly" requirement: the *Vyne Board* launcher entry was removed on 2026-12-17 at
  the owner's word. The spec is rewritten in M57.
- **Buffers survive like agents do.** A board buffer holds no state of its own. Closing it, or
  closing every window, changes nothing for the master or the workers, and opening it again
  draws the goal from the store.

### Rule 2: the keyboard always works **(asked for by the owner, 2026-12-02; restated 2026-12-17)**

Every element of every board buffer can be reached and used from the keyboard, **at all times**.

- **Every action has a key,** shown on screen as a keycap and listed by which-key and `C-h m`.
  There is no action that only the mouse can do. The mouse is optional and does the same things.
- **Focus is always visible,** with the `accent` ring of the toolkit, and it is never lost. After
  a refresh, a new node or a worker ending, focus stays on the same item, or moves to its nearest
  neighbour.
- **Nothing traps the keys.** There are no modal dialogs: questions use the minibuffer, and
  `C-g` always cancels and returns. Live updates (the peek, the timeline, statuses) never move
  focus or take keys. While a live view is updating, the keys still act at once.
- **Every screen is the same buffer in the terminal client,** with the same keys. The outline
  view (`v`) gives the graph as rows for narrow terminals and screen readers.
- **The rest of the editor stays one key away:** `C-x b`, `C-x o`, `M-x` and the global keys all
  work in a board buffer. Only the single-letter keys are the board's.
- **It is tested.** M56 adds a scripted keyboard-only run through every screen: make a goal,
  approve its plan, move through the graph, message the master and a worker, accept, send back,
  pause and stop. It runs in the window and in the terminal client, with no pointer events.

There are four screens, drawn in the [design](../design/board-graph.md): **New goal**, **Goals**,
the **Goal** screen and **Agents**. The Goal screen puts the **master** at the centre: its panel and
timeline of what it knows and decides, the graph, and the swarm of workers around it with a live
peek of each. Every action has a key, shown as
a keycap. Focus is always visible, and the mouse is optional.

## Keys

| Where | Keys |
|---|---|
| Anywhere (each opens a buffer in the current window; `C-u` first for another window) | `C-c b t` goals, `C-c b n` new goal, `C-c b a` agents, `C-c b g` a goal by name, `C-c b m` message the master of the goal you are in; the mode line chip `● master + 3 workers · 1 needs you` opens the list of what needs you |
| New goal | `TAB`/`S-TAB` fields; from any field `C-c f` add a file, `C-c s` add the selection you came from, `C-c l` link, `C-c n` note, `C-c p` master agent; in the context list, where nothing is typed, the same without `C-c`, and `x` removes the item at point; `C-c C-c` create and plan, `C-c C-k` cancel |
| Goals | `j`/`k` move, `RET` open the goal, `n` new, `A` approve the plan, `D` drop the goal (asks first) |
| Goal | `M` focus the master panel, `TAB` between the master, the graph and the swarm; `m` message the master or the worker at point, `p` pause or resume a worker, `H` hold or release the master, `R` replace the master; `h`/`l` follow edges to what a node needs and what needs it, `j`/`k` the next node in a layer, `RET` detail, `o` open the agent's terminal, `SPC` peek, `a` accept, `b` send back with a note, `r` retry, `K` stop (asks first), `P` ask the master to re-plan this node, `F` fix a conflict, `e` edit, `+` add a node, `=` add an edge, `-` remove an edge, `v` switch between the graph and an outline, `A` approve the plan, `g` refresh |
| Agents | `j`/`k`, `RET` attach, `SPC` peek, `m` message, `p` pause, `g` go to the run's node, `K` stop (asks first), `r` restart, `x` dismiss, `a` adopt an orphan |

`v` switches to an **outline**: the nodes in dependency order, with their needs shown as text.
The same keys work there. It is the form a screen reader and a narrow terminal get.

## Remote hosts

A node whose host is a remote runs `vyne agent-host` on that machine (`board-exec` uploads the
build). The run directory and socket live there, and the engine reaches the socket through the
SSH tunnel (`board_exec::Tunnel`) that exists. If Vyne dies, the agent keeps running on the
remote. That comes last, in M57.

## Milestones, in build order

They are written into [PLAN.md](../../PLAN.md) as M51 to M57, riskiest first.

1. **M51: agent hosts that outlive Vyne.** `vyne agent-host`, its socket and log, `agent_runs`,
   the reconciler, and a test that kills `vyne server` with `kill -9` and finds the agent alive
   and reattached.
2. **M52: the goal graph model.** Node statuses and `next`, the migration (context, handoffs,
   messages), cycle checks, readiness, the event kinds, and live agent status. **(built; see
   `wiring.md`, "The goal graph".)** Node statuses sit beside the old card statuses until M57,
   since `board-ui` still reads the old ones; nothing pauses a run before M53.
3. **M53: the master.** The master run, its tools, the durable event feed with its cursor,
   decisions with reasons, validation, hold and replace, the restart path, and the headless
   fallback.
4. **M54: workers and coordination.** Dispatch, a worktree per node, handoffs down edges, new
   work, overlap events, merging, `update_from_goal`, the fixer, and pause, stop and message
   delivery.
5. **M55: agent terminals and peek.** Vyne terminals backed by a host, attach and detach, the
   headless emulator and peek.
6. **M56: the board's screens in Scheme.** The Rust layout, the Rust functions, the four screens
   with the master at the centre, as buffers in the editor's own window, messages, the keys and
   the keyboard-only test, the mode-line chip, and `vyne board` opening a buffer.
7. **M57: cut over.** Delete the kanban, rewrite the spec, wiring and design docs, run agents on
   remotes, and turn the `board` feature back on (with the owner's yes).

## Questions for the owner

1. **Talking to agents.** The spec says "no chat surface". This plan lets you send one-line
   messages to the master and to workers, and open their terminals, but shows no conversation
   view. Is that the kind of talking you want, or do you want a full conversation panel? *Answered
   2026-12-17: no conversation panel; one-line messages and the agent's own terminal stay.
   Changed 2026-12-19: one chat per goal, with its master, showing the major actions and a
   summary rather than every message.*
2. **Who accepts nodes.** You by default, with the master's verdict shown as a recommendation. Or
   should it be the master, or the master except for paths you list?
3. **The UI in Scheme rather than GPUI.** On 2026-12-02 you made `board-ui` an exception that
   is GPUI. This plan reverses that, so the board uses the toolkit and works in the terminal too.
   Do you agree?
4. **Lost agents.** A lost run, the master's included, is started again on its own up to 3
   times, resuming its session where it can. Is that right, or should it wait for you?
5. **Import.** The import review screen goes with `board-ui`. Should imported TODOs become draft
   goals, or should import be dropped for now? *Answered 2026-12-17: dropped; `board-import` is
   deleted.*
6. **Turning the board back on.** Should M57 put `board` back into the default features? *Answered
   2026-12-17: yes, in M58, which also removes `Stage` and gives remote nodes worktrees.*
