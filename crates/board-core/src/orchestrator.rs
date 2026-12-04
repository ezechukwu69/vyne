//! What the orchestrator (M42) is configured with, what it answers, and the JSON Schemas of
//! its answers. Its output is untrusted: `board-sync` checks each answer against the schema
//! here, and then against the guardrails, before anything changes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The agent name of the orchestrator's own session. Only a session of this agent may call
/// `submit_plan`, `assign` and `propose_rule`.
pub const ORCHESTRATOR_AGENT: &str = "orchestrator";

/// The tools only the orchestrator may call, as the MCP server names them.
pub const ORCHESTRATOR_TOOLS: [&str; 3] = ["submit_plan", "assign", "propose_rule"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendKind {
    /// Vyne's own ACP agent, in process. The default.
    #[default]
    VyneAcp,
    /// A connected external session takes the role. Not built.
    AgentSession,
    /// A provider API, with structured output only (M48).
    DirectApi,
}

/// A day's limit on the orchestrator's calls; 0 means no limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    pub max_calls_per_day: u32,
    /// In millionths of the currency the backend reports its cost in.
    pub max_cost_micros_per_day: u64,
}

/// Edited in the UI (the settings item of M42 is `board-ui`'s).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OrchestratorSettings {
    /// Whether the host may use the orchestrator at all (M43). Off by default: it starts
    /// an agent, which the user turns on knowingly.
    pub enabled: bool,
    pub backend: BackendKind,
    /// The ACP agent's configured name; the first available one if none.
    pub agent: Option<String>,
    pub model: Option<String>,
    /// An assignment below this confidence, in percent, goes to Needs You.
    pub confidence_threshold: u8,
    pub timeout_secs: u64,
    pub budget: Budget,
    /// `DirectApi`: the chat-completions URL of the provider. `https`, or `http` on this
    /// machine only. The key is not a setting: it lives in the OS keychain.
    pub api_endpoint: Option<String>,
    /// `DirectApi`: what a million input and output tokens cost, in millionths of a currency
    /// unit; 0 records no cost.
    pub price_in_micros_per_mtok: u64,
    pub price_out_micros_per_mtok: u64,
    /// What the user says each agent is good at, for the capability catalogue.
    pub strengths: BTreeMap<String, Vec<String>>,
}

impl Default for OrchestratorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: BackendKind::default(),
            agent: None,
            model: None,
            confidence_threshold: 70,
            timeout_secs: 120,
            budget: Budget::default(),
            api_endpoint: None,
            price_in_micros_per_mtok: 0,
            price_out_micros_per_mtok: 0,
            strengths: BTreeMap::new(),
        }
    }
}

impl OrchestratorSettings {
    pub fn check(&self) -> Result<(), String> {
        if self.confidence_threshold > 100 {
            return Err("the confidence threshold is a percentage, at most 100".to_owned());
        }
        if !(1..=3600).contains(&self.timeout_secs) {
            return Err("the timeout is 1 to 3600 seconds".to_owned());
        }
        if let Some(url) = &self.api_endpoint {
            let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
                .iter()
                .any(|h| {
                    url.strip_prefix(h)
                        .is_some_and(|r| r.is_empty() || r.starts_with([':', '/']))
                });
            if !(url.starts_with("https://") || local) {
                return Err(
                    "the API endpoint is https (http only for this machine): the key goes with it"
                        .to_owned(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The items, by their place in the plan from 0, that must be done before this one. If
    /// not given, the item before it.
    #[serde(default)]
    pub after: Option<Vec<usize>>,
}

/// `submit_plan`'s arguments: a deliverable and its ordered items.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanOutput {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub items: Vec<PlanItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reason: String,
}

/// `assign`'s arguments (without `session_id`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignOutput {
    pub card_id: i64,
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    pub reason: String,
    /// In percent.
    pub confidence: u8,
    #[serde(default)]
    pub alternatives: Vec<Choice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignSource {
    Override,
    /// An active routing rule of this id (M43).
    Rule(i64),
    Orchestrator,
}

/// Why a card has the agent it has: what "Why this agent?" shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub source: AssignSource,
    pub agent: String,
    pub model: Option<String>,
    pub reason: String,
    pub confidence: u8,
    pub alternatives: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allow {
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
}

/// `propose_rule`'s arguments: a routing rule, which is only ever `Suggested`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleOutput {
    pub name: String,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub kind: Option<String>,
    pub allow: Vec<Allow>,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grouped {
    pub fingerprint: String,
    /// `todo`, `in_progress` or `done`.
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub confidence: Option<u8>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cluster {
    pub name: String,
    pub items: Vec<Grouped>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Duplicates {
    pub keep: String,
    pub drop: Vec<String>,
}

/// What the orchestrator says of a project's import candidates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupOutput {
    pub groups: Vec<Cluster>,
    #[serde(default)]
    pub duplicates: Vec<Duplicates>,
}

fn text(most: usize) -> Value {
    json!({ "type": "string", "maxLength": most })
}

fn list(item: Value, most: usize) -> Value {
    json!({ "type": "array", "items": item, "maxItems": most })
}

fn percent() -> Value {
    json!({ "type": "integer", "minimum": 0, "maximum": 100 })
}

pub fn plan_schema() -> Value {
    json!({
        "type": "object",
        "required": ["title", "items"],
        "additionalProperties": false,
        "properties": {
            "title": { "type": "string", "minLength": 1, "maxLength": 200 },
            "description": text(8000),
            "criteria": list(text(500), 30),
            "tags": list(text(50), 20),
            "items": {
                "type": "array", "minItems": 1, "maxItems": 50,
                "items": {
                    "type": "object",
                    "required": ["title"],
                    "additionalProperties": false,
                    "properties": {
                        "title": { "type": "string", "minLength": 1, "maxLength": 200 },
                        "detail": text(8000),
                        "files": list(text(512), 50),
                        "tags": list(text(50), 20),
                        "after": {
                            "type": "array", "maxItems": 50,
                            "items": { "type": "integer", "minimum": 0, "maximum": 49 },
                        },
                    },
                },
            },
        },
    })
}

pub fn assign_schema() -> Value {
    let choice = json!({
        "type": "object",
        "required": ["agent"],
        "additionalProperties": false,
        "properties": { "agent": text(100), "model": text(100), "reason": text(2000) },
    });
    json!({
        "type": "object",
        "required": ["card_id", "agent", "reason", "confidence"],
        "additionalProperties": false,
        "properties": {
            "card_id": { "type": "integer", "minimum": 1 },
            "agent": { "type": "string", "minLength": 1, "maxLength": 100 },
            "model": text(100),
            "reason": { "type": "string", "minLength": 1, "maxLength": 2000 },
            "confidence": percent(),
            "alternatives": list(choice, 5),
        },
    })
}

pub fn rule_schema() -> Value {
    json!({
        "type": "object",
        "required": ["name", "allow", "evidence"],
        "additionalProperties": false,
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 200 },
            "stage": { "enum": ["plan", "build", "test"] },
            "tags": list(text(50), 20),
            "files": list(text(512), 20),
            "kind": text(50),
            "allow": {
                "type": "array", "minItems": 1, "maxItems": 10,
                "items": {
                    "type": "object",
                    "required": ["agent"],
                    "additionalProperties": false,
                    "properties": { "agent": text(100), "model": text(100) },
                },
            },
            "evidence": { "type": "string", "minLength": 1, "maxLength": 4000 },
        },
    })
}

pub fn group_schema() -> Value {
    json!({
        "type": "object",
        "required": ["groups"],
        "additionalProperties": false,
        "properties": {
            "groups": {
                "type": "array", "maxItems": 500,
                "items": {
                    "type": "object",
                    "required": ["name", "items"],
                    "additionalProperties": false,
                    "properties": {
                        "name": { "type": "string", "minLength": 1, "maxLength": 200 },
                        "items": {
                            "type": "array", "maxItems": 2000,
                            "items": {
                                "type": "object",
                                "required": ["fingerprint"],
                                "additionalProperties": false,
                                "properties": {
                                    "fingerprint": text(100),
                                    "class": { "enum": ["todo", "in_progress", "done"] },
                                    "confidence": percent(),
                                    "tags": list(text(50), 20),
                                },
                            },
                        },
                    },
                },
            },
            "duplicates": {
                "type": "array", "maxItems": 500,
                "items": {
                    "type": "object",
                    "required": ["keep", "drop"],
                    "additionalProperties": false,
                    "properties": {
                        "keep": text(100),
                        "drop": { "type": "array", "minItems": 1, "maxItems": 50, "items": text(100) },
                    },
                },
            },
        },
    })
}

/// The schema of an orchestrator output's arguments.
pub fn schema_for(tool: &str) -> Option<Value> {
    Some(match tool {
        "submit_plan" => plan_schema(),
        "assign" => assign_schema(),
        "propose_rule" => rule_schema(),
        "board.import_group" => group_schema(),
        _ => return None,
    })
}
