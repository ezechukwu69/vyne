# Vyne integration contracts for Vyne Board

Status: **approved by the owner on 2026-12-02.** Signatures are left empty
on purpose: each is filled in by the milestone that first needs it (named under each
trait), in the same change as its implementation.

The [Vyne Board spec](board/CLAUDE.md) requires that `board-*` crates never depend on
Vyne's editor, terminal or project crates. Vyne depends on the board, not the other way
round. Everything the board needs from Vyne goes through the three traits below. They
are declared in `board-core` and implemented in Vyne.

If a board change needs something more from Vyne, add or extend a trait here first, in
the same change, and do not reach into Vyne internals.

## Where each piece runs

This maps the spec's single-instance design onto Vyne's existing server and client split.
The owner decided the open points on 2026-12-02 (PLAN.md, "Decisions"); M33 (Board 1)
built the skeleton of it: see [how it is wired](board/wiring.md).

| Spec | In Vyne today | Proposed |
|---|---|---|
| One binary `vyne` (built in M32) | Four binaries: `vyne` (`crates/vyne-cli`), `vyne-gui`, `vyne-tui`, `vyne-server` | `vyne-gui` folded into `vyne` behind a default `gui` feature, and `vyne-tui` run as `vyne tui` (M32, decided 2026-12-02). `crates/vyne-cli` plays the spec's `crates/vyne`. Headless subcommands load no GUI libraries |
| Single-instance lock | `vyne_server::socket::claim`: a `flock` on `server.sock.lock` beside the socket, in a `0700` directory under `XDG_RUNTIME_DIR` or the temporary directory. A crash releases it, and a stale socket is removed | Reused, as built in M33. Do not move it to `~/Library/Application Support`, because socket paths of about 100 bytes are refused (M1 known limits) |
| Engine hosted in-process by the first `vyne` | The server process, started by the first client that needs one | `board-sync` runs inside the server process. `vyne engine --background` is the server, kept alive with no window (its tray was removed on 2026-12-17) |
| IPC between `vyne` processes | `vyne-protocol` over the Unix socket | `board-ipc` has its own handshake and messages, on a second socket in the same private directory under the same lock, so that board crates need no Vyne types |
| Later launches hand off | Clients `connect`, else start a server | `vyne board` says the Board window has been removed (2026-12-17); M56 has it open the board's buffers in the running editor |
| Engine stays up after the last window | `quit_when_alone: true`: the server quits when its last client leaves | It stays while agent sessions are connected or "Keep syncing in background" is on, which it is by default; `vyne stop` stops it (decided 2026-12-02; the tray's Quit went with the tray on 2026-12-17) |

Built in M33: the engine so far is `board-ipc`'s listener, hosted by `vyne server`
(the `board` feature of `vyne-server`); `vyne board` reuses `Request::OpenWindow`, which
now carries a `WindowKind`. The server stays by default; `vyne server --no-keep` turns
that off for a run, and a setting for it comes with the Settings screen (M37). The engine
proper (store, sync, MCP relay) is M37: see [how it is wired](board/wiring.md#the-engine-m37).
`ProjectRegistry` and `VyneAcpAgent` are filled in (below; the second by M42, which moved
it to `board-core`); `TerminalLauncher` is M46's (below).

## `ProjectRegistry`

Lets the board share Vyne's project model instead of keeping its own copy.

- **Implemented by:** Vyne, over the M19 project API (`vyne_core::project`, the
  known-projects list, `project-data` and `project-state`; landed in 878d94c).
- **Needed by:** M37 (Board 3, the engine). Also used by M39 (Board 5) and M40 (Board 5b).
- **Threading:** called from engine threads, so it must not wait on the Scheme thread.

```rust
/// A project as the board sees it: its id (its root path), a name and its root.
pub struct ProjectInfo { pub id: ProjectId, pub name: String, pub root: PathBuf }

pub trait ProjectRegistry: Send + Sync {
    fn projects(&self) -> Vec<ProjectInfo>;                       // latest first
    fn project(&self, id: &ProjectId) -> Option<ProjectInfo>;     // default: a search of projects()
    fn project_for_path(&self, path: &Path) -> Option<ProjectInfo>;
    fn add_project(&self, root: &Path) -> Result<ProjectInfo, String>;
    fn remove_project(&self, id: &ProjectId) -> Result<(), String>; // the list only, never the disk
}
```

Built in M37 (`board-core`; implemented by `vyne-server`'s `board::KnownProjects` over the
`projects` file of the state directory, which `(known-projects)` reads and writes). The
board's project id is the root path. `subscribe` was dropped: nothing needs it yet.
Remote projects are still open.

Open question: how a remote `Location` (board milestone 11) is represented while Vyne has
no remote projects (M23 is not built).

## `TerminalLauncher`

Lets the board start an agent in a Vyne terminal, tag its session with the terminal tab,
and jump to it.

Implemented by `VyneTerminals` (`vyne-script/src/terminals.rs`). `launch` validates, then
queues `env VYNE_BOARD_TERMINAL=<tab> <program> <args>` with its folder; the `agent-terminal`
command takes the queue and runs each entry in an M22 terminal. `vyne mcp` reads the
variable and sends it as `tab` with `sync_start`; the engine keeps it on the session (store
migration 9) only for origin `vyne_terminal`. `focus` asks the editor to show the tab;
`status` is running, exited or gone, as `agent-terminal-ended!` reports.

- **Implemented by:** Vyne, over the M22 terminal: `start-terminal!`, `terminals.rs` and
  the pseudoterminal worker (75b66ce, 6dc89fd).
- **Needed by:** M46 (Board 10, pre-configuring agents in Vyne terminals) and the
  Agents screen's "Jump to terminal".
- **Rule:** the sync engine never calls this on its own. Only a user action in Vyne's UI
  does, because the engine does not launch coding agents.

```rust
/// What to run: program, arguments, directory, environment, title. Filled in by M46.
pub struct TerminalRequest {}

/// A terminal tab that Vyne opened. Filled in by M46.
pub struct TerminalHandle {}

pub trait TerminalLauncher: Send + Sync {
    /// Open a terminal running the request, returning its tab.
    fn launch(&self /* , request */) /* -> ... */;

    /// Bring the terminal's window and tab to the front.
    fn focus(&self /* , handle */) /* -> ... */;

    /// Whether the terminal is still running, and its exit status if it ended.
    fn status(&self /* , handle */) /* -> ... */;
}
```

## `VyneAcpAgent`

Lets the engine run Vyne's own ACP agent in-process as the default orchestrator backend,
and give it the store's tools directly.

- **Implemented by:** Vyne's ACP agent add-on (PLAN.md M41), `crates/vyne-acp`, module
  `board` (`VyneAcp`). The trait and its types are declared in `board-core` (moved there by
  M42); `vyne-acp` depends on `board-core` and re-exports them from `vyne_acp::board`.
- **Versions:** ACP v1 and v2 (asked for by the owner on 2026-12-02), negotiated per
  connection by M41's client as [ACP versions](#acp-versions) says. The trait hides the
  version: `run` means the same on both, and `version` only reports it.
- **Needed by:** M42 (Board 6, the `VyneAcp` orchestrator backend), built: `board-orchestrator`'s
  `VyneAcpBackend` holds an `Arc<dyn VyneAcpAgent>` and nothing else of Vyne's.
- **Rule:** its output is untrusted. `board-sync` validates every result against a JSON
  schema and the guardrails.

```rust
/// A request for structured output, with the tools it may call.
pub struct AcpRequest {
    pub prompt: String,
    pub schema: Option<String>,   // asked for in the prompt; the answer is parsed as JSON
    pub agent: Option<String>,    // a configured agent's name; the first available if None
    pub model: Option<String>,
    pub tools: Vec<McpServer>,    // MCP servers (board-core's own struct)
    pub cwd: PathBuf,
    pub timeout: Duration,
}

/// The agent's answer. Untrusted: the caller validates it.
pub struct AcpResponse {
    pub text: String,
    pub json: Option<Value>,      // the last JSON value found in `text`
    pub stop: String,
    pub version: u32,             // 1 or 2
    pub refused: Vec<String>,     // what the agent asked for and was refused
    pub agent: String,
}

pub trait VyneAcpAgent: Send + Sync {
    /// Whether an agent is configured and can be reached.
    fn available(&self) -> bool;

    /// The agents and models it can use, for the capability catalogue.
    fn models(&self) -> Vec<AcpModel>;

    /// Run one request to completion, with cancellation. On v1 completion is the
    /// `session/prompt` answer; on v2 it is an idle `state_update`. The run is headless:
    /// it reads no buffers and every permission it asks for is refused and listed.
    fn run(&self, request: &AcpRequest, cancel: &Cancel) -> Result<AcpResponse, AcpError>;

    /// The ACP version the last connection settled on, 1 or 2, for the Agents screen.
    fn version(&self) -> Option<u32>;
}
```

## ACP versions

Checked on 2026-12-02 against the official pages:
[migration from v1](https://agentclientprotocol.com/protocol/v2/migration),
[the v2 proposal](https://agentclientprotocol.com/rfds/v2/overview),
[the v2 announcement](https://agentclientprotocol.com/announcements/acp-v2-draft) and
[initialization (v1)](https://agentclientprotocol.com/protocol/initialization). Check them
again when M41 starts, because v2 is still changing.

**Status.** v1 is the stable protocol. v2 was announced as a draft on 2026-07-20 and moved
to Preview on 2026-11-20. Its schema is released as `schema-v2.0.0-alpha.N`, and the
guide advises clients to keep v2 opt-in while it is a Preview.

**How the version is chosen.** The version is one integer, the major version.
- The client sends `initialize` with the highest `protocolVersion` it speaks.
- On v1 the agent answers with the same version if it speaks it, otherwise its own latest.
  The client closes the connection if it does not speak that version.
- On v2 the agent answers with the highest version it speaks at or below the one asked
  for. If there is none, it rejects with error -32022 (unsupported protocol version), with
  `data.requested` and `data.supported`.
- A v1-only agent asked for 2 answers 1, and Vyne then serves v1.
- After `initialize` a connection speaks exactly one version. Nothing is translated, so
  Vyne keeps a full set of handlers for each.

**What v2 changes that Vyne must serve differently:**

| Area | v1 | v2 |
|---|---|---|
| Who each side is | `clientInfo`, `agentInfo`, `clientCapabilities`, `agentCapabilities` | `info` (required) and `capabilities`; markers are objects, not booleans |
| Files and terminals | Client serves `fs/read_text_file`, `fs/write_text_file` and `terminal/*` | Removed: the agent owns its files and terminals; the client shows `terminal_update` and `terminal_output_chunk` |
| End of a turn | The `session/prompt` answer | An idle `state_update`; `session/prompt` only answers with a `messageId` |
| Sessions | `session/load` | `session/resume` with `replayFrom` |
| Modes | `session/set_mode`, `current_mode_update` | `session/set_config_option`, `config_option_update` |
| Signing in | `authenticate` | `auth/login`, `auth/logout` |
| Tool calls | `tool_call`, then updates | The first `tool_call_update` creates it; `cancelled` and `paused` states; `tool_call/cancel` |
| Plans | `plan` | `plan_update` with a `planId` |
| Diffs | `oldText` and `newText` | `changes` (add, delete, modify, move, copy), optionally a git patch |
| Messages | Chunks | Chunks carry a `messageId`; whole-message upserts exist too |

Where a v1 capability is needed (for example letting an agent read an unsaved buffer), the
client reconnects with a v1 `initialize`. The Rust SDK offers v2 behind its
`unstable_protocol_v2` feature. Some details of the migration guide's later sections
(diffs, permissions, MCP server configuration) were read from a summary of the page, not
the page itself, and are to be read in full when M41 starts.
