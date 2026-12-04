# ACP agents

What it does for the user is in [the user page](../site/agent-panel.md). The plan is M41 in
`PLAN.md`. The contract the Board builds on is in [vyne-integration.md](../vyne-integration.md#vyneacpagent).

## Where things are

| Part | Holds |
|---|---|
| `crates/vyne-acp/src/rpc.rs` | Newline-delimited JSON-RPC over a child's stdio, on threads: `call`, `request`, `notify`, `respond` |
| `version.rs` | `Version`, the `initialize` shape for each, and `settle`: -32022, an answer above the one asked, an unknown version |
| `model.rs` | The neutral state both versions fill in: entries, tool calls, plan, asks, config options |
| `v1.rs`, `v2.rs` | The handlers of each version; nothing is translated between them |
| `hunks.rs` | Line diff of old and new text into hunks, and applying the accepted ones |
| `agent.rs` | `Agent`: spawn, sessions, prompts, the dispatch thread that answers the agent's requests, the held writes |
| `terminals.rs` | Child processes for v1 `terminal/*` |
| `board.rs` | `VyneAcpAgent`, `VyneAcp`, `AcpRequest`, `AcpResponse` |
| `fake.rs`, `bin/fake_agent.rs` | A fake agent for the tests, speaking v1, v2 or both |
| `vyne-script/src/acp.rs` | The `acp-*` Scheme helpers: rows of text in, answers out |
| `vyne-script/src/agent.scm` | The panel, picker, sessions, approval cards and commands |
| `vyne-core` `ProjectAction::AgentWrite` | Puts an accepted write in a buffer as the agent's change (per-author undo, one group per turn) |
| `vyne-core` `ProjectAction::AgentUndo` | Takes one turn's group back in every buffer, or in none (`Buffer::undoable`) |

## Checked against the protocol (2026-12-02)

The v1 schema and the v2 migration, initialization and schema pages, and the agent registry
(Claude `@agentclientprotocol/claude-agent-acp`, Codex `codex-acp`, Gemini `--acp`). The
ACP Rust SDK was **not** used: v2 is behind its `unstable_protocol_v2` feature and changes
between alphas, and a connection here speaks one version with its own handlers, so a thin
JSON-RPC layer under our own types is less to carry. M41 in PLAN.md names the SDK; this is
the deviation.

## Files a v2 agent changes itself

v2 has no file-change notification; see the module docs of `vyne-acp/src/v2.rs` for what was
checked. The diff paths of completed tool calls go to `State::changed`, which `agent.scm`
takes each tick: unmodified buffers are reverted, modified ones get a card in the panel.

## How a write is held

On v1 the agent's `fs/write_text_file` is not answered until the user has decided each hunk.
A `session/request_permission` with a diff is decided per hunk and the accepted hunks are
remembered per path, to filter the write that follows. A write that came without one becomes
its own ask. Accepted text waits in an outbox; Scheme puts it in the buffer with
`agent-write!` (or Rust writes the file when no buffer is open), then says so with
`acp-wrote!`, which answers the agent.

## Known limits

- The message field has the keyboard when the panel opens and again once an ask is answered,
  so the panel's bare keys (`p`, `e`, `f`, `d`, `u`) are typed there; they act after `TAB`
  moves off it. An ask's first button takes the keyboard (the `'focus` option of a control),
  so `y`, `n`, `A` and `R` decide it. `C-c a u` undoes a turn from anywhere.
- The panel looks at the agent once a second (`ui-every!`), only while a window shows it. The
  mode-line "agents need you" item reads the same polled state, so it is current only while
  a panel is shown.
- v1 commands run as children of the server, not in M22 terminals.
- ACP has no pause: "pause after this step" (`p`) cancels the turn once the plan's completed
  count passes a baseline. There is no `session/list` in `vyne-acp`, so resume (`C-c a r`)
  offers only the sessions seen in this run. A step folds with its button or `f` (all), not
  `TAB`, which moves the surface focus. Mentions send a file's first 200,000 bytes.
- Accepted writes are put in place only while the panel is shown (the tick drains them); close
  the panel right after accepting and the agent waits until it is shown again.
- A write goes into a buffer as one span, from its first changed byte to its last
  (`revert::difference`), so a user's edit on an untouched line between two hunks blocks the
  undo. A line diff in the core would fix it.
- `agent-undo-turn` undoes buffers only, not files written to disk, and cannot be redone.
- v2 reload sees only files named in a completed tool call's `diff`, and only while the panel
  is shown. A `move` names the new path, so a buffer of the old one is not touched. A `session/resume` replay lists old changes again, which at worst asks needlessly.
- `C-c a a` shows the panel, not `C-c a`, which is also the prefix of `C-c a s`.
