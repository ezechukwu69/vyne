//! `VyneAcpAgent`: what the Vyne Board's orchestrator (M42) needs of Vyne's own ACP agent,
//! as `docs/vyne-integration.md` says. The board's crates may not depend on Vyne's, so the
//! trait belongs in `board-core` and this crate implements it; until `board-core` exists the
//! declaration is here, and M42 moves it. It depends on no editor crate either.
//!
//! The version is hidden: `run` means the same on v1 and v2 (the turn ends on the prompt's
//! answer or on an idle `state_update`), and [`VyneAcpAgent::version`] only reports it.
//! The run is headless, so nobody can be asked: every permission request is refused (and
//! said so in the response), and no file or terminal API is offered to the agent. Its answer
//! is untrusted: the board validates it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::agent::{Agent, Config, McpServer, Options, StartError};
use crate::model::{Entry, Role, Turn};
use crate::registry::on_path;
use crate::version::Version;

/// A request for structured output, with the tools it may call.
#[derive(Clone, Debug)]
pub struct AcpRequest {
    /// What to ask.
    pub prompt: String,
    /// A JSON Schema, as text, that the answer is to fit. It is put to the agent; fitting
    /// it is checked by the caller, not here.
    pub schema: Option<String>,
    /// The agent's name as configured; the first one if none.
    pub agent: Option<String>,
    /// A model, as the agent names it in its `model` option; its own choice if none.
    pub model: Option<String>,
    /// The tools it may call, as MCP servers (the store's tools are one).
    pub tools: Vec<McpServer>,
    /// Where it works.
    pub cwd: PathBuf,
    pub timeout: Duration,
}

/// The agent's structured answer. Untrusted.
#[derive(Clone, Debug, PartialEq)]
pub struct AcpResponse {
    /// Everything the agent said in answer.
    pub text: String,
    /// The JSON in it, if there was some.
    pub json: Option<Value>,
    /// Why the turn stopped: end_turn, max_tokens, refusal, cancelled, error ...
    pub stop: String,
    pub version: Version,
    /// What it asked to do and was refused, because nobody could be asked.
    pub refused: Vec<String>,
    /// The agent's name and version, as it said them.
    pub agent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpModel {
    pub agent: String,
    /// Empty when the agent names none.
    pub model: String,
}

#[derive(Debug)]
pub enum AcpError {
    /// No agent is configured, or its program is not found.
    Unavailable(String),
    Start(String),
    Failed(String),
    Cancelled,
    TimedOut,
}

impl std::fmt::Display for AcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(why) | Self::Start(why) | Self::Failed(why) => write!(f, "{why}"),
            Self::Cancelled => write!(f, "cancelled"),
            Self::TimedOut => write!(f, "the agent took too long"),
        }
    }
}

/// Cancels a run from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub trait VyneAcpAgent: Send + Sync {
    /// Whether an agent is configured and can be reached.
    fn available(&self) -> bool;

    /// The agents and models it can use, for the capability catalogue.
    fn models(&self) -> Vec<AcpModel>;

    /// Runs one request to completion, with cancellation. On v1 completion is the
    /// `session/prompt` answer; on v2 it is an idle `state_update`.
    fn run(&self, request: &AcpRequest, cancel: &Cancel) -> Result<AcpResponse, AcpError>;

    /// The ACP version the latest connection settled on, for the Agents screen.
    fn version(&self) -> Option<Version>;
}

/// Vyne's implementation: starts the configured agent for each run.
pub struct VyneAcp {
    configs: Vec<Config>,
    seen: Mutex<(Option<Version>, Vec<AcpModel>)>,
}

impl VyneAcp {
    pub fn new(configs: Vec<Config>) -> Self {
        Self {
            configs,
            seen: Mutex::default(),
        }
    }
}

impl VyneAcpAgent for VyneAcp {
    fn available(&self) -> bool {
        self.configs.iter().any(|c| on_path(&c.command))
    }

    fn models(&self) -> Vec<AcpModel> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        self.configs
            .iter()
            .flat_map(|c| {
                let known: Vec<AcpModel> = seen
                    .1
                    .iter()
                    .filter(|m| m.agent == c.name)
                    .cloned()
                    .collect();
                if known.is_empty() {
                    vec![AcpModel {
                        agent: c.name.clone(),
                        model: String::new(),
                    }]
                } else {
                    known
                }
            })
            .collect()
    }

    fn run(&self, request: &AcpRequest, cancel: &Cancel) -> Result<AcpResponse, AcpError> {
        let config = match &request.agent {
            Some(name) => self.configs.iter().find(|c| &c.name == name),
            None => self.configs.first(),
        }
        .ok_or_else(|| AcpError::Unavailable("no ACP agent is configured".to_owned()))?;
        if !on_path(&config.command) {
            return Err(AcpError::Unavailable(format!(
                "{} is not on the PATH",
                config.command
            )));
        }
        let options = Options {
            cwd: request.cwd.clone(),
            files: false,
            headless: true,
            mcp: request.tools.clone(),
            write_through: false,
        };
        let agent = Agent::spawn(config, options)
            .map_err(|e: StartError| AcpError::Start(e.to_string()))?;
        let outcome = self.drive(&agent, config, request, cancel);
        agent.stop();
        outcome
    }

    fn version(&self) -> Option<Version> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).0
    }
}

impl VyneAcp {
    fn drive(
        &self,
        agent: &Agent,
        config: &Config,
        request: &AcpRequest,
        cancel: &Cancel,
    ) -> Result<AcpResponse, AcpError> {
        agent
            .new_session()
            .map_err(|e| AcpError::Start(e.to_string()))?;
        let models: Vec<AcpModel> = agent.with(|s| {
            s.config
                .iter()
                .filter(|o| o.category == "model")
                .flat_map(|o| {
                    o.choices.iter().map(|(value, _)| AcpModel {
                        agent: config.name.clone(),
                        model: value.clone(),
                    })
                })
                .collect()
        });
        {
            let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
            seen.0 = Some(agent.version);
            seen.1.retain(|m| m.agent != config.name);
            seen.1.extend(models);
        }
        if let Some(model) = &request.model {
            let option = agent.with(|s| {
                s.config
                    .iter()
                    .find(|o| o.category == "model")
                    .map(|o| o.id.clone())
            });
            if let Some(option) = option {
                agent.set_config(&option, model).map_err(AcpError::Failed)?;
            }
        }
        let prompt = match &request.schema {
            Some(schema) => format!(
                "{}\n\nAnswer with one JSON value and nothing else, that fits this JSON Schema:\n{schema}",
                request.prompt
            ),
            None => request.prompt.clone(),
        };
        agent.prompt(&prompt, &[]).map_err(AcpError::Failed)?;
        let turn = agent.wait_idle(request.timeout, &cancel.0);
        if cancel.0.load(Ordering::Relaxed) {
            agent.cancel();
            return Err(AcpError::Cancelled);
        }
        let stop = match turn {
            Turn::Idle(reason) => reason.unwrap_or_else(|| "end_turn".to_owned()),
            Turn::Ended(why) => return Err(AcpError::Failed(format!("the agent ended: {why}"))),
            _ => {
                agent.cancel();
                return Err(AcpError::TimedOut);
            }
        };
        Ok(agent.with(|s| {
            // What it said after the last thing said to it.
            let from = s
                .entries
                .iter()
                .rposition(|e| matches!(e, Entry::Message(m) if m.role == Role::User))
                .map_or(0, |n| n + 1);
            let text: String = s.entries[from..]
                .iter()
                .filter_map(|e| match e {
                    Entry::Message(m) if m.role == Role::Agent => Some(m.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            let refused = s.entries[from..]
                .iter()
                .filter_map(|e| match e {
                    Entry::Note(n) if n.starts_with("Refused") => Some(n.clone()),
                    _ => None,
                })
                .collect();
            AcpResponse {
                json: extract_json(&text),
                text,
                stop,
                version: s.version,
                refused,
                agent: s.agent.clone(),
            }
        }))
    }
}

/// The JSON value in an agent's text: the whole of it, a fenced block, or the outermost
/// braces or brackets.
pub fn extract_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Some(value);
    }
    if let Some(start) = trimmed.find("```") {
        let rest = &trimmed[start + 3..];
        let rest = rest.strip_prefix("json").unwrap_or(rest);
        if let Some(end) = rest.find("```")
            && let Ok(value) = serde_json::from_str(rest[..end].trim())
        {
            return Some(value);
        }
    }
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(a), Some(b)) = (trimmed.find(open), trimmed.rfind(close))
            && a < b
            && let Ok(value) = serde_json::from_str(&trimmed[a..=b])
        {
            return Some(value);
        }
    }
    None
}
