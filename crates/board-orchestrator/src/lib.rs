//! The orchestrator (M42): it plans deliverables, assigns the cards that no rule covers, suggests
//! rules and groups the candidates of an import. It asks a backend for structured output
//! only, and sends what comes back to the engine, which checks it (`board-sync`'s
//! `orchestrator` module) before anything changes. It never edits code, and what it says is
//! untrusted: this crate does not look inside an answer beyond finding the JSON.
//!
//! - **Backends** ([`Backend`]): `VyneAcp` is built, over `board_core::VyneAcpAgent`, which
//!   hides the ACP version (1 or 2). `DirectApi` (M48) is [`DirectApiBackend`], an HTTPS
//!   chat-completions call with structured output and the key in the OS keychain; it is added
//!   with [`Orchestrator::with_backend`], and the settings pick the backend by kind.
//!   `AgentSession` is named in the settings and refused with [`Error::NotBuilt`].
//! - **The engine** is a [`Sink`]: a closure over `Engine::call` in process. The
//!   orchestrator starts its own session (agent `orchestrator`, origin `vyne_acp`) for each
//!   operation, which is how the engine knows who may call `submit_plan`, `assign` and
//!   `propose_rule`.
//! - **Budget and cost.** Before a call the day's budget is read (`board.orchestrator_budget`),
//!   and an exhausted one stops the call; after it, the call is logged with its cost
//!   (`board.orchestrator_log`). The budget is checked here, whatever the backend, and an
//!   assignment it stops puts the card in Needs You (`board.orchestrator_blocked`). ACP reports
//!   no token usage, so the `VyneAcp` backend's cost is 0 and the budget that bites is the
//!   number of calls a day; `DirectApi` reports the tokens the API returned, priced by the
//!   settings, and the log keeps the sizes of prompt and answer.
//! - **Fallback.** Grouping import candidates degrades: whatever goes wrong, the
//!   scanner's own heuristic grouping (by heading or module) stays as it was.

mod catalogue;
mod direct;
mod host;
mod prompts;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use board_core::{
    AcpError, AcpModel, AcpRequest, BackendKind, Cancel, McpServer, ORCHESTRATOR_AGENT,
    OrchestratorSettings, VyneAcpAgent, group_schema, plan_schema, rule_schema,
};
use serde_json::{Value, json};

pub use catalogue::{Capability, Catalogue, Outcome};
pub use direct::{DirectApiBackend, KEY_ACCOUNT, KEY_SERVICE, KeyError, KeyStore, KeychainKeys};
pub use host::{Done, Host, Work};
pub use prompts::PlanRequest;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the {0:?} orchestrator backend is not built yet")]
    NotBuilt(BackendKind),
    #[error("no orchestrator is available: {0}")]
    Unavailable(String),
    /// The day's budget is spent: the message says which limit.
    #[error("{0}")]
    OverBudget(String),
    #[error(transparent)]
    Backend(#[from] AcpError),
    #[error("the orchestrator did not answer with JSON (it said: {0})")]
    NoJson(String),
    #[error("the orchestrator's turn ended with {0}")]
    Stopped(String),
    /// The engine refused what the orchestrator said: its guardrails or schema.
    #[error("{0}")]
    Refused(String),
    #[error("the engine failed: {0}")]
    Engine(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the orchestrator sends commands to: the engine, in process.
pub trait Sink {
    fn call(&self, tool: &str, args: Value) -> std::result::Result<Value, String>;
}

impl<F: Fn(&str, Value) -> std::result::Result<Value, String>> Sink for F {
    fn call(&self, tool: &str, args: Value) -> std::result::Result<Value, String> {
        self(tool, args)
    }
}

/// One structured question for a backend.
pub struct Ask {
    /// What it is for, as the log says it.
    pub purpose: &'static str,
    pub prompt: String,
    pub schema: Value,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub timeout: Duration,
    /// The settings the call is made under: a provider API reads its endpoint and prices here.
    pub settings: OrchestratorSettings,
    /// Tools the backend's agent may call (the orchestrator-only MCP server, if wired).
    pub tools: Vec<McpServer>,
    pub cwd: PathBuf,
}

/// What a backend answers. Untrusted.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub json: Value,
    pub text: String,
    pub agent: String,
    /// In millionths; 0 when the backend does not say.
    pub cost_micros: u64,
    /// Tokens the API returned, `(input, output)`; `None` when the backend does not say.
    pub tokens: Option<(u64, u64)>,
}

pub trait Backend: Send + Sync {
    fn kind(&self) -> BackendKind;
    fn available(&self) -> bool;
    /// The agents and models the backend can use, for the capability catalogue.
    fn models(&self) -> Vec<AcpModel>;
    fn ask(&self, ask: &Ask, cancel: &Cancel) -> Result<Answer>;
}

/// The `VyneAcp` backend: Vyne's own ACP agent, whatever version it speaks.
pub struct VyneAcpBackend {
    agent: Arc<dyn VyneAcpAgent>,
}

impl VyneAcpBackend {
    pub fn new(agent: Arc<dyn VyneAcpAgent>) -> Self {
        Self { agent }
    }
}

impl Backend for VyneAcpBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::VyneAcp
    }

    fn available(&self) -> bool {
        self.agent.available()
    }

    fn models(&self) -> Vec<AcpModel> {
        self.agent.models()
    }

    fn ask(&self, ask: &Ask, cancel: &Cancel) -> Result<Answer> {
        let request = AcpRequest {
            prompt: ask.prompt.clone(),
            schema: Some(ask.schema.to_string()),
            agent: ask.agent.clone(),
            model: ask.model.clone(),
            tools: ask.tools.clone(),
            cwd: ask.cwd.clone(),
            timeout: ask.timeout,
        };
        let response = self.agent.run(&request, cancel)?;
        if !matches!(response.stop.as_str(), "end_turn" | "") {
            return Err(Error::Stopped(response.stop));
        }
        let json = response
            .json
            .ok_or_else(|| Error::NoJson(snippet(&response.text)))?;
        Ok(Answer {
            json,
            text: response.text,
            agent: response.agent,
            cost_micros: 0,
            tokens: None,
        })
    }
}

fn snippet(text: &str) -> String {
    let short: String = text.chars().take(120).collect();
    short.replace('\n', " ")
}

/// What grouping import candidates came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grouping {
    Orchestrated {
        changed: u64,
        merged: u64,
    },
    /// The orchestrator could not be used: the heuristic grouping stands, and this says why.
    Fallback(String),
}

/// What assigning a card came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    pub card_id: i64,
    /// False: below the confidence threshold, so the card waits for the user.
    pub assigned: bool,
}

pub struct Orchestrator<S> {
    sink: S,
    /// The first is the default; the settings pick by kind.
    backends: Vec<Box<dyn Backend>>,
    /// Where the backend's agent works: the project's root, or a scratch directory.
    cwd: PathBuf,
    tools: Vec<McpServer>,
}

fn engine(error: String) -> Error {
    Error::Engine(error)
}

impl<S: Sink> Orchestrator<S> {
    pub fn new(sink: S, backend: Box<dyn Backend>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            sink,
            backends: vec![backend],
            cwd: cwd.into(),
            tools: Vec::new(),
        }
    }

    /// Adds a backend the settings may choose (`DirectApi`).
    pub fn with_backend(mut self, backend: Box<dyn Backend>) -> Self {
        self.backends.push(backend);
        self
    }

    fn backend_for(&self, kind: BackendKind) -> Option<&dyn Backend> {
        self.backends
            .iter()
            .find(|b| b.kind() == kind)
            .map(|b| &**b)
    }

    /// Gives the backend's agent these MCP servers (the board's orchestrator tools).
    pub fn with_tools(mut self, tools: Vec<McpServer>) -> Self {
        self.tools = tools;
        self
    }

    /// The engine, for whoever hosts this orchestrator.
    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn settings(&self) -> Result<OrchestratorSettings> {
        let said = self
            .sink
            .call("board.orchestrator_settings", json!({}))
            .map_err(engine)?;
        serde_json::from_value(said).map_err(|e| Error::Engine(e.to_string()))
    }

    /// The capability catalogue and outcome stats of the agents, as they are now.
    pub fn catalogue(&self) -> Result<Catalogue> {
        let settings = self.settings()?;
        self.catalogue_with(&settings, &self.cards(None)?)
    }

    fn cards(&self, project: Option<&str>) -> Result<Vec<Value>> {
        let said = self
            .sink
            .call("board.cards", json!({ "project": project }))
            .map_err(engine)?;
        Ok(said["cards"].as_array().cloned().unwrap_or_default())
    }

    fn catalogue_with(
        &self,
        settings: &OrchestratorSettings,
        cards: &[Value],
    ) -> Result<Catalogue> {
        let said = self
            .sink
            .call("board.sessions", json!({}))
            .map_err(engine)?;
        let sessions = said["sessions"].as_array().cloned().unwrap_or_default();
        Ok(Catalogue::build(
            &self
                .backend_for(settings.backend)
                .unwrap_or(&*self.backends[0])
                .models(),
            &sessions,
            cards,
            &settings.strengths,
        ))
    }

    /// Asks the backend, within the budget, and logs the call whatever came of it.
    fn ask(
        &self,
        project: &str,
        purpose: &'static str,
        prompt: String,
        schema: Value,
        cancel: &Cancel,
    ) -> Result<Answer> {
        let settings = self.settings()?;
        let Some(backend) = self.backend_for(settings.backend) else {
            return Err(Error::NotBuilt(settings.backend));
        };
        let budget = self
            .sink
            .call("board.orchestrator_budget", json!({}))
            .map_err(engine)?;
        if budget["allowed"] == json!(false) {
            return Err(Error::OverBudget(
                budget["reason"]
                    .as_str()
                    .unwrap_or("the orchestrator's budget is spent")
                    .to_owned(),
            ));
        }
        if !backend.available() {
            return Err(Error::Unavailable(match settings.backend {
                BackendKind::DirectApi => "no API key is set in the keychain".to_owned(),
                _ => "no ACP agent is configured, or its program is not found".to_owned(),
            }));
        }
        let input_chars = prompt.chars().count() as u64;
        let ask = Ask {
            purpose,
            prompt,
            schema,
            agent: settings.agent.clone(),
            model: settings.model.clone(),
            timeout: Duration::from_secs(settings.timeout_secs),
            settings: settings.clone(),
            tools: self.tools.clone(),
            cwd: self.cwd.clone(),
        };
        let outcome = backend.ask(&ask, cancel);
        let (ok, cost, output_chars, agent, note) = match &outcome {
            Ok(answer) => (
                true,
                answer.cost_micros,
                answer.text.chars().count() as u64,
                Some(answer.agent.clone()),
                answer
                    .tokens
                    .map_or_else(String::new, |(i, o)| format!("tokens {i} in, {o} out")),
            ),
            Err(why) => (false, 0, 0, None, why.to_string()),
        };
        let logged = json!({ "entry": {
            "project": project, "purpose": purpose, "backend": format!("{:?}", backend.kind()),
            "agent": agent.or(settings.agent), "model": settings.model, "ok": ok,
            "cost_micros": cost, "input_chars": input_chars, "output_chars": output_chars,
            "note": note.chars().take(1000).collect::<String>(),
        } });
        self.sink
            .call("board.orchestrator_log", logged)
            .map_err(engine)?;
        outcome
    }

    /// Runs `act` in a session of the orchestrator's own, which ends after.
    fn in_session<T>(&self, project: &str, act: impl FnOnce(i64) -> Result<T>) -> Result<T> {
        let started = self
            .sink
            .call(
                "sync_start",
                json!({
                    "agent": ORCHESTRATOR_AGENT, "cwd": self.cwd, "project": project,
                    "origin": "vyne_acp", "model": null,
                }),
            )
            .map_err(engine)?;
        let id = started["session_id"]
            .as_i64()
            .ok_or_else(|| Error::Engine("no session".to_owned()))?;
        let done = act(id);
        // A session that cannot be ended lapses by itself.
        let _ = self
            .sink
            .call("board.end_session", json!({ "session_id": id }));
        done
    }

    /// Sends the orchestrator's output as the tool's arguments: the engine validates it.
    fn submit(&self, session: i64, tool: &str, output: Value) -> Result<Value> {
        let Value::Object(mut args) = output else {
            return Err(Error::Refused(format!(
                "{tool}: the orchestrator's answer is not a JSON object"
            )));
        };
        args.insert("session_id".to_owned(), json!(session));
        self.sink
            .call(tool, Value::Object(args))
            .map_err(Error::Refused)
    }

    /// Plans a deliverable. The plan waits for approval (`board.approve_plan`); returns its id.
    pub fn plan(&self, project: &str, request: &PlanRequest, cancel: &Cancel) -> Result<i64> {
        let catalogue = self.catalogue()?;
        let answer = self.ask(
            project,
            "plan",
            prompts::plan(request, &catalogue),
            plan_schema(),
            cancel,
        )?;
        self.in_session(project, |session| {
            let made = self.submit(session, "submit_plan", answer.json)?;
            made["plan_id"]
                .as_i64()
                .ok_or_else(|| Error::Engine("no plan id".to_owned()))
        })
    }

    /// Assigns a queued card. Below the confidence threshold it goes to Needs You instead.
    pub fn assign(&self, project: &str, card_id: i64, cancel: &Cancel) -> Result<Assigned> {
        let settings = self.settings()?;
        let detail = self
            .sink
            .call("board.card", json!({ "card_id": card_id }))
            .map_err(engine)?;
        let cards = self.cards(Some(project))?;
        let catalogue = self.catalogue_with(&settings, &cards)?;
        let prompt = prompts::assign(&detail["card"], &catalogue, settings.confidence_threshold);
        let answer = match self.ask(
            project,
            "assign",
            prompt,
            board_core::assign_schema(),
            cancel,
        ) {
            // The budget stops the orchestrator, not the work: the user picks the agent.
            Err(Error::OverBudget(why)) => {
                let _ = self.in_session(project, |session| {
                    self.sink
                        .call(
                            "board.orchestrator_blocked",
                            json!({ "session_id": session, "card_id": card_id, "reason": why }),
                        )
                        .map_err(engine)
                });
                return Err(Error::OverBudget(why));
            }
            other => other?,
        };
        self.in_session(project, |session| {
            let done = self.submit(session, "assign", answer.json)?;
            Ok(Assigned {
                card_id,
                assigned: done["assigned"] == json!(true),
            })
        })
    }

    /// Suggests rules from how cards ended. Returns the ids of those the engine kept.
    pub fn suggest_rules(&self, project: &str, cancel: &Cancel) -> Result<Vec<i64>> {
        let settings = self.settings()?;
        let cards = self.cards(Some(project))?;
        let catalogue = self.catalogue_with(&settings, &cards)?;
        let schema = json!({ "type": "array", "maxItems": 3, "items": rule_schema() });
        let answer = self.ask(
            project,
            "rules",
            prompts::rules(&catalogue, &cards),
            schema,
            cancel,
        )?;
        let Value::Array(rules) = answer.json else {
            return Err(Error::Refused(
                "rules: the orchestrator's answer is not a JSON array".to_owned(),
            ));
        };
        if rules.len() > 3 {
            return Err(Error::Refused(
                "rules: more than three rules at once".to_owned(),
            ));
        }
        self.in_session(project, |session| {
            let mut kept = Vec::new();
            for rule in rules {
                let made = self.submit(session, "propose_rule", rule)?;
                kept.extend(made["rule_id"].as_i64());
            }
            Ok(kept)
        })
    }

    /// Groups and classifies the project's pending import candidates. It never fails the
    /// import: when the orchestrator cannot be used or its answer is refused, the
    /// heuristic grouping stays and [`Grouping::Fallback`] says why.
    pub fn group_import(&self, project: &str, cancel: &Cancel) -> Result<Grouping> {
        let found = self
            .sink
            .call(
                "board.import_candidates",
                json!({ "project": project, "state": "pending" }),
            )
            .map_err(engine)?;
        let candidates = found["candidates"].as_array().cloned().unwrap_or_default();
        if candidates.is_empty() {
            return Ok(Grouping::Orchestrated {
                changed: 0,
                merged: 0,
            });
        }
        let tried = self
            .ask(
                project,
                "group",
                prompts::group(&candidates),
                group_schema(),
                cancel,
            )
            .and_then(|answer| {
                let Value::Object(mut args) = answer.json else {
                    return Err(Error::Refused(
                        "group: the orchestrator's answer is not a JSON object".to_owned(),
                    ));
                };
                args.insert("project".to_owned(), json!(project));
                self.sink
                    .call("board.import_group", Value::Object(args))
                    .map_err(Error::Refused)
            });
        Ok(match tried {
            Ok(done) => Grouping::Orchestrated {
                changed: done["changed"].as_u64().unwrap_or(0),
                merged: done["merged"].as_u64().unwrap_or(0),
            },
            Err(why) => Grouping::Fallback(why.to_string()),
        })
    }
}

#[cfg(test)]
mod tests;
