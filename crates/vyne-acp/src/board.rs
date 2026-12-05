//! `VyneAcpAgent`: what the Vyne Board's orchestrator (M42) needs of Vyne's own ACP agent,
//! as `docs/vyne-integration.md` says. The board's crates may not depend on Vyne's, so the
//! trait is declared in `board-core` (M42) and this crate implements it. It depends on no
//! editor crate.
//!
//! The version is hidden: `run` means the same on v1 and v2 (the turn ends on the prompt's
//! answer or on an idle `state_update`), and [`VyneAcpAgent::version`] only reports it.
//! The run is headless, so nobody can be asked: every permission request is refused (and
//! said so in the response), and no file or terminal API is offered to the agent. Its answer
//! is untrusted: the board validates it.

use std::sync::Mutex;
use std::sync::PoisonError;

use serde_json::Value;

pub use board_core::{AcpError, AcpModel, AcpRequest, AcpResponse, Cancel, VyneAcpAgent};

use crate::agent::{Agent, Config, Options, StartError};
use crate::model::{Entry, Role, Turn};
use crate::registry::on_path;
use crate::version::Version;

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
            remote: None,
        };
        let agent = Agent::spawn(config, options)
            .map_err(|e: StartError| AcpError::Start(e.to_string()))?;
        let outcome = self.drive(&agent, config, request, cancel);
        agent.stop();
        outcome
    }

    fn version(&self) -> Option<u32> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .map(Version::number)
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
        let turn = agent.wait_idle(request.timeout, cancel.flag());
        if cancel.is_cancelled() {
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
                version: s.version.number(),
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
