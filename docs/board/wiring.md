# How Vyne Board is wired (M33)

**On by default since M58.** `vyne-cli`'s default features are `["gui", "board"]`; the `board`
feature brings in the engine
(`vyne-server/board`, which also turns on `vyne-script/board`) and `vyne hook`, `vyne integrations`, `vyne engine`, `vyne mcp`. Without it
Scheme's `board-available?` is false, so `start.scm` leaves out the Board tile, the project
rows' board control and every `board-*` command and key (`C-c v`, `C-c b ...`, `b 1-9`), and the
Board commands of the CLI say the Board is not in the build. A build without it is
`--no-default-features --features gui`. The Board's crates are also built and tested in CI on
their own.

**Removed 2026-12-17.** The old Board window, its docked panels and the `board-ui` crate are gone: the board is buffers in the editor's own window (M56).

**The screens (M56).** `crates/vyne-script/src/board.scm` draws `*board: goals*`, `*board: new goal*`, `*NAME · goal*`, `*board: agents*` and `*board: worktrees*` (`C-c b t n g a`, `W` in the goals, `C-c b m` messages a master). Each asks the engine on a task through `%board-call` (the user's `board.` tools only, set by `launch.rs`) and reads the JSON with `%board-read`; tasks end in any order, so every answer has the number of its ask, and `%board-late?` drops one asked for before another already shown of the same thing (a failure is always said); a task's command may not take the window, so a buffer is opened by the key's own command. The engine's screen tools are in `board-sync/src/screens.rs`; the graph's layout is `board_core::layout`. `vyne board`, `C-c v`, `board-open!`, the start screen's Board controls and `vyne://board/<folder>/<goal>` links go through the server's `open_window`: it keeps the link (`set_board_link`, its project found among the goals) and runs `board-open-link` in a session with a window, or has the window process open one that runs it; `vyne board` starts the window when none runs. `vyne-server/src/board.rs`'s watcher reads `board.goals` every 2 s for the mode line's count (`set_board_summary`) and for desktop notifications (macOS; Linux through `notify-send`), which the engine's `notify` setting turns off (`M-x board-notifications`).

**Also removed 2026-12-17**, at the owner's word: `board-tray` (the menu-bar icon), the launcher
entries (`vyne launchers`, `Vyne Board.app`, `vyne-board.desktop`), `board-import` with the
engine's import commands and the orchestrator's grouping, `board.move_card`, and the Rules
screen's commands (`board.rules`, `add_rule`, `edit_rule`, `set_rule_status`, `move_rule`,
`delete_rule`, `rule_preview`, `rule_coverage`, `rules_export`, `rules_import`, `rule_draft`).
The deliverable commands stay, since they make M52's goals, and stored rules still route. The
sections below that describe these are kept as history.

The skeleton of [the spec](CLAUDE.md), and where it differs from it. The mapping onto
Vyne's server is in [vyne-integration.md](../vyne-integration.md#where-each-piece-runs).

## Crates

| Crate | Holds | Depends on |
|---|---|---|
| `board-core` | Types: `ProjectId`, `Section`, the card lifecycle (`Card`, `next`, claims), `ProjectRegistry`, `VyneAcpAgent`, the orchestrator's settings, outputs and JSON Schemas | `serde`, `thiserror` |
| `board-ipc` | The engine's socket: versioned handshake, `Status`, `Call`; `listen_with` and `Client` | `serde_json`, `thiserror` |
| `board-store` | SQLite with FTS5, migrations, the event log (M37) | `board-core`, `rusqlite` (bundled) |
| `board-sync` | The engine: sessions, heartbeats, claims, command bus, guardrails (M37); agent runs and their reconciler (M51) | `board-core`, `board-store`, `board-ipc`, `board-host` |
| `board-host` | `vyne agent-host`: one agent on a PTY of its own, outside every Vyne process; its socket protocol and client (M51) | `rustix`, `serde_json`, `base64`, `thiserror` |
| `board-mcp` | The MCP server and the `vyne mcp` relay, over `serde_json` (M37) | `board-ipc` |
| `board-integrations` | Per-agent detect/install/uninstall: Claude Code (M38), the others (M46) | `serde_json`, `thiserror` |
| `board-exec` | The local or SSH executor, OS and CPU detection, build upload, tunnels (M47) | `board-core`, `sha2` |
| `board-orchestrator` | The orchestrator: backends (`VyneAcp`, `DirectApi` with the OS keychain, M48), prompts, the capability catalogue and outcome stats (M42) | `board-core`, `keyring`, the system's `curl` |
| `board-git` | A deliverable's worktree and branch, its diff against the default branch, a commit watcher (M45; run by `board-sync`'s `CommitWatch`, M48) | `board-core`, the system's `git` |

None of them depends on a crate of Vyne's editor. The `board` cargo feature of `vyne-cli` (on by default since M58) turns on
`vyne-server/board` (the engine).
`--no-default-features` links none of it.

## One lock, two sockets

`vyne server` claims `vyne_server::socket::claim`, the `flock` beside its socket, and
then, with the lock held, listens on `board_ipc::socket_beside(socket)`: `server.sock`
becomes `server.board.sock`, in the same `0700` directory. The engine therefore needs no
lock of its own, and a crash (`kill -9`) frees both: the next server removes the stale
sockets. The names stay short because socket paths of about 100 bytes are refused.

A connection to the engine sends `Hello { version }`, is answered `Welcome` or
`Refused { reason }`, and may then ask `Status`, which says the engine's process. A
version the engine does not speak is refused. One line of JSON per message.

## `vyne board [--project ID]`

1. `vyne_server::request_window` connects to the server and sends
   `Request::OpenWindow { kind: WindowKind::Board { project }, .. }`, the request M32 built
   for editor windows, which `WindowKind` extends (`Editor` is the default, so older
   clients still work). The server passes it on to the window process connected longest.
2. If one agreed, `vyne board` exits.
3. Otherwise this process becomes the window process: `vyne_gui::app::run_board` connects
   (starting a server if none runs), declares `open_windows`, opens the Board window, and
   keeps answering `OpenWindow` requests. It leaves with its last window.

## Links (M36)

The launcher entries (`vyne launchers`, `Vyne Board.app`, `vyne-board.desktop`) were removed on
2026-12-17. The `vyne://` scheme is the main app's (`packaging/Info.plist`, `vyne-url.desktop`).
`vyne_protocol::parse_board_link` reads `vyne://board[/<project>[/<card>]]`; `vyne
vyne://board/p/c` is `vyne board --project p`, and the card rides in `WindowKind::Board` to
the window, which opens it (M39). On macOS the window process takes the link as an event (`on_open_urls`) and
requests a Board window with `request_window`, as `vyne board` does.

## The server stays

`vyne_server::serve(socket, keep)`: with `keep` the server does not quit when its last
client leaves. `vyne server` passes it in a build with the `board` feature, unless
`--no-keep` is given or `VYNE_NO_KEEP` is set (the server's own tests use it). `vyne stop` stops it; the tray's Quit comes in M37.

## Agent hosts (M51)

Every agent the engine starts runs under a host of its own, `vyne agent-host <run-dir>`, so
killing `vyne server`, the window or the engine, even with `kill -9`, leaves it running. The
plan is [graph-plan.md](graph-plan.md); the code is `board-host` and `board-sync/src/runs.rs`.

- **Starting.** `board.run_start {node, program, args, cwd, env?, role?, agent?}` writes the
  `agent_runs` row (`starting`), then `<state>/board/runs/<id>/run.json`, then runs `vyne
  agent-host <dir>` with no stdio and waits for it. That process starts `vyne agent-host
  --detached <dir>` and exits, so the host's parent is gone; the detached host calls `setsid`.
  This is the double fork done by running the binary again, as `unsafe` is forbidden. The agent
  gets `VYNE_BOARD_RUN=<id>`.
- **The host** writes `host.pid`, opens a PTY and starts the agent on it through the
  `__pty-exec` helper, which gives the agent a session of its own, so its pid is its process
  group. It writes `agent.pid`, logs to `output.log` (8 MiB, rotated once to `output.1.log`),
  keeps the last 256 KiB in memory and serves `host.sock` (`0700`): one line of JSON per
  message, `{"type":"hello"|"attach"|"input"|"resize"|"tail"|"status"|"signal"|"detach",...}`.
  Input and output are base64. `attach` is answered `ok`, then `output` lines stream between
  the replies to whatever else the client asks; `Client::ask` skips them. An attached client
  that falls behind is dropped, so it never holds the agent up. When the agent ends the host writes `exit.json`, keeps the socket for a
  minute, and quits. It touches no store, Scheme or GPUI. Every JSON file is written to a
  temporary name and renamed.
- **Start times.** `host.pid` and `agent.pid` hold the pid and the process's start time as
  `LC_ALL=C ps -o lstart=` gives it, the same on macOS and Linux without `unsafe`. A pid is
  taken for the agent only if its start time matches, so a pid used again is never killed.
- **The reconciler** runs in `Engine::open`, before any command and so before lease expiry; the
  server's board loop runs it again every ten seconds, and `board.runs` before it answers.
  The decision is the pure `decide` (table-tested); for each live run: `exit.json` or the
  host's own answer gives an exit → *exited*; the host answers → *running* (reattached); the
  agent lives with no host → its group is killed and the run is *lost* (`run.orphan_killed`);
  still `starting` within 30 s → wait; `starting` with no `host.pid` → *failed*; otherwise
  *lost*. `board.runs` also lists run directories that have no row (`strays`).
- **Claims.** A node with a live run keeps its claim with no heartbeat: `expire_leases` skips it.
- **`board.run_tail {run, lines?}`** gives the last lines from the host, or from `output.log`
  once the host is gone.
- **Linux.** A desktop may run Vyne in a systemd user scope (`app-….scope`) that is stopped when
  the app quits, which `setsid` does not leave. There `spawn` starts the host with `systemd-run
  --user --scope --quiet --collect`. Not yet tried on a Linux desktop.
- **Tests.** `crates/vyne-cli/tests/agent_host.rs` (headless: `cargo test -p vyne-cli
  --no-default-features --features board --test agent_host`) starts a counting shell loop under
  a real server, kills the server with `kill -9`, finds the agent still counting, and has a new
  server reattach with the count gone on. Killing the host instead ends the run *lost*. A third
  types to an echoing agent, attaches a second client, and signals it: the run ends *exited*
  with signal 15. Ends are recorded once: a run already ended is not changed, so two
  reconciles at once log one event.

## The goal graph (M52)

A goal is a deliverable and its nodes are its cards. Each card keeps its old status for the
current Board UI and a node status beside it (`cards.node_status`, `board_core::node`); either
set moves the other, until M57 retires the old one.

- **Calls** (`board-sync/src/goals.rs`): `board.goal` (status, nodes with *pending*/*ready* from
  their edges, context, messages), `board.add_node`, `board.add_context`,
  `board.remove_context`, `board.message` and `board.node_action` (by `user`, or by `master`
  with its reason as `note`; logged as `user_action` or `decision`). Edges are `needs`, and an
  edge that would make a cycle is refused (`node::would_cycle`).
- **Runs move their nodes.** `board.run_start` starts the node. When the reconciler ends a run
  it moves the node: a lost or failed run puts it back to open (its `LOST_LIMIT`-th lost run
  blocks it); an exit goes by `node::on_exit` (a node the agent already completed
  or failed only records it; exit 0 without a report is blocked, "ended without reporting",
  with the log's last lines; any other exit fails it).
- **`VYNE_BOARD_RUN`.** The engine sets it on an agent it starts. `vyne mcp`, and
  `vyne relay --remote` on another machine, pass it to `sync_start`, which binds the session to the live run, gives it the node's claim (kept by the
  live host, not heartbeats) and answers with the run's node and role; the relay drops a `run` the agent names itself. `vyne hook` passes it as `vyne_run`.
- **Live state.** `report_status` (only for a session bound to a run), the run's last hook event
  (`tool_use`, `permission`, `stop`) and when its agent last printed (the host's `Status`
  reply, stored by the reconciler's poll) give `node::live_state`, shown as `live` in
  `board.runs`.

## The master (M53)

`board-sync/src/master.rs`. `board.start_master {project, goal, program, args?, env?, agent?,
model?}` runs outside the lock, as `board.run_start` does. It makes the goal's plan node (kind
`plan`, stage Plan, titled "Plan") if there is none, refuses a goal whose master is live, makes
the goal's checkout with `board_git::ensure_master(root, goal)` (detached, at
`.vyne/worktrees/<goal>.master`, at the goal's branch `task/<goal>`, made from the default
branch if it is not there),
and starts the run there with role `master` and `VYNE_BOARD_ROLE=master` added to its
environment. A program named `claude` or `codex` is given the board's MCP server on its command
line (`opencode` in `OPENCODE_CONFIG_CONTENT`, with a timeout over `wait_events`' 60 s as it gives a
tool 5 s, and its prompt as `--prompt`), `vyne mcp --socket <server> --project <p>`: the engine knows the `vyne` binary and, from
`Engine::with_server_socket`, the server's socket. The run sits on the plan node,
so the plan node runs while the master plans. `vyne mcp` reads `VYNE_BOARD_ROLE` and offers a
master `board_mcp::master_tools()` (`submit_plan`, for now) besides the agents' tools.

`submit_plan` from a session bound to a master run (`run_of_session`, role `master`) is the
goal's graph. It is checked against `plan_schema` (whose items now take `agent` and `model`),
then: at most `MOST_NODES` (40) items, titles, files inside the project, every `after` naming
another item, and no cycle (Kahn's order). An item with no `after` follows the one before it.
The plan is kept as JSON in the plan node's `handoff`, and the plan node goes to *needs review*
(started again first if a send-back left it ready). A goal whose graph is made refuses another
plan: `revise_graph` changes it. `board.node_action accept` on the plan node, from *needs review*,
makes the nodes (`kind` `check` for an item tagged `check`, else `work`), their edges and, for an
item with an `agent`, the user's own pick (`record_override`), and returns `made`. `board.goal`
gives `master`: the live master run, or null. Every other session's `submit_plan` still goes to
the orchestrator's check, which refuses all but the orchestrator.

The master's other tools are in `board-sync/src/swarm.rs` (`SwarmCommand`, routed before
`Command` in `Engine::call`): `swarm_state`, `wait_events` (outside the lock, polling every
250 ms up to 60 s, from `agent_runs.cursor`; `board_ipc::LONG_POLLS` gives it 75 s), and
`worker_output`, which read; and `assign_node`, `revise_graph`, `accept_node`, `send_back`,
`answer_worker`, `escalate`, `message_worker`, `pause_worker`, `resume_worker`, `stop_worker`
and `complete_goal`, which act. Each act needs a `reason`, is refused while the goal is held
(`deliverables.held_ms`, `board.hold_master`), and is logged as a `decision`. Effects on an
agent (typing a message, signals) are `swarm::Effect`s applied after the transaction through
the run's host. `board.tick` (the server calls it every 20 s) reconciles runs, starts a lost
master again up to `MASTER_RESTARTS` (3) times, and types in undelivered messages;
`board.replace_master` starts a new master from the old run's `run.json`. A master's end does
not move its plan node.

`board_core::takeable` refuses a node of a goal that has a plan node, so `next_work`, waking
and the hook offer nobody the master's nodes; the orchestrator's host does not assign them
either. The orchestrator's host does not plan a goal whose `board.goal` has a master. Shortcut: a
master started after the host's tick still finds the orchestrator's plan, which waits for the
user like any other.

## Workers (M54)

`board-sync/src/workers.rs`. A *mastered* node is a non-plan node of a goal that has a plan
node. `board.tick` takes the engine's `beat` lock, reconciles, restarts lost masters, then:

- **Dispatch.** For each approved goal (its plan node done) that is neither held nor complete,
  every open, ready, unclaimed node with no live run gets a worker, up to *Agents at once*
  (non-master live runs count). Its agent and model are the node's assignment (else
  `claude-code`). The program is the setting `agent_program:<kind>` (an absolute path), else
  `claude`, `codex` or `opencode`. A kind with neither is left for an external agent of that kind, which
  `next_work` offers the node to. The run is started in `board_git::ensure_node(root, goal,
  node)`, which is `.vyne/worktrees/<goal>.nodes/<id>` on `task/<goal>-node-<id>`, made from
  `task/<goal>`. Its role is `worker`, with `VYNE_BOARD_ROLE=worker` and, for claude or codex,
  the board's MCP server on its command line (for Codex with the variables that bind it to its
  run, as below). A start that fails is a `dispatch.failed` event.
- **Overlaps.** Each live worker's changed files (`board_git::node_files`, committed or not)
  are compared between nodes that may run side by side. A new pair is an `overlap` event with
  `when: "running"`, told once per engine. Approving a plan logs the planned overlaps
  (`when: "plan"`).

Who accepts a node is decided in one place, `Context::users_to_accept`: the user, if the node is
marked (`cards.user_review`, the mark; `review` is the note of a send-back) or the `who_accepts`
setting says so (`user`, or `master_except` and its files match `accept_paths`); else the master.
`reviewer_why` adds that finished work is the user's while the master is held, paused or gone.
`board.goal` gives each unfinished node its `reviewer` (`user` or `master`) and `reviewer_why`, and
the counts, the header and the notifications read only that. `board.mark_review {project, goal,
node, on}` is the user's alone: a node, item N of a proposed plan as -N, or no node for the whole
goal, kept as the setting `review_all:<project>:<goal>` for nodes to come. The master marks
(`submit_plan`, `revise_graph`) and can neither take a mark off nor remove a marked node or the need
of one. On each tick a master at its prompt is told once of the nodes that wait for it
(`remind_masters`).

**Remote Control** (`board-sync/src/remote_control.rs`) is Claude Code's, of a goal's master.
`board.remote_control {project, goal, on}` types `/remote-control NAME` into it through its host (not
at a dialog); off opens the command's panel, the only way off that Claude Code has. The setting
`remote_control` starts new masters with `--remote-control NAME`. `agent_runs.remote` is `asked`, `on`
or null, and is what a resume or `R` goes by. Connected or not comes from the hooks: Claude Code sets
`CLAUDE_CODE_BRIDGE_SESSION_ID` in them while it is, and `vyne hook` hands it on as `vyne_bridge`
(`SessionEnd` is not read: a session that ends is not one turned off). What the typed command answers
is read from the master's screen, as its reason is nowhere else; the flag fails without a word, so a
master whose hook says 20 s after its start that it is not connected has the command typed once. The
link and the reason are in the engine's memory and in `board.goal_view` alone, never in the store, an
event or an agent's tool; after a restart of the engine the link comes back with the next hook.

Accepting a mastered node (`accept_node`, or `board.node_action` accept) first runs
`board_git::merge_node`, in a short-lived worktree `<goal>.merge` of `task/<goal>`. A clean
merge removes the node's worktree and is a `node.merged` event. A conflict is aborted and
becomes `MergeConflict`: the node is blocked, with a `conflict` event naming the files. The
master's `retry_node {node, note, reason}` opens it again, with the note as its review. Its
next worker runs in the kept worktree and brings the goal in with `update_from_goal`.

Worker tools: `complete_card` takes `handoff`, and `get_context` gains `nodes`, each with
`goal`, `goal_context`, `needs` (title, status, handoff), `review`, the master's `messages`
and `branch`. `report_new_work {card_id, title, why, files?}` is a `new_work` event.
`update_from_goal {card_id}` gives `{updated}` or `{updated: false, conflicts}`. A mastered
node gets no Test/Fix follow-up cards, and a node with a live worker the board started can be
claimed only by that worker's session.

## Agent terminals and Peek (M55)

- **Terminal.** A terminal buffer whose command is `["@agent-run", <run dir>]`
  (`board_host::ATTACH`, mirrored as `vyne_core::AGENT_RUN`) attaches to that run's host instead
  of starting a program: `Backend::Host` in `vyne-server/src/terminals.rs`. It sends `Attach`,
  which replays the host's ring, then `Resize` with the buffer's size. The host's `Output`
  lines are decoded into a pipe that the usual emulator thread reads. Typing and the
  emulator's replies are `Input`, resizes are `Resize`, signals are `Signal`. `Kill` (stop) is
  `TERM`. Closing the buffer, or dropping every terminal, is `Detach`, and the agent goes on.
  When the host hangs up, the end is `exit.json`'s code or signal, or "left".
- **Scheme.** `(%agent-runs)` (internal; `vyne_script::set_run_lookup`, set by the server
  from `board.runs` and `board.cards`) gives rows of label, directory and state. `C-c a g`
  `agent-run-open` reads them in a task, offers the live ones and opens
  `*agent #<run> <role> …*` (or shows it if it is running). In such a terminal, `C-] k` runs
  `agent-run-stop`, which asks, then `(signal-process! cx buffer "TERM")`.
- **Peek.** `vyne-server/src/peek.rs`: `peek(dir, lines)` attaches once per run directory,
  without a resize, and keeps a 120×40 `Basic` emulator fed on a thread until the host hangs
  up. It answers with the last rows that hold anything. The server's engine is built
  `with_peek(peek)`, and `board.run_tail` on a live run answers `{run, text, screen: true}`
  from it, or the raw tail without.

## The chat with the master

`board.goal_chat {project, goal, session?, from?}` answers with the user's messages to the goal's
masters, the major actions (`major` in `board-sync/src/screens.rs`), and what the last master's
transcript has since `from`: `entries` of kind `said`, `told` (typed in its terminal), `turn` (a
turn began) and `tool` (its name only), with `session`, `from`, `to`, `more` (ask again at once) and
`fresh` (read again from near the end). When there is none to read it has `why` instead.

The engine needs no hook for this. It chooses the session of a Claude Code master as it starts it
(`--session-id`, `with_session` in `master.rs`) and keeps it in `agent_runs.resume`; the transcript
is the file of that name in a folder of `~/.claude/projects`. A lost master goes on with that session
(`--resume`), or starts a new one if it never wrote. Codex has no such option, so its transcript is
known only from a hook: `board.hook` records the agent's own `session_id` and `transcript_path` on
the run that `vyne_run` names (`resume` and `transcript`, migration 17), and the latest wins, so that
a `/clear` is followed where there are hooks. With no transcript, the answer adds the plan node's
steps to `actions`, and a live run's `report` and `screen` (its peek).
`board-sync/src/chat.rs` opens the file only for a run on this machine, under the agent's own
folder (`~/.claude/projects` or `CLAUDE_CONFIG_DIR`, `~/.codex/sessions` or `CODEX_HOME`), named by
that session, and begun in the run's worktree. It reads at most 1 MiB a call, with no lock held; a
line still being written waits. `%board-chat-take` in `board.scm` decides which words stay.

OpenCode keeps its sessions in SQLite (`~/.local/share/opencode/opencode.db`, or under
`XDG_DATA_HOME`, or `OPENCODE_DB`), not in a file each. `board-sync/src/opencode.rs` reads them there:
opened to read only, the session that its server named (`agent_runs.resume`) or else the newest
begun in the run's worktree since it started, which must be one of that worktree. `from` and `to`
are the row of its last `part` read. SQLite is asked for a part's text or its tool's name alone, so
thinking and what tools were given and printed stay in it; at most 200 parts a call, none over
4 MiB, and a text still being written waits. The words are read from there and not from the agent's
server because they stay after the agent ends, and because the server gives a message only whole,
with all its tools printed. Text as it is written is in the server's events, but the host reads
those, and to pass every word on to the engine is more than a chat read every 2 seconds is worth:
it is not shown. `note` is why a live run's state is not known (`agent.note`, below).

## Agents on other machines, and the cut-over (M57)

A node whose host is another machine (its own, its goal's, else the *Agents run on* setting,
`Context::host_of`) gets its worker there. `dispatch` hands it to `start_remote_worker`, which
calls `start_run` with `host`: the row is written with the host, then
`board_sync::Remotes::start` runs outside the store's lock. The server gives the engine its
`Remotes` (`vyne-server/src/remote_board.rs`, `Agents`): it readies the project in the
*Agents run on* folder there (`vyne_script::ready_remote_project`, which clones it), installs
this build and tunnels the engine's socket for the agent's tools (`with_tools`, M41's
`board_exec::Session`), writes `run.json` to `~/.vyne/runs/<run>` there and runs
`vyne agent-host` on it over `ssh`, its output to `start.err` so that `ssh` returns. The row is
then told that directory. Each beat (`board.tick`, 10 s) `watch_remote` asks every live remote
run's directory, one `ssh` each, for `exit.json` and whether `host.pid` still runs; the
reconciles the screens ask for read what the last beat saw and never `ssh`. A host that does
not answer leaves its runs as they are. Since M58 each remote node has a worktree there
(`.vyne/worktrees/<goal>.nodes/<id>` in the project's folder, on `task/<goal>-node-<id>`, made
from the goal's branch that `board_git::push_goal` sends), kept as the run's `worktree`.
`accepting` asks `Remotes::bring` to commit what it left and fetch its branch
(`board_git::fetch_node`), merges it as a local node, and `Remotes::forget` removes the
worktree there. `M-x board-agents-run-on` sets `agent_host` and `agent_root`; the old `board-dock-*` commands, kept for version 1, now show the goals.

Shortcuts, each a follow-up: the master always runs here; a remote worker has no worktree of its
own, and its work is brought back by hand; a remote run cannot be peeked, tailed or opened from
here (that wants a tunnel to its `host.sock`); a pid reused after the remote's reboot reads as
alive.

The kanban's last pieces went in M57: `place_card` (cards list in the order made; the store's
`position` column stays), and `WindowKind::Board` now carries a goal, not a card
(`vyne board --goal`). `Stage` stays: routing rules match on it, and deliverables without a
master still go Build then Test; in a goal with a master it does nothing (`follow` stops there).

## The engine (M37)

`vyne-server` (feature `board`) opens the store at `<state dir>/board/board.db` and passes
`board_sync::Engine` to `board_ipc::listen_with`, so the engine lives in the server process
under its lock. Vyne's known projects (the `projects` file of the state directory, as
`(known-projects)` keeps it) are its `ProjectRegistry`; a project's id is its root path.

- **Commands.** `board-sync`'s `Command` is the one bus. Agents' tools have plain names
  (`sync_start`, `next_work`, `claim`, `release`, `get_context`, `search_knowledge`,
  `record_knowledge`, `report_step`, `attach_screenshot`, `ask_user`, `complete_card`,
  `fail_card`); the board's own start with `board.` (`add_card`, `assign`, `answer`,
  `retry`, `cards`, `card`, `sessions`, `settings`, `set_setting`, `projects`,
  `add_project`, `remove_project`, `heartbeat`, `end_session`) and `tools/list` never
  offers them. Each runs alone in one transaction with its event in the log; a refusal
  rolls back. Lapsed leases are found at the start of every command.
- **Sessions.** `sync_start` makes one; it counts as live for 60 s since it was last
  heard. A claim's lease is 60 s and every heartbeat extends it. The relay heartbeats
  every 20 s and ends the session when the agent closes its end, freeing what it held.
- **Guardrails.** Sizes, NUL bytes, file names relative and without `..`, only the holder
  reports on a card, only the assigned kind of agent claims, a session touches only its
  project's cards, and pausing refuses agents (not the user).
- **`vyne mcp [--project ID]`.** Dual-era MCP over stdio: see `board-mcp`'s module docs
  for what was checked (current revision 2026-07-28, with the 2025-11-25 handshake
  still served). It adds `session_id`, `cwd` and `project` to calls, so agents see
  neither. With no engine it starts `vyne engine --background --socket S` detached and
  waits up to 60 s. Needs the `board` feature.
- **`vyne engine --background`.** Runs the server (kept up) with no window. If a server
  already runs it exits with code 3: that server is the engine. `vyne stop` stops it. Its
  menu-bar icon (`board-tray`) was removed on 2026-12-17; M56's mode-line chip counts agents.
- **Not built.** Acting on `keep_background` and `start_at_login` is an open M37 item (the
  Settings screen keeps them). Orchestrator tools (M42) come later.

## Claude Code (M38)

`board-integrations` (`serde_json` with `preserve_order`, `thiserror`) holds the `Adapter`
trait (`detect`, `status`, `config_diff`, `install`, `uninstall`; the last two take a
`Scope`) and the Claude Code adapter. What was checked of Claude Code's MCP and hook
configuration is in its module docs. In short: user scope writes MCP `vyne-board`
(`<vyne> mcp`) to `~/.claude.json` and hooks to `~/.claude/settings.json`, project scope to
`.mcp.json` and `.claude/settings.local.json`, and the desktop app's
`claude_desktop_config.json` gets the MCP entry if it exists. Hooks: `SessionStart`,
`PostToolUse`, `Stop`, `SessionEnd`, each `<vyne> hook <Event>`. Agents the board starts do not
need the install ([below](#hooks-and-tools-of-one-run)).

- **`vyne integrations install|uninstall|status [--scope user|project] [--dry-run]`**
  prints the diff, then writes. Files keep their order, indentation and final newline;
  a moved `vyne` is found by its hooks and its path rewritten; a file that is not JSON is
  never written. With `--editor` it writes the editor's own MCP entry instead, with no
  hooks ([Other programs](../site/outside.md#setting-up-agents)).
- **`vyne hook EVENT [codex]`** reads the event on stdin, sends `board.hook` to the engine (started
  if none runs, except for `SessionEnd`) and prints the answer. It exits 0 even when the
  board cannot be reached, so it never shows Claude Code an error.
- **`board.hook`** (engine). A hook is matched to
  the live session of its agent (`claude-code`, or `codex` when the payload's `vyne_agent`
  says so) of the same `cwd`, which `vyne mcp` made if the agent has the
  board tools, else one is started. Every hook counts as hearing from the session. A
  `PostToolUse` of `Edit`, `Write`, `MultiEdit`, `NotebookEdit` or `Bash` becomes a step of
  the card that session holds; reading tools are not steps. No hook ends a session (`SessionEnd`
  also fires on `/clear`): a quiet one lapses in 60 s. Two Claude Code windows in one
  directory share a session, unless they run in Vyne terminals: `vyne hook` passes the tab
  (`VYNE_BOARD_TERMINAL`) as `vyne_tab`, and the hook then takes only that tab's session.
- **Codex reports idle** with the same two marks. `vyne integrations install --agent codex`
  adds `UserPromptSubmit` and `Stop` hooks (`vyne hook <Event> codex`) to `~/.codex/hooks.json`,
  after any already there; Codex runs them only once trusted with `/hooks`. Its MCP entry has
  `env_vars = ["VYNE_BOARD_TERMINAL"]`, since Codex gives MCP servers few variables. It leaves
  out `VYNE_BOARD_RUN`: a Codex started by hand in an agent's shell would take that agent's run.
  The board's own runs, and agents on another machine, are told of the server on the command
  line, with the run and the role too (`codex_server` in `board-integrations`). Vyne
  starts a local `codex` with `--no-daemon`: Codex's shared daemon would give hooks and the
  MCP server the daemon's environment, not the tab's. The relay names Codex's client
  (`codex-mcp-client`) `codex`. No `PostToolUse` or `SessionEnd` hook is added for Codex, and
  none on a remote host, so a Codex there is not woken.
- **Sessions are reused.** A session that completed or failed a card may claim another, and
  once idle is woken with it (below), so tabs do not pile up. A reused session is not offered
  a card whose picked model it did not record (`runs_model`). A `Stop` is answered `{}` (it
  logs `agent.idle`): there is no Stop that pushes the next card.
- **Cards that need others** (`card_needs`, `Card.needs`, `board.set_needs {card_id,
  needs}`, logged `card.needs_set`). A card waits until every card it needs is completed
  (`board_core::waiting_on`); same project only, never itself, no cycles. A card is takeable
  (`board_core::takeable`) when it waits for nothing and none of its planned files is in a
  card another agent holds in the project. Only takeable cards are offered (`next_work`, the
  wake, the starts); `claim` of a waiting card is refused with the card it needs. A plan's
  item says what it needs with `after` (item numbers; left out, the item before; `[]`, none),
  which approving the plan turns into needs. In the card panel `N` edits them.
- **Starting agents** (`board.wake` answers `starts` too). While `spawn_agents` is on (the
  default; "Start agents for waiting cards" in Settings), each tick the engine picks cards
  that wait for an agent (queued for anyone, or assigned to Claude Code or Codex), up to
  Agents at once less the agents still starting, one agent at a time in a project (it shares
  one checkout), each card once in 2 minutes (`card.agent_started`). The server starts each
  as `s` does, in a terminal of the editor in the card's project, told to claim it, without
  showing it (`agent-terminal-start-quietly`; `C-c a o` shows it). This is Vyne starting
  agents, not the engine: with no editor open nothing is started. None is started in a project
  with an idle agent that can take one of its cards, or a card offered in the last 2 minutes.
  An idle agent is not woken in a project where another holds a card or was just offered one,
  nor with a card an agent was just started for.
- **Waking an idle agent** (`board.wake {tabs}`). A Stop that offered nothing logs
  `agent.idle` for the session, a `UserPromptSubmit` logs `agent.busy`. Every 20 s the Vyne
  server (`launch.rs`, thread `vyne-board-wake`) sends the engine the agent terminals still
  running; the engine answers `{tab, prompt}` for each live `vyne_terminal` session whose last
  mark is idle, holds no card, was offered nothing in the last 2 minutes,
  with a card offered to its agent that nobody was offered in that time, up to
  Agents at once, whose model it can run (a picked model only where the session recorded that
  exact name), logging `card.next_offered`. The server types the prompt into the tab
  (`agent-terminal-wake`, `send-to-process!` with echo, which in a terminal types keys) and
  Enter half a second later, so the agent reads it as typed, not pasted (Codex takes an Enter
  within 120 ms of a burst as a newline). Only agents in
  Vyne terminals can be woken: nothing reaches an agent waiting at its prompt elsewhere.
- **Models** (`board.assign {card_id, agent, model}`, settings `model.claude-code` and
  `model.codex`). `m` in the card panel picks the agent and model a card runs with (Claude
  Code's `opus`, `sonnet`, `haiku`, an agent's model in Settings, or its own default); the pick
  is the card's assignment, which the orchestrator never overrides. An agent Vyne starts for a
  card (`s` or the starts) is given `--model` with the card's model, else its agent's model in
  Settings, else none (`vyne_server::agent_args`).
- **Agents run on** (`agent_host`, a host as `vyne_acp::remote::Remote::parse` takes it, ""
  for this machine) and **Projects there** (`agent_root`, `~` when ""), on the Settings
  screen; the engine refuses a value starting with `-`, a control character, or a host with
  a space. `s` puts them in `Job::Start.remote`; the window's `start` closure (on the Board's
  job thread) runs `vyne_script::ready_remote_project` (connect, asking a password through `vyne askpass` at
  the server's socket; clone into
  `root/<project folder name>` when missing, no carry), then `Request::AgentTerminal` with
  `host`, which the server queues with `queue_agent_terminal_on` (`ssh -t host 'cd … && exec
  …'`); the Board's tools reach it through the tunnel (M41). The host is per card:
  `Card.host` (column `host`, `board.set_host {card_id, host}`, logged `card.host_set`, or
  `host` in `board.add_card`), else `Deliverable.host`, else `agent_host`; `local` is this
  machine over the setting, empty follows the next. `engine.host_of` resolves it for the wake
  `starts` (`start.host`, `start.root`) and for the card's detail (`runs_on`), which `s` uses
  once the panel is open. `o` in the card panel lists the machines (`Job::Machines`, from `Host.machines`, which is `vyne_script::remote_hosts`: the hosts of `~/.ssh/config` and the tailnet's) in a menu (`Then::Host`) whose items begin with the host, and `other…` types one; the deliverable editor has a Host
  field. `Remote::parse` is not run by the engine: the server refuses a host that starts with
  `-` or holds a space or control character, and `ssh` does the rest.
- **Agents at once** (`max_agents`, 1 to 20, default 3, on the Settings screen): how many
  sessions may hold cards across the board. `claim` by a session beyond it is refused, and
  `s` starts no agent.
- `uninstall` of a file that was `{}` before the install removes it. The Agents screen is
  [M39's](#board-ui-m39).
- **Not verified.** The install was not run against a live `claude` or the desktop app; its
  formats are from the documentation, whose hooks page was only partly readable. The same hooks
  given to one run were, with 2.1.353 ([below](#hooks-and-tools-of-one-run)). Whether the
  desktop app's Code tab reads `~/.claude.json` and `settings.json` is assumed.

### Hooks and tools of one run

An agent the engine starts gets the hooks and tools of the engine's own build, whatever the
user has installed, so a build of a branch runs its own.

- **What it is given.** `with_board` (`board-sync/src/master.rs`) adds to Claude Code's command
  line `--settings` with the installer's hooks (`claude_code::run_hooks`, from `EVENTS` and
  `edit_hooks`, and no other setting), then `--mcp-config`, last. A hook reads
  `<vyne> hook <Event> --injected --socket <the engine's socket>`, shell-quoted. Workers and
  first masters get it as they start; `start_again` (a master resumed or replaced) takes out
  what the old start added and adds this engine's. A path that is not UTF-8 leaves the hooks
  out, and the agent starts.
- **Counted once.** Claude Code adds `--settings` hooks to the user's, so installed ones fire as
  well, perhaps from an older `vyne`. `vyne hook --injected` marks its payload
  (`vyne_injected`); for a run whose `run.json` holds injected hooks (`master::has_own_hooks`),
  `board.hook` answers an unmarked event with `{}` and does nothing else. Runs started before
  this, and sessions the user starts, count as before. A run's hook starts no session: its
  first comes before the `sync_start` that binds one, and would leave a second.
- **Which engine.** The socket is in the command, and `start_run` sets `VYNE_SOCKET` on a run
  here, so that installed hooks reach the same engine, not the installed app's, where the run's
  number would be another run's. Left: if that engine is down, the first hook to fire
  starts it, and an installed one starts the installed build on that socket and store.
- **Which tools win.** Tried with Claude Code 2.1.353: a `vyne-board` of `--mcp-config` wins over
  one of the user's or the local scope, and their other servers stay. A project's `.mcp.json`
  with one was there too, but unapproved, so that case was not seen.
- **Another machine.** `remote_board::add_hooks` gives the `vyne` installed there and the
  forwarded socket, with `--remote`: that socket is the engine's own, and no engine is started
  there.
- **OpenCode, through its server.** It takes hooks only from a plugin. A plugin was tried (1.19.6):
  in each new folder OpenCode first installs its plugin package from the network, 47 to over 80 s
  at full load, and every node has a new worktree. Its terminal UI serves an HTTP API when it is given
  `--port`, so the run's host uses that (`board-host/src/opencode.rs`). It is the host and not the
  engine, so that the same works on another machine, the engine's beat never waits for a server, and the
  password stays in the memory of the host and the environment of the agent.
  - *Start.* `start_run` puts the words of the hook in `run.json` (`hook`: `--injected --socket S`, with
    `--remote` on another machine). The host asks `opencode --version`; for 1.19 or a later 1.x it
    adds `--port` (a free one) and `--hostname 127.0.0.1`, which win over a `server` in the user's
    configuration (tried with `mdns` and `0.0.0.0`), and sets `OPENCODE_SERVER_PASSWORD`, 16 bytes
    of `/dev/urandom`. An agent's own commands can read that variable, as it is theirs.
  - *Listening.* It opens `/event` (HTTP/1.0, so the stream is not chunked), then asks
    `/permission`, `/question` and `/session/status` for what waits already. Every read has a limit
    and 30 s at most; the stream has a heartbeat each 10 s. Lost, it is opened again each second.
  - *Telling.* A turn begun is `UserPromptSubmit`, ended `Stop`, a permission or question asked
    `PermissionRequest` and its answer `PreToolUse`, a finished tool `PostToolUse` with its name and
    its command or file, and never its output: `vyne hook <Event> opencode --injected …`, the
    same way in as Claude Code's. A subagent's counts as its session's. While the board cannot be
    reached only the last is kept, and tried each 10 s.
  - *Waiting.* For OpenCode a permission holds until an answer comes, whatever is painted meanwhile
    (`runs::asks`), and `deliver` types nothing then, nor at a dialog seen on the screen.
  - *Session.* A master started again has `--session <id>` if the database still has it. OpenCode
    drops a `--prompt` given with it, so the host sends the prompt to `/session/<id>/prompt_async`.
  - *Configuration.* `run.json` holds the board's part of `OPENCODE_CONFIG_CONTENT`. One the user
    set is in the environment the host has, and is merged where the agent starts, as it may hold keys.
  - *Failing.* Another version, or no answer for 60 s, leaves the agent running as before, with the
    reason in the run's `agent.note`, which the chat shows. Without a server a master started again
    begins a new session, as its prompt could not be sent.
  - *OpenCode 2* has other plugins and another API (opencode.ai/docs describes it); not tried.
- **Codex gets none.** Tried with Codex 0.160.0: it takes hooks from `-c hooks.<Event>=[...]`
  (its docs do not name this way), but they need the user's trust, by hash. Its screen stops at
  *Hooks need review* before the first prompt, where a worker would wait with nobody there, and
  `codex exec` skips them. Only `--dangerously-bypass-hook-trust` gets past it, which the board
  never uses. Codex's hooks come from `vyne integrations install --agent codex`; its tools are
  per run, as Claude Code's are.

## Knowledge (M44)

- **Store.** Migration 2 adds `knowledge.status` (`active`, `resolved`, `superseded`) and
  `knowledge_files(knowledge, file)`, filled from the `files` JSON of entries that
  already exist. An entry links to one card (`card`) and to any number of files. FTS5
  (`knowledge_fts`, words quoted, prefix match) and every read skip closed entries.
- **`record_knowledge`** takes an optional `supersedes` (an entry id of the same project).
  The old entry is closed in the same transaction: a known issue becomes `resolved`,
  anything else `superseded` (`KnowledgeKind::closed_as`). Closing twice is refused.
- **Injection.** `sync_start` and `get_context` return at most 20 active entries: those
  linked to the cards the session holds or to their files first, then the project's
  conventions, known issues and decisions, then the latest. Nothing is read from a
  session's `cwd`, so at `sync_start` (nothing held yet) the first group is empty.
- **Not built.** Editing an entry's text. The Knowledge screen is [M39's](#board-ui-m39).

## More agents (M46)

- **Adapters.** `board_integrations::others::Tool` with a `Kind`: Codex and ChatGPT desktop
  (TOML block in `~/.codex/config.toml`, project `.codex/config.toml`), Gemini CLI
  (`~/.gemini/settings.json`), Copilot CLI (`~/.copilot/mcp-config.json`), Cursor
  (`~/.cursor/mcp.json`), Amp (`~/.config/amp/settings.json`, key `amp.mcpServers`, plus a
  block in `~/.config/amp/AGENTS.md`), Goose (`~/.config/goose/config.yaml`, inside
  `extensions:`), OpenCode (`~/.config/opencode/opencode.jsonc` if there is one, else
  `opencode.json`, or `opencode.json` in the project; key `mcp`, an entry of `type: "local"`
  with the command as one list and a timeout over `wait_events`' 60 s; a `.jsonc` with comments is refused), Aider (nothing to
  write). JSON files are merged like Claude Code's;
  TOML, YAML and Markdown are not parsed: Vyne owns a block between marker lines, and
  uninstall gives back the original bytes. A JSON file is re-rendered with its own indent,
  so a file whose inner objects were written compactly on one line comes back expanded.
  `vyne integrations install|uninstall|status --agent NAME|all`.
- **Not built.** The generic ACP adapter (see PLAN.md, M46), hooks for these tools but Codex, and
  instruction blocks other than Amp's. OpenCode's "V2" layout (`mcp.servers.<name>`) is
  not written: the files OpenCode reads today put servers directly under `mcp`.
- **HTTP.** `vyne mcp --http PORT` serves `POST http://127.0.0.1:PORT/mcp` for clients
  that take only a URL: loopback only, `Authorization: Bearer` with a token in
  `<state dir>/board/http-token` (mode 0600), `Host` and `Origin` limited to local names,
  `GET` answered 405. All its clients share one engine session. `vyne mcp --rotate-token`
  writes a new token; a running endpoint keeps the old one until restarted.
- **Terminals.** `board_core::TerminalLauncher` and `TerminalRequest::agent`, which sets
  `VYNE_BOARD_TERMINAL`; `vyne mcp` with that variable set makes `vyne_terminal` sessions
  and sends the tab with `sync_start` (`Session.tab`, migration 9). `VyneTerminals` in
  `vyne-script` implements the trait; see [the contract](../vyne-integration.md#terminallauncher).
- **ACP versions.** `vyne-acp` writes `<state>/board/acp-agents` (agent, command, version
  asked and settled); the Agents screen lists it through `Host.acp`. There is no generic ACP
  adapter: an ACP agent is configured per session, not by a file.
- **Not verified.** Nothing was run against a live Codex, Gemini, Copilot, Cursor, Amp or
  Goose, and the pages were read through a fetch tool that summarises. Cursor's page
  redirected away, so its format is from a search result that cited the official page; the
  trust prompt for workspace servers (Amp, Claude Code's `.mcp.json`) is not handled.

## Board UI (M39)

*Removed 2026-12-17 with `board-ui`: what follows, to the next `##`, is how the old window worked.*

`board-ui` is three layers, and only the last needs a window (macOS):

- `model` and `engine`: the engine's answers as plain data (`Snapshot`, `Detail`), the
  lanes and columns cards fall into (`layout`), how focus moves (`step`), the card chip,
  and the calls (`poll`, `knowledge`, the Agents screen's `diff` and `apply` over
  `board-integrations`). They hold no GPUI.
- `state`: one `State` that every key and every reply goes through. A key may leave `Job`s
  (a `board.` command, a knowledge search, a diff); the window runs them off the UI thread
  and gives back `Reply`s. All the keyboard behaviour is tested here, without a window.
- `window` and `screens`: GPUI. Drawing only, with the `Look` the host last set (see
  below), or `NIGHT` and `DAY`, chosen by the window's appearance.

`board-ui` links no Vyne editor crate and none of the engine (`board-store` and `board-sync`
are dev-dependencies, so a test can run a real engine). It only asks over `board-ipc`;
`board-sync` is the only thing that changes the board. Writing an agent's config on the
Agents screen is not engine state: it is `board-integrations`, as `vyne integrations`.

**Live.** There is no push channel in `board-ipc`, so the window polls. Each second it asks
`board.changes {after}`, which returns the last event's number, and refetches cards,
sessions, projects, remotes and settings when it moved (and on every fifth poll, for the
sessions' ages). It keeps no connection: each poll connects, so an engine that restarts
is found at the next one, and the header says why when it cannot be reached.

**Host and docking (M46).** `Options.host` carries two closures from the window process:
`jump` (a session's tab: `Request::JumpTerminal` to the server, which runs the
`agent-terminal-jump` command in a session), `start` and `acp` (the listing above). `t` on the
Agents screen and in a card's panel runs `Job::Jump`. `s` in the panel of a card that waits
for an agent (queued, assigned or waiting) runs `Job::Start`: `start` runs the card's agent,
Claude Code if none (`claude`, or `codex`; no other yet), in the project's root, with a
first prompt to claim card #N and do it (`board_ui::state::start_prompt`). The window asks
the server (`Request::AgentTerminal`), which queues it with `queue_agent_terminal` and runs
`agent-terminal-start-queued` in a session. The engine still starts no agent: Vyne does. `board_ui::Dock` is the same screens
as an entity the `vyne-gui` `Editor` hosts below its text (`board-dock!` sends
`Action::OpenBoard("dock:<panel>")`, which the server maps to `WindowKind::BoardDock`);
digits 1-5 switch tab (Board, Needs You, Knowledge, Deliverables, Settings), `Esc` with nothing to dismiss hands the focus back. The needs-you
panel is `State::show(screen, needs_only)`. Never seen in a real window.

**New engine commands.** `board.cancel` (the lifecycle's `Cancel`: any unfinished card goes
to Failed and loses its holder, and can be retried), `board.changes`, `board.knowledge
{project, query?, limit?}`, and the setting `http_port` in `board.set_setting`.

**Keys.** Every key is also drawn as a keycap in the sidebar. `1` to `7` change screen
(the sidebar's order), `C-x p p` picks the project in a menu, `P` pauses sync. Workflow:
`hjkl` or arrows move between cards (across columns, and into the lane above or below
at the nearest column that has cards), `z` folds a lane, `/` filters, `RET` opens the panel
and `q` closes it, and in the panel `r` retry, `a` reassign (a menu), `c` cancel (twice), `i`
answer, `u` rule (not built). A card that asks puts the answer box in front: typing is
text there, `RET` sends, `Esc` leaves it. Projects: `RET` `a` `x` (twice). Agents: `c`
connect and `d` disconnect show the diff first, `RET` writes it, `Esc` leaves it. Knowledge:
`/` searches as you type, `RET` shows an entry's text. Settings: `RET` toggles or edits.
Anything that changes something hard to undo takes its key twice.

**Opening a card.** `WindowKind::Board` carries `card`; `vyne://board/<project>/<card>`
names the project by its name with anything but letters, digits, `.`, `_` and `-` turned
into `-` (a link takes no percent-encoding, and a project's id is a path). The window
finds the project by id, name or that form, then opens the card's panel.

**Needs You notifications.** `board_ui::notify::watch` starts one thread per window process,
from `vyne-gui` for any window, which asks `board.cards` every 2 s. A card that newly
needs the user (those already waiting when the process starts are not news) shows a
notification with the question; its click runs `open vyne://board/<project>/<card>`. The
tray does not notify, so nothing does while no window process runs.

**Known gaps.** No scrolling to a card inside a column, only to its lane; "Jump to terminal" for M46's launcher; the saved HTTP port is not yet read by
`vyne mcp --http`. The window has been compiled and its state machine tested, and has not
been looked at on screen.

### Mouse, drag and drop, drafts, look and isolation (2026-12-03)

- **Drafts.** `board_core::Status::Draft` is a status, not a flag, so every path that
  picks work up (`route` wants `Queued`, `wake` `WaitingForAgent`, `next_work` `Assigned`,
  `Card::claim`/`assign` their own) passes drafts over with no check of its own. The
  lifecycle gains `Shelve` (unheld Queued, Assigned, WaitingForAgent or Failed to Draft,
  dropping the agent), `Promote` (Draft to Queued) and `Restage` (a draft stays one; the
  others are queued again with no agent, since rules match on stage), in the table test.
- **Order.** Migration 8 adds `cards.position`; `Reader::cards` orders by it, a new card
  goes last, and `Tx::place_card(card, before)` renumbers the card's project and stage.
  `board.move_card {card_id, stage, draft, before}` is the one move: shelve or promote,
  restage, place, then `route`. `board.add_card` takes `draft`. Both are the user's
  commands (`is_agents` lets them through while sync is paused).
- **Isolation.** `before` must be of the card's project; a session of no project is
  offered no card and `card_of` refuses it every card (it could take any before); the
  overlap warning on `claim` compares only cards of the claimed card's project (paths are
  project-relative); import settings are kept per project under `import:<project>`, with
  `import` as the defaults a project starts from (`board.import_settings` and
  `board.set_import_settings` take `project`; the window sends the one shown). Still
  global, by design: the orchestrator's settings and budget, `paused`, remotes, the HTTP
  port, and `*` rules.
- **Keys and mouse in `state`.** `H` `J` `K` `L` on Workflow move the focused card
  (`model::moved` says where: up and down the column and on across lanes, or into and out
  of Drafts), and `State::drop_card(card, lane, col, before)` is what a drop calls; both
  end in the same `board.move_card`, which a test checks. `n` asks for a draft's title.
  `State::actions(card)` lists (label, key) for the right-click menu, `Then::Press` presses
  the chosen key (opening the card's panel first for the panel's keys); `point`,
  `choose_row`, `pick_project`, `fold` and `click_card` are the clicks.
- **Mouse in `window`.** `Board` keeps a `WeakEntity` of itself, so `Board::act` makes
  listeners without a `Context` and the screens did not need one threaded through.
  `pointed` makes a list row clickable (click, double click, right click), `root_mouse`
  gives the keyboard back on any click, closes a menu clicked outside of and opens the
  screen's menu on a right click elsewhere. A card is `on_drag` with a `Dragged` value;
  each card is `drag_over`/`on_drop` (lands before it: an accent line above it), and each
  column is too (lands at its end; tinted by `Dragged::fits`). The lanes scroll both ways.
- **Look.** `board_ui::Look` (interface font, size, line height, editor font size, both
  palettes, an appearance override) is a GPUI global set with `board_ui::set_look`, which
  refreshes the windows when it changed. `vyne-gui`'s `app/board_look.rs` builds it from
  the same `Style` editor windows draw with (`vyne_client::look::Palette::metrics`, and
  `own_foreground`/`own_background` of the faces, each falling back to Night or Day): an
  `Editor` sets it after every batch it receives, and `vyne board`'s own process sets it on
  every `ServerMessage::Style` its connection gets. `Palette::t` and `Palette::r` scale the
  design's text sizes and row heights by the interface size over 14 and the line height
  over 22; the root sets the font family and the editor's line-height ratio.

### Attachments (2026-12-03)

- `board_core::Attachment {id, card, project, kind, title, body, at_ms}`; `kind` is
  `image | file | text | link`, and `body` is the kept path, the text, or the URL.
- Store migration 9: the `attachments` table. `Reader::attachments(card)` reads only rows of
  the card's own project; `Tx::add_attachment` writes the card's project.
- `board.attach {card_id, title?, path? | text? | url?}` and `board.detach {attachment_id}`
  are user commands (outside `is_agents`). A path is checked as screenshots are
  (`checked_file`: absolute, a file, at most 20 MiB), then copied by `keep` to
  `<root>/.vyne/attachments/card<id>-<ms>-<name>`, beside a `.gitignore` of `*`. No known
  root: refused. Detach deletes the copy only when it is inside that folder.
- Agents: `card_with_attachments` puts `attachments` into each card of `next_work`, `claim`
  and `get_context`'s `holding`; `board.card` returns them for the panel.
- UI: `Target::AttachText / AttachLink`, `Then::Attach`, and `Job::PickFiles`, which
  `Board::after_change` takes for itself to show `cx.prompt_for_paths` on the main thread.
  Cards and the panel take `ExternalPaths` drops (`State::attach_paths`).

## Remotes (M47)

`board-core::Remote` is the config: name, host, port, user, auth (`Default`, meaning the
user's own `ssh_config`, agent and keys, or a key file; no password is ever stored) and an
optional jump host. The engine keeps the list as JSON in the `remotes` setting (no
migration) and offers `board.remotes`, `board.set_remote` (adds or replaces by name) and
`board.remove_remote`. Fields that `ssh` would read as options (a leading `-`) or that have
spaces are refused.

`board-exec` runs the system's `ssh` (`-o BatchMode=yes`, `-p`, `-i`, `-J`, `-l`, then `--
host script`), so there is no SSH library. For a remote it does, in order:

1. **Detects** the target with `uname -sm`: Linux and macOS, x86_64 and aarch64, to the
   triples `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`
   and `aarch64-apple-darwin`. Anything else is `Error::Unsupported`, which says the OS
   and CPU, for the UI to show.
2. **Installs** `~/.vyne/bin/<triple>/vyne`. The local build is `<builds dir>/<triple>/vyne`,
   or the running executable when the remote has the same triple. With none, `Error::NoBuild`
   names the triple. The remote's `sha256sum` (or `shasum -a 256`) is compared with the
   local hash and the upload (`cat` into `vyne.part`, then `mv`) is skipped when they match;
   after an upload the hash is checked again. Linux builds are `gnu`, not `musl`: the
   build for a remote has to be made by the release process, which is not in place.
3. **Tunnels** with `ssh -N -R $HOME/.vyne/run/engine.sock:<engine socket>` (with
   `ExitOnForwardFailure` and `StreamLocalBindUnlink`), and waits until the remote socket
   exists. Dropping the `Tunnel` kills `ssh`.
4. `Session::command` is what the agent's MCP config on the remote runs:
   `~/.vyne/bin/<triple>/vyne relay --remote --socket <that socket>`.

`vyne relay --remote [--socket S]` is the same stdio MCP relay as `vyne mcp` (board-mcp's
`Relay`), except it never starts an engine and its socket defaults to
`$HOME/.vyne/run/engine.sock`. It reads `VYNE_BOARD_RUN` and `VYNE_BOARD_ROLE` as `vyne mcp`
does (`own_run` in `vyne-cli/src/engine.rs`), so a worker there is bound to its run. The engine
believes neither: a run that does not live is refused, the node and role are those of its own
row, and `VYNE_BOARD_ROLE=master` only lists the master's tools, whose calls are refused to a
session whose run is not a master's. It does not check that the run is of that machine: the
tunnel carries the engine's whole socket, so a machine that agents run on is trusted with the
board. Codex hands its MCP servers few variables, so `codex_server` names these in `env_vars`,
here as for a run on this machine.
`board-ipc`, `board-mcp` and `board-exec` are linked
always, and `vyne-cli` built with `--no-default-features` (the build a remote gets) has
no GPUI or SQLite; the `board` feature is only the engine.
`vyne mcp` still needs `board`.

`Executor::fetch` and `put` read and write files on the target (artifact sync, one file
at a time). Initial sync of a remote project is not wired: the scan is M44's.

Tests use `crates/board-exec/tests/fake-ssh`, a script that runs the command here with a
sandbox `HOME` and turns `-R` into a symlink; `vyne-cli/tests/remote.rs` runs a fake agent
through a real engine, an uploaded build and the tunnel. No real host is reached.

The Remotes settings are in the Settings screen (M39). Not built: one shared connection per host; passwords and
unknown host keys (with `BatchMode` they fail, so the user connects once with `ssh`);
the engine does not yet open a `Session` when a remote project is connected.

**An agent started on a host** (M41: the Board's `s` or the engine's own start, with Agents
run on set) is given the Board's tools. The server that hosts the engine opens one `Session`
per host and keeps it while it runs (`vyne-server/src/remote_board.rs`), which installs this
build there and tunnels the engine's socket, then adds the MCP server to the agent's command
line: `--mcp-config` for Claude Code, `-c mcp_servers.vyne-board.*` for Codex, each running
`vyne relay --remote --socket S --project <the project's folder here>`. The agent's terminal
tab goes along in `VYNE_BOARD_TERMINAL`. When the host cannot be set up, `s` still starts the
agent and says why it has no tools; the engine's own start starts nothing. A build for the
host's OS and CPU must be this one's or in `<data directory>/builds/<triple>/vyne`.

## Initial sync (M40)

*Removed 2026-12-17 with `board-import`: kept as history.*

`board-import` finds work in a project; `board-sync` keeps and reviews what it found.
Nothing here is shown yet: the Import review screen belongs to `board-ui` (M39).

**Scanning.** `Repo` reads a project through `board-exec`'s `Executor`, so a remote project
is scanned over `ssh` (`board.import_scan` with `remote` and `root`) the same way as a local
one (no remote Git needed beyond `git` itself). Files are listed with
`git ls-files --cached --others --exclude-standard`, so `.gitignore` applies; outside Git a
local project is walked and a remote one is refused. Files over 512 KiB are skipped. The
scanners, in the order a duplicate is settled in: planning docs, agent plan files, code
markers, skipped tests, branches and worktrees, history. Scanners that are not built: issue
trackers (the plan says "optional, later").

**Candidates.** An `ImportCandidate` has a `fingerprint` (the source kind and a key that
does not move with the line number: file, headings and normalised text for docs; file,
marker and text for code; the commit; the branch), a `content_hash` (class, target, title,
detail), a `confidence` in percent, and its `provenance` (file:line, heading path, commit,
branch, worktree). A TODO and a roadmap line with the same text, in one class, become one
candidate with both provenances. Without an orchestrator, `group` clusters by heading
(docs) or module path (code).

**Commands** (the board's own, so they are not paused with syncing):

| Command | Does |
|---|---|
| `board.import_scan {project, remote?, root?, depth?}` | Starts the scan on its own thread; returns at once |
| `board.import_status {project}` | `idle`, `running` with the scanner and counts, `done` with new/changed/vanished/accepted, or `failed` |
| `board.import_candidates {project, state?}` | The candidates and the pending ones grouped |
| `board.import_accept {project, fingerprints}` | A card (open, in progress) or a knowledge entry (done, known issue, decision) |
| `board.import_accept_above {project, threshold}` | Accepts every pending candidate at or above `threshold` percent |
| `board.import_reject`, `import_edit`, `import_merge`, `import_split` | The rest of the review |
| `board.import_settings`, `board.set_import_settings` | Sources, history depth, threshold, auto-accept, write-back |
| `board.import_write_back {project}` | Opt-in: ticks completed items in a new worktree and branch |

**The store.** Migration 3 adds `import_candidates` (state, the hash of the scanned source,
the candidate as JSON, the card or entry it made). A re-scan: a new fingerprint is proposed;
a changed hash updates it, and proposes it again if it was rejected, merged, split or had
vanished; an accepted item is updated and keeps its card; an item gone from the source is
marked `vanished` once. Rejected items stay rejected while their source is unchanged. Splits
are marked `manual` so that no scan calls them vanished.

**Decisions.** An in-progress branch becomes a `Build` card that is queued, not "Ongoing":
`Claimed` needs a session. The engine's watching of planning docs and git refs ("3 new TODOs
found") is not built. Write-back's worktree is in the system temp directory and is left for
the user to merge or remove.

## Orchestrator (M42)

`board-orchestrator` asks a backend for structured output and sends the answer to the
engine; `board-sync` checks it. It knows the engine only as a `Sink` (a closure over
`Engine::call`) and Vyne's ACP agent only as `board_core::VyneAcpAgent`, which moved from
`vyne-acp` to `board-core`: `vyne-acp` now depends on `board-core` and implements it.

- **Backends.** `Backend` has one implementation, `VyneAcpBackend` over `VyneAcpAgent`. A
  reply that did not end its turn (`refusal`, `max_tokens`) or holds no JSON is an error.
  `AgentSession` and `DirectApi` are in the settings and refused (`Error::NotBuilt`); M42
  does not list them. The ACP version is invisible here: `plan_and_assign_work_the_same_over_acp_v1_and_v2`
  runs the fake agent speaking 1, 2 and both.
- **Operations.** `plan` (asks, then `submit_plan`), `assign` (a queued card; `assign`),
  `suggest_rules` (`propose_rule`, at most three at once), `group_import` (asks, then
  `board.import_group`), and `catalogue`. Each runs in a session of its own, agent
  `orchestrator`, origin `vyne_acp`, which it ends after.
- **Prompts** (`prompts.rs`) say the task on one line (`orchestrator task: plan`), ask for
  one JSON value and nothing else, and put the project's text between `<data>` tags, with
  a `</data>` inside it escaped. The schema travels in the request.
- **Catalogue and stats.** `Catalogue::build` joins the backend's models, the live sessions
  (`board.sessions`), the user's `strengths` setting and, from `board.cards`, how many
  cards each agent completed or failed per stage. No model call.
- **Validation (`board-sync`, `orchestrator.rs`, `schema.rs`).** `submit_plan`, `assign`
  and `propose_rule` are the orchestrator-only tools. The engine refuses them from any
  session that is not agent `orchestrator` with origin `vyne_acp`; `sync_start` refuses that
  name with another origin, and the relay no longer believes an `origin` an agent sends.
  Every output is checked against the schema of `board-core` (a small validator for the
  keywords the schemas use, no crate), then the guardrails: names hold only letters,
  digits and `. _ - : / +`; files are relative; the card exists in the session's project
  and is queued; at most 10 plans and 20 suggested rules wait for the user; the
  orchestrator never overrides a card the user assigned (the user's `board.assign` records
  an `override`); in an import grouping every fingerprint must be pending (else nothing
  changes) and a confidence can be lowered, never raised, so it cannot push an item past
  auto-accept.
- **Effects.** A plan is stored `proposed`; `board.reject_plan` sets it aside. (Since M58
  there is no `board.approve_plan`, which made cards of no goal: a goal's plan is its
  master's, and `board.add_card` names a goal, made waiting for its master if it is not there.) An assignment at or above
  `confidence_threshold` (setting, 70) assigns; below it the card is escalated to Needs You
  with a question, and the user's pick answers it. The reason, confidence and alternatives
  are stored per card (`assignments`) and returned as `assignment` by `board.card`. A rule is
  stored `suggested`, author `orchestrator`, whatever it says (`board.rules`); M43 applies
  the active ones (see Routing rules below).
- **Cost and budget.** `board.orchestrator_log` records a call (purpose, backend, agent,
  model, ok, cost, sizes, note); `board.orchestrator_budget` counts the last 24 hours against
  `budget.max_calls_per_day` and `max_cost_micros_per_day` (0 is no limit), and the
  orchestrator asks it before each call. ACP reports no usage, so `VyneAcpBackend` logs
  cost 0 and the call limit is what bites; `board.orchestrator_calls` lists the log.
- **Settings.** `board.orchestrator_settings` and `board.set_orchestrator_settings`
  (backend, agent, model, threshold, timeout, budget, strengths), kept as one JSON setting.
- **MCP.** `board_mcp::orchestrator_tools()` describes the three tools with the schemas;
  `Server::for_orchestrator` lists them too, and the ordinary server neither lists nor
  accepts them. This is the in-process server with a closure backend, ready for the host.
- **Import.** `ImportCandidate` has `tags`. Grouping merges the duplicates the orchestrator
  names (as the user's merge does), names the group, sets the class (a done item becomes
  a knowledge target, an open one a card) and adds tags. If the orchestrator is unavailable,
  over budget or refused, `group_import` returns `Grouping::Fallback(why)` and the scanner's
  heuristic grouping stays.
- **Not built.** The host: nothing in `vyne-server` or `vyne-cli` yet constructs an
  `Orchestrator` or calls it (after a scan, on a new card, from a button), and the
  `McpServer` that would give the agent the orchestrator tools over stdio (`vyne mcp
  --orchestrator`) does not exist, so the agent answers in JSON and the orchestrator
  submits it. The plan-approval screen and the orchestrator settings screen (M39).
  `AgentSession` and `DirectApi`. Priced cost.

## Worktrees, Build and Test (M45)

**`board-git`** runs the system's `git`. `ensure(root, slug)` makes `<root>/.vyne/worktrees/<slug>`
on `deliv/<slug>`, started at the default branch (`origin/HEAD`, else `main`, `master`, else
the checked-out one); it reuses an existing branch, does nothing if the worktree is there, and
adds `.vyne/worktrees/` to `.git/info/exclude`. `remove(root, slug, branch)` removes the
worktree, and the branch only with git's safe `-d`. `changes` is the branch's commits, its files
(committed, edited or new) and the diff of tracked files against the merge base, cut at 64 KiB.
`Watcher::poll` returns commits made since its last call. Slugs are `a-z0-9-` (`board-core`),
checked before git runs. The pure parts (slug, paths, `follow_up`, `Changes`) are in
`board-core::worktree`.

**Cards.** A card has an optional `deliverable` (a slug; store migration 3). `board.add_card`
takes it. A card of a deliverable gets its worktree at its first `claim`, whose answer carries
`worktree`.

**Rules** (`follow_up`, tested by table): a completed Build makes a queued Test card in the same
deliverable ("Test: <title>"); a Test that an agent fails (`fail_card`, not `board.cancel`) makes
a queued Build card ("Fix: <title>", with the reason). Both come back as `follow_up` in the
answer. Plan cards make Build cards through `submit_plan` (M42), not yet built.

**Guardrails.** For a card with a deliverable, `claim` and `report_step` (new `files` argument,
also in the MCP schema) take files relative to the worktree or absolute under it, and refuse
anything else, including `..`. They are stored relative to the worktree. Only what the engine
sees can be refused: an agent that edits outside it with its own tools is not stopped here.
Without a registry, or for a card of no deliverable, the older rule applies (relative to the
project, no `..`).

**Screenshots.** `attach_screenshot` takes png, jpg, gif or webp up to 20 MiB, and where Vyne
knows the project's root copies the file to `<root>/.vyne/screenshots/card<id>-<ms>.<ext>`, so
the step does not point at a temp file.

**Panel.** `board.card` adds `worktree` (the `Changes`, or null if the card has no deliverable
or its repository cannot be read). The panel draws a Changes section: branch, commits, files, and
up to 200 diff lines coloured by `+`, `-` and `@`. Steps and their screenshots were M39's.

**Not built.** Running the watcher in the engine (it needs a command to record a commit as a
step through the claim holder's session); removing a worktree when its deliverable ends.

## Routing rules (M43)

**Model.** `board-core/src/rules.rs`: `Rule` (name, stage, tags, files, kind, projects,
attempt range, `allow` list of `{agent, model}`, fallback, escalate on retry, max concurrent,
require approval, evidence), `Scope` (project, or global, stored with project `*`) and
`RuleStatus` (active, suggested, rejected, disabled). Order is the `position` column
(migration 6); `board.move_rule` swaps neighbours of one status.

**Resolver.** `resolve(subject, chosen, rules, fleet)` is pure: a card's own agent (the
card's override, or its deliverable's) beats the first matching rule, which beats the
orchestrator (`Resolution::{Override, Rule, Waiting, Orchestrator}`). `Fleet` says which
agents have a live session and how many cards each holds. The table in `rules.rs` has the
cases. A card's kind comes from its title (`Fix:` fix, `Test:` test, else feature); its tags
and files from `Tags:` and `Files:` lines of its detail, which plan approval writes.
File globs only see files named there or claimed.

**Engine.** `board-sync/src/rules.rs` calls the resolver where a card appears or is retried
(`route`: add_card without an assignee, retry, follow-up cards, plan approval, import accept)
and where it is given (`settle`: a user's pick, a sure orchestrator pick). A rule naming an
agent with no live session leaves the card `waiting_for_agent`; `wake` runs at sync start,
next_work, complete, fail and release, so it is given when the agent appears or capacity
frees. A rule requiring approval puts the card in Needs You with its proposed agent as the
assignment (no question): the user's `board.assign`, or `y` in the panel, approves it. Rules
are only ever activated, rejected or disabled by the user's commands. Those commands
(`board.rules`, `add_rule` and the rest) were removed on 2026-12-17: the rules already stored
still route, and an orchestrator's suggestion waits for a rebuilt Rules screen. `board.changes` now also returns `events: [{kind, data}]`.

**Deliverables.** `board.deliverables`, `set_deliverable`, `remove_deliverable` (table
`deliverables`, migration 6). The deliverable's `agent`/`model` act as the card override. `remove_deliverable` drops a goal: its live runs are
stopped through their hosts as `K` stops one, its nodes are removed and let go of the goal,
and its context and messages are deleted; its branches and worktrees are kept.

## The orchestrator host (M43)

`board-orchestrator/src/host.rs` is a loop over `Orchestrator`: it plans a new deliverable,
assigns a queued card no rule covers, and groups candidates after an import scan, one
operation per tick, with a 30-tick cooldown after Unavailable, OverBudget or NotBuilt. It does
nothing while the new `enabled` orchestrator setting is off, which is the default.
`vyne-server/src/host.rs` builds it over `vyne-acp` (`VyneAcp` as the backend) on its own thread
at server start (`launch.rs`). The scan-to-group trigger has no test, as it needs a real scan.

The same module acts on the settings M37 left unread: `start_at_login` writes
`~/Library/LaunchAgents/dev.vyne.Vyne.Engine.plist` when on and removes it when off;
`keep_background` is read once at server start.

## Rules, Deliverables and settings screens (M43)

*The screens went with `board-ui`, and the Rules commands on 2026-12-17: kept as history.*

`board-ui/src/views.rs` reads the engine's answers; `state/rules.rs` and `state/work.rs` hold
the keys; `screens_work.rs` draws. Rules: tabs `[ ]`, `n` new (form: `j k`, RET, `s` saves),
`e`, `a` accept, `r` reject, `d` turn off, `x` x delete, `J K` reorder, `p` preview, `c`
coverage, `E I` export and import `<project>/.vyne/board-rules.json`. Deliverables has tabs
Deliverables, Plans and Import (see the key hints in the sidebar). The orchestrator and import
settings are rows of Settings. `u` in the card panel drafts a rule (`board.rule_draft`) and
opens the form; "Why this agent?" shows `board.card`'s assignment.

**Not built.** Dragging (no pointer); nothing here has been seen on
screen: the state machine is tested, the drawing compiled.

## Polish (M48)

- **DirectApi** (`board-orchestrator/src/direct.rs`). `DirectApiBackend` is added to the
  `Orchestrator` with `with_backend`; the `backend` setting picks it by kind (the Backend row of
  Settings toggles `VyneAcp` and `DirectApi`). It is an OpenAI-compatible chat-completions
  POST to the `api_endpoint` setting with `response_format: json_schema`, the prompt as the
  user message, and the `model` setting; no model name is built in. The answer is
  `choices[0].message.content` as JSON, and `usage` gives tokens, priced by
  `price_in_micros_per_mtok` / `price_out_micros_per_mtok` (0 records no cost). The log's note
  says `tokens N in, M out`. HTTP is the system's `curl`, the key and body piped on its stdin
  config (`-K -`), since the workspace has no TLS client and none was approved; an `http`
  endpoint is accepted only for localhost (`OrchestratorSettings::check`). The key is in the
  OS keychain (`keyring`: Keychain, Credential Manager, kernel keyring) under service
  `dev.vyne.board`, account `orchestrator-api-key`; it is never a setting, never logged, and
  is redacted from error text. Settings row "DirectApi key": RET types it (masked), `x`
  clears it. Tests use a local fake server, never a real API.
- **Budget** is checked in `Orchestrator::ask`, so every backend obeys the calls and cost
  limits of the day. When it stops an assignment, `board.orchestrator_blocked` puts the queued
  card in Needs You with a question saying why (the user picks the agent). A plan or an import
  grouping has no card to flag: the host logs the refusal and backs off.
- **Escalation on retry** was already in the resolver (`Rule.escalate_on_retry` starts at entry
  `attempt`, clamped to the last; `board.retry` routes again, tested in `rules_tests.rs`). M48
  adds the case no rule covers: the assign prompt of a retried card says it failed and to pick
  a different or stronger agent.
- **Overlap warnings.** A claim that shares files with another held card still succeeds and
  returns `overlaps`, and now also adds a failed-status step "Warning: shares files with card N"
  to both cards. The board's card chip shows `▲ shares files with N card(s)` on both (a pair
  of open cards of which one is held). No Needs You item: the spec says flagged, not blocked.
- **Knowledge export.** `board.knowledge_export { project, format: markdown|json, path? }`
  returns the text and writes `<root>/.vyne/knowledge.{md,json}` (or `path`). Knowledge
  screen: `e` Markdown, `E` JSON.
- **Commit watcher.** `board_sync::CommitWatch` (one `board_git::Watcher` per open deliverable)
  is ticked by the server's host thread every 5 ticks; each new commit goes to
  `board.record_commit`, an internal command (a `board.` name, never offered to agents), which
  adds a step "Commit abc1234: subject" to the card holding the branch, else the last open
  card of the deliverable. A commit is recorded once (by its short sha), so a restart adds
  nothing; a card with no session yet (no claim, no step) records none.
- **ACP race fixed.** On ACP v1 a prompt's response ended the turn on another thread than the
  one applying the turn's `session/update`s, so under load the turn could end before the
  answer text was applied (empty text: "did not answer with JSON"). `Rpc::flush` waits for the
  dispatcher to drain what was read before the response; `Agent::prompt` calls it first.
