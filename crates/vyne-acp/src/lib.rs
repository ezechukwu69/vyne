//! An Agent Client Protocol client: Vyne starts an agent over stdio and talks to it in
//! ACP version 1 or 2, whichever the two settle on at `initialize`.
//!
//! # What was checked, and how this is built
//!
//! Checked on 2026-12-02 against `schema/v1/schema.json` and `schema/v2/schema.json` of
//! `agentclientprotocol/agent-client-protocol`, the v2 migration guide
//! (`/protocol/v2/migration`) and the v1 initialization page, and the ACP registry
//! (`cdn.agentclientprotocol.com/registry/v1/latest/registry.json`) for how the usual
//! agents are started. v2 is a Preview and changes: read those again when it does.
//!
//! The Rust SDK (`agent-client-protocol` 5.6.1) holds both versions side by side
//! (`v1`, `v2` modules, v2 behind `unstable_protocol_v2`), but it is `async` on
//! `futures` and `async-io` (92 crates with its process feature), while the editor runs on
//! threads, and Vyne uses a small part of the protocol. So this crate reads and writes
//! the JSON-RPC messages itself, with `serde_json` only: [`rpc`] is the framing, [`v1`] and
//! [`v2`] each read what their version's agent sends into the one model of [`model`], and
//! [`version`] settles which one a connection speaks. A connection never speaks both and
//! nothing is translated on the wire. Using the SDK later means replacing [`rpc`] and the
//! two parsers; the model and everything above it stay.
//!
//! # What differs, and where
//!
//! | | v1 | v2 |
//! |---|---|---|
//! | the turn ends | the `session/prompt` answer | an idle `state_update` |
//! | a session comes back | `session/load` | `session/resume`, replaying from the start |
//! | modes | `session/set_mode` | config options |
//! | signing in | `authenticate` | `auth/login`, `auth/logout` |
//! | files and commands | Vyne serves `fs/*` and `terminal/*` | the agent owns them; Vyne shows `terminal_update` |
//! | review before a write | per hunk, by Vyne | only the agent's permission request, whole |
//! | stopping one tool call | not possible | `tool_call/cancel`, `terminal/cancel` |
//!
//! This crate depends on no editor crate. The editor's glue is in `vyne-script`; the
//! board's trait, [`board::VyneAcpAgent`], is declared here until `board-core` exists.

pub mod agent;
pub mod board;
pub mod carry;
pub mod fake;
pub mod hunks;
pub mod model;
pub mod registry;
pub mod remote;
pub mod rpc;
mod terminals;
mod v1;
mod v2;
pub mod version;

pub use agent::{Agent, Config, McpServer, Options, StartError, Write};
pub use model::{Answer, State, Turn};
pub use version::{Refused, Version};
