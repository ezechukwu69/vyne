# Vyne integration contracts for Vyne Board

Status: **proposed 2026-12-02, awaiting the owner's approval.** Signatures are left empty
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
It is a proposal, and PLAN.md M33 (Board 1) settles it.

| Spec | In Vyne today | Proposed |
|---|---|---|
| One binary `vyne` | Four binaries: `vyne` (`crates/vyne-cli`), `vyne-gui`, `vyne-tui`, `vyne-server` | `vyne-gui` folded into `vyne` behind a default `gui` feature (M32). `crates/vyne-cli` plays the spec's `crates/vyne`. The owner decides about `vyne-tui`, since M13 recorded it as a binary of its own |
| Single-instance lock | `vyne_server::socket::claim`: a `flock` on `server.sock.lock` beside the socket, in a `0700` directory under `XDG_RUNTIME_DIR` or the temporary directory. A crash releases it, and a stale socket is removed | Reuse the same lock. Do not move it to `~/Library/Application Support`, because socket paths of about 100 bytes are refused (M1 known limits) |
| Engine hosted in-process by the first `vyne` | The server process, started by the first client that needs one | `board-sync` runs inside the server process. `vyne engine --background` is the server, plus the tray, kept alive |
| IPC between `vyne` processes | `vyne-protocol` over the Unix socket | `board-ipc` has its own handshake and messages, on a second socket in the same private directory under the same lock, so that board crates need no Vyne types. Owner to confirm |
| Later launches hand off | Clients `connect`, else start a server | `vyne board` asks the engine to open a Board window in a running GUI process, else starts one, and exits |
| Engine stays up after the last window | `quit_when_alone: true`: the server quits when its last client leaves | It stays while agent sessions are connected or "Keep syncing in background" is on. This changes behaviour for every user, so it needs the owner's decision |

## `ProjectRegistry`

Lets the board share Vyne's project model instead of keeping its own copy.

- **Implemented by:** Vyne, over the M19 project API (`vyne_core::project`, the
  known-projects list, `project-data` and `project-state`; landed in 878d94c).
- **Needed by:** M37 (Board 3, the engine). Also used by M39 (Board 5) and M40 (Board 5b).
- **Threading:** called from engine threads, so it must not wait on the Scheme thread.

```rust
/// A project as the board sees it. Fields are filled in by M37.
pub struct ProjectInfo {}

pub trait ProjectRegistry: Send + Sync {
    /// Every project Vyne knows.
    fn projects(&self) /* -> ... */;

    /// One project by its id.
    fn project(&self /* , id */) /* -> ... */;

    /// The project that holds a path, found as Vyne finds roots.
    fn project_for_path(&self /* , path */) /* -> ... */;

    /// Add a project that was connected from the board's UI.
    fn add_project(&self /* , location */) /* -> ... */;

    /// Called when Vyne's projects change.
    fn subscribe(&self /* , listener */) /* -> ... */;
}
```

Open questions:
- How a remote `Location` (board milestone 11) is represented while Vyne has no remote
  projects (M23 is not built).
- The board's project id, compared with Vyne's root path.

## `TerminalLauncher`

Lets the board start an agent in a Vyne terminal, tag its session with the terminal tab,
and jump to it.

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

- **Implemented by:** Vyne's ACP agent add-on (PLAN.md M41). It does not exist yet:
  SCRATCH.md records it only as an idea.
- **Needed by:** M42 (Board 6, the `VyneAcp` orchestrator backend).
- **Rule:** its output is untrusted. `board-sync` validates every result against a JSON
  schema and the guardrails.

```rust
/// A request for structured output, with the tools it may call. Filled in by M41.
pub struct AcpRequest {}

/// The agent's structured answer. Filled in by M41.
pub struct AcpResponse {}

pub trait VyneAcpAgent: Send + Sync {
    /// Whether an agent is configured and can be reached.
    fn available(&self) /* -> ... */;

    /// The agents and models it can use, for the capability catalogue.
    fn models(&self) /* -> ... */;

    /// Run one request to completion, with cancellation.
    fn run(&self /* , request, cancel */) /* -> ... */;
}
```
