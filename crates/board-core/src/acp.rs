//! `VyneAcpAgent`: what the orchestrator (M42) needs of Vyne's own ACP agent, as
//! `docs/vyne-integration.md` says. Declared here so that no board crate depends on Vyne's;
//! `vyne-acp` implements it. The ACP version is hidden: `run` means the same on v1 and v2,
//! and `version` only reports it. The answer is untrusted: `board-sync` validates it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

/// An MCP server the agent is given, as the board's store tools are.
#[derive(Clone, Debug, PartialEq)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// A request for structured output, with the tools it may call.
#[derive(Clone, Debug)]
pub struct AcpRequest {
    pub prompt: String,
    /// A JSON Schema, as text, put to the agent. Fitting it is checked by the caller.
    pub schema: Option<String>,
    /// The agent's name as configured; the first one if none.
    pub agent: Option<String>,
    /// A model, as the agent names it; its own choice if none.
    pub model: Option<String>,
    pub tools: Vec<McpServer>,
    pub cwd: PathBuf,
    pub timeout: Duration,
}

/// The agent's answer. Untrusted.
#[derive(Clone, Debug, PartialEq)]
pub struct AcpResponse {
    pub text: String,
    /// The last JSON value found in `text`.
    pub json: Option<Value>,
    /// Why the turn stopped: end_turn, max_tokens, refusal, cancelled, error ...
    pub stop: String,
    /// The ACP version the connection used: 1 or 2.
    pub version: u32,
    /// What it asked to do and was refused, because nobody could be asked.
    pub refused: Vec<String>,
    pub agent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpModel {
    pub agent: String,
    /// Empty when the agent names none.
    pub model: String,
}

#[derive(Debug, thiserror::Error)]
pub enum AcpError {
    /// No agent is configured, or its program is not found.
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Start(String),
    #[error("{0}")]
    Failed(String),
    #[error("cancelled")]
    Cancelled,
    #[error("the agent took too long")]
    TimedOut,
}

/// Cancels a run from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn flag(&self) -> &AtomicBool {
        &self.0
    }
}

pub trait VyneAcpAgent: Send + Sync {
    /// Whether an agent is configured and can be reached.
    fn available(&self) -> bool;

    /// The agents and models it can use, for the capability catalogue.
    fn models(&self) -> Vec<AcpModel>;

    /// Runs one request to completion, with cancellation. The run is headless: it reads no
    /// buffers and every permission it asks for is refused and listed.
    fn run(&self, request: &AcpRequest, cancel: &Cancel) -> Result<AcpResponse, AcpError>;

    /// The ACP version the latest connection settled on, 1 or 2, for the Agents screen.
    fn version(&self) -> Option<u32>;
}
