//! The orchestrator's side of the engine (M42). The orchestrator is a client like any other:
//! it plans, assigns and suggests rules by calling `submit_plan`, `assign` and
//! `propose_rule` (tools only a session of the `orchestrator` agent may call), and sends the
//! grouping of import candidates as `board.import_group`. Its output is untrusted, so every
//! one is checked here, in this order: who is calling, the JSON Schema of `board-core`, then
//! the guardrails (what exists, what the user decided, what the user must still approve).
//! Nothing it says changes anything on its own: a plan waits for approval, a rule is only
//! ever `Suggested`, a card below the confidence threshold goes to Needs You, and an
//! import candidate still has to be accepted in the review.
//!
//! Every call to a backend is logged with its cost (`board.orchestrator_log`), and the day's
//! budget is read with `board.orchestrator_budget`.

use std::collections::{HashMap, HashSet};

use board_core::{
    AssignOutput, AssignSource, Assignment, CardId, GroupOutput, ORCHESTRATOR_AGENT,
    OrchestratorSettings, PlanOutput, ProjectId, RuleOutput, Session, SessionId, Stage, schema_for,
};
use board_import::{Class, ImportCandidate, State, Target};
use board_store::{CallRow, ImportRow, Tx};
use serde_json::{Map, Value, json};

use crate::schema::validate;
use crate::{Command, Context, Error, Result, TEXT, TITLE, files, text};

/// A plan the user has not yet decided on, at most, per project: a runaway orchestrator
/// cannot bury the user in them.
const OPEN_PLANS: usize = 10;
/// Suggested rules the user has not yet looked at, at most, per project.
const OPEN_RULES: usize = 20;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

pub(crate) fn settings(read: &board_store::Reader<'_>) -> Result<OrchestratorSettings> {
    match read.setting("orchestrator")? {
        Some(text) => serde_json::from_str(&text).map_err(|error| {
            Error::refused(format!("the orchestrator settings are damaged: {error}"))
        }),
        None => Ok(OrchestratorSettings::default()),
    }
}

/// A name of an agent or a model: no spaces or control characters.
pub(crate) fn name(what: &str, value: &str) -> Result<()> {
    text(what, value, 100)?;
    if value
        .chars()
        .all(|c| c.is_alphanumeric() || "._-:/+".contains(c))
    {
        Ok(())
    } else {
        Err(Error::refused(format!(
            "{what} {value:?} may hold only letters, digits and . _ - : / +"
        )))
    }
}

fn typed<T: serde::de::DeserializeOwned>(tool: &str, output: Map<String, Value>) -> Result<T> {
    let value = Value::Object(output);
    if let Some(schema) = schema_for(tool) {
        validate(&schema, &value).map_err(|why| {
            Error::refused(format!("{tool}: the output does not fit its schema: {why}"))
        })?;
    }
    serde_json::from_value(value)
        .map_err(|error| Error::refused(format!("{tool}: the output is not understood: {error}")))
}

fn damaged(error: &serde_json::Error) -> Error {
    Error::refused(format!("the orchestrator's data is damaged: {error}"))
}

fn tags(what: &str, list: &[String]) -> Result<()> {
    for tag in list {
        text(what, tag, 50)?;
    }
    Ok(())
}

impl Context<'_> {
    /// The session of a call to a tool only the orchestrator may use.
    fn orchestrator(&self, tx: &Tx<'_>, id: SessionId, tool: &str) -> Result<Session> {
        let session = self.session(tx, id)?;
        if session.agent != ORCHESTRATOR_AGENT || session.origin != board_core::Origin::VyneAcp {
            return Err(Error::refused(format!(
                "{tool} is the orchestrator's tool: it is not offered to other agents"
            )));
        }
        Ok(session)
    }

    fn project_of(session: &Session, tool: &str) -> Result<ProjectId> {
        session.project.clone().ok_or_else(|| {
            Error::refused(format!(
                "{tool}: the orchestrator's session names no project"
            ))
        })
    }

    pub(crate) fn orchestrator_command(&self, tx: &Tx<'_>, command: Command) -> Result<Value> {
        match command {
            Command::SubmitPlan { session_id, output } => {
                let session = self.orchestrator(tx, session_id, "submit_plan")?;
                let project = Self::project_of(&session, "submit_plan")?;
                let plan: PlanOutput = typed("submit_plan", output)?;
                tags("a tag", &plan.tags)?;
                for criterion in &plan.criteria {
                    text("a criterion", criterion, 500)?;
                }
                for item in &plan.items {
                    text("an item's title", &item.title, TITLE)?;
                    files(&item.files)?;
                    tags("a tag", &item.tags)?;
                }
                let open = tx
                    .read()
                    .plans(&project)?
                    .iter()
                    .filter(|row| row.status == "proposed")
                    .count();
                if open >= OPEN_PLANS {
                    return Err(Error::refused(format!(
                        "{open} plans already wait for the user: submit no more until they decide"
                    )));
                }
                let data = serde_json::to_string(&plan).map_err(|e| damaged(&e))?;
                let id = tx.add_plan(&project, &data, self.now)?;
                tx.log(
                    self.now,
                    "plan.submitted",
                    Some(session.id),
                    None,
                    &json!({ "plan": id, "title": plan.title, "items": plan.items.len() }),
                )?;
                Ok(json!({ "plan_id": id, "status": "proposed" }))
            }
            Command::OrchestratorAssign { session_id, output } => {
                let session = self.orchestrator(tx, session_id, "assign")?;
                let given: AssignOutput = typed("assign", output)?;
                name("agent", &given.agent)?;
                if let Some(model) = &given.model {
                    name("model", model)?;
                }
                for other in &given.alternatives {
                    name("an alternative's agent", &other.agent)?;
                    if let Some(model) = &other.model {
                        name("an alternative's model", model)?;
                    }
                }
                let mut card = self.card_of(tx, &session, CardId(given.card_id))?;
                let known = tx.read().assignment(card.id)?;
                if let Some(known) = known {
                    let known: Assignment =
                        serde_json::from_str(&known).map_err(|e| damaged(&e))?;
                    if known.source == AssignSource::Override {
                        return Err(Error::refused(
                            "the user chose this card's agent: the orchestrator never overrides it",
                        ));
                    }
                }
                let threshold = settings(&tx.read())?.confidence_threshold;
                let sure = given.confidence >= threshold;
                if sure {
                    card.assign(&given.agent, self.now)?;
                    self.settle(tx, &mut card)?;
                    self.save(tx, &card, "card.assigned", Some(session.id))?;
                } else {
                    card.escalate(self.now)?;
                    self.save(tx, &card, "card.escalated", Some(session.id))?;
                    let question = format!(
                        "The orchestrator is not sure which agent should take this card \
                         (best guess {}, {}% sure, below {}%). Pick one. {}",
                        given.agent, given.confidence, threshold, given.reason
                    );
                    tx.add_question(
                        card.id,
                        session.id,
                        &board_import::truncate(&question, TEXT),
                        self.now,
                    )?;
                }
                let assignment = Assignment {
                    source: AssignSource::Orchestrator,
                    agent: given.agent,
                    model: given.model,
                    reason: given.reason,
                    confidence: given.confidence,
                    alternatives: given.alternatives,
                };
                let data = serde_json::to_string(&assignment).map_err(|e| damaged(&e))?;
                tx.put_assignment(card.id, &data, self.now)?;
                Ok(json!({
                    "card_id": card.id,
                    "status": card.status.as_str(),
                    "assigned": sure,
                }))
            }
            Command::ProposeRule { session_id, output } => {
                let session = self.orchestrator(tx, session_id, "propose_rule")?;
                let project = Self::project_of(&session, "propose_rule")?;
                let rule: RuleOutput = typed("propose_rule", output)?;
                tags("a tag", &rule.tags)?;
                files(&rule.files)?;
                for allowed in &rule.allow {
                    name("agent", &allowed.agent)?;
                    if let Some(model) = &allowed.model {
                        name("model", model)?;
                    }
                }
                let waiting = tx.read().rules(&project, Some("suggested"))?.len();
                if waiting >= OPEN_RULES {
                    return Err(Error::refused(format!(
                        "{waiting} suggested rules already wait for the user: suggest no more"
                    )));
                }
                let data = serde_json::to_string(&rule).map_err(|e| damaged(&e))?;
                // Whatever the output says, a rule of the orchestrator starts as a suggestion.
                let id = tx.add_rule(&project, "orchestrator", "suggested", &data, self.now)?;
                tx.log(
                    self.now,
                    "rule.suggested",
                    Some(session.id),
                    None,
                    &json!({ "rule": id, "name": rule.name }),
                )?;
                Ok(json!({ "rule_id": id, "status": "suggested" }))
            }
            Command::Plans { project } => {
                let project = self.project(&project)?;
                let mut plans = Vec::new();
                for row in tx.read().plans(&project)? {
                    plans.push(plan_view(&row)?);
                }
                Ok(json!({ "plans": plans }))
            }
            Command::ApprovePlan { plan_id, items } => {
                let row = tx
                    .read()
                    .plan(plan_id)?
                    .ok_or_else(|| Error::refused(format!("there is no plan {plan_id}")))?;
                if row.status != "proposed" {
                    return Err(Error::refused(format!(
                        "plan {plan_id} is already {}",
                        row.status
                    )));
                }
                let plan: PlanOutput = serde_json::from_str(&row.data).map_err(|e| damaged(&e))?;
                let chosen: Vec<usize> = items.unwrap_or_else(|| (0..plan.items.len()).collect());
                let mut seen = HashSet::new();
                if chosen.is_empty()
                    || chosen
                        .iter()
                        .any(|at| *at >= plan.items.len() || !seen.insert(*at))
                {
                    return Err(Error::refused(
                        "name at least one item of the plan, each once and each there",
                    ));
                }
                let mut made = Vec::new();
                // Each item's card, by its place in the plan, for the items after it.
                let mut card_of: HashMap<usize, CardId> = HashMap::new();
                let mut previous: Option<CardId> = None;
                for at in chosen {
                    let item = &plan.items[at];
                    let mut detail = item.detail.clone();
                    detail.push_str(&format!("\n\nDeliverable: {}", plan.title));
                    if !plan.description.is_empty() {
                        detail.push_str(&format!("\n{}", plan.description));
                    }
                    if !plan.criteria.is_empty() {
                        detail.push_str("\n\nAcceptance criteria:");
                        for criterion in &plan.criteria {
                            detail.push_str(&format!("\n- {criterion}"));
                        }
                    }
                    let tags: Vec<&String> = plan.tags.iter().chain(&item.tags).collect();
                    if !tags.is_empty() {
                        let list: Vec<&str> = tags.iter().map(|t| t.as_str()).collect();
                        detail.push_str(&format!("\n\nTags: {}", list.join(", ")));
                    }
                    if !item.files.is_empty() {
                        detail.push_str(&format!("\nFiles: {}", item.files.join(", ")));
                    }
                    let detail = board_import::truncate(detail.trim(), TEXT);
                    let mut card =
                        tx.new_card(&row.project, Stage::Build, &item.title, &detail, self.now)?;
                    tx.log(
                        self.now,
                        "card.created",
                        None,
                        Some(card.id),
                        &json!({ "title": item.title, "plan": plan_id }),
                    )?;
                    // What the plan says comes first, or else the item before it.
                    let needs: Vec<CardId> = match &item.after {
                        Some(after) => after
                            .iter()
                            .filter_map(|i| card_of.get(i).copied())
                            .collect(),
                        None => previous.into_iter().collect(),
                    };
                    if !needs.is_empty() {
                        crate::set_needs(tx, &card, &needs)?;
                        card.needs = needs;
                    }
                    self.route(tx, &mut card)?;
                    card_of.insert(at, card.id);
                    previous = Some(card.id);
                    made.push(card.id);
                }
                tx.decide_plan(plan_id, "approved", &made, self.now)?;
                tx.log(
                    self.now,
                    "plan.approved",
                    None,
                    None,
                    &json!({ "plan": plan_id, "cards": made }),
                )?;
                Ok(json!({ "cards": made }))
            }
            Command::RejectPlan { plan_id } => {
                let row = tx
                    .read()
                    .plan(plan_id)?
                    .ok_or_else(|| Error::refused(format!("there is no plan {plan_id}")))?;
                if row.status != "proposed" {
                    return Err(Error::refused(format!(
                        "plan {plan_id} is already {}",
                        row.status
                    )));
                }
                tx.decide_plan(plan_id, "rejected", &[], self.now)?;
                tx.log(
                    self.now,
                    "plan.rejected",
                    None,
                    None,
                    &json!({ "plan": plan_id }),
                )?;
                Ok(json!({}))
            }
            Command::OrchestratorSettings {} => Ok(json!(settings(&tx.read())?)),
            Command::SetOrchestratorSettings { settings } => {
                settings.check().map_err(Error::Refused)?;
                for key in settings.strengths.keys() {
                    name("an agent", key)?;
                }
                if let Some(agent) = &settings.agent {
                    text("the agent", agent, 100)?;
                }
                if let Some(model) = &settings.model {
                    name("the model", model)?;
                }
                tx.set_setting("orchestrator", &json!(settings).to_string())?;
                tx.log(
                    self.now,
                    "orchestrator.settings",
                    None,
                    None,
                    &json!(settings),
                )?;
                Ok(json!({}))
            }
            Command::OrchestratorLog { entry } => {
                text("the purpose", &entry.purpose, 50)?;
                text("the backend", &entry.backend, 50)?;
                if entry.note.len() > 2000 {
                    return Err(Error::refused("the note is longer than 2000 characters"));
                }
                if let Some(project) = &entry.project {
                    text("the project", project, 1024)?;
                }
                let id = tx.add_call(&CallRow {
                    id: 0,
                    at_ms: self.now,
                    project: entry.project,
                    purpose: entry.purpose,
                    backend: entry.backend,
                    agent: entry.agent,
                    model: entry.model,
                    ok: entry.ok,
                    cost_micros: entry.cost_micros,
                    input_chars: entry.input_chars,
                    output_chars: entry.output_chars,
                    note: entry.note,
                })?;
                Ok(json!({ "call_id": id }))
            }
            Command::OrchestratorBudget {} => {
                let read = tx.read();
                let limits = settings(&read)?.budget;
                let since = self.now.saturating_sub(DAY_MS);
                let calls = read.calls(since, usize::MAX >> 1)?;
                let used = u32::try_from(calls.len()).unwrap_or(u32::MAX);
                let cost: u64 = calls.iter().map(|c| c.cost_micros).sum();
                let why = if limits.max_calls_per_day > 0 && used >= limits.max_calls_per_day {
                    Some(format!(
                        "the orchestrator's {} calls a day are used",
                        limits.max_calls_per_day
                    ))
                } else if limits.max_cost_micros_per_day > 0
                    && cost >= limits.max_cost_micros_per_day
                {
                    Some("the orchestrator's budget for the day is spent".to_owned())
                } else {
                    None
                };
                Ok(json!({
                    "calls": used,
                    "cost_micros": cost,
                    "max_calls_per_day": limits.max_calls_per_day,
                    "max_cost_micros_per_day": limits.max_cost_micros_per_day,
                    "allowed": why.is_none(),
                    "reason": why,
                }))
            }
            Command::OrchestratorCalls { limit } => {
                let limit = limit.unwrap_or(50).min(500);
                let calls = tx.read().calls(0, limit)?;
                Ok(json!({ "calls": calls.iter().map(call_view).collect::<Vec<_>>() }))
            }
            Command::ImportGroup { project, output } => {
                let project = self.project(&project)?;
                let grouping: GroupOutput = typed("board.import_group", output)?;
                self.apply_grouping(tx, &project, grouping)
            }
            _ => Err(Error::refused("not an orchestrator command")),
        }
    }

    /// Applies the orchestrator's clustering of the pending candidates. All or nothing:
    /// a name that is not a pending candidate refuses the lot. It can merge duplicates (as
    /// the user's merge does), name a group, set the class (a done item becomes knowledge,
    /// an open one a card) and add tags. It can lower a confidence but never raise one, so
    /// that it cannot push an item past the auto-accept threshold.
    fn apply_grouping(
        &self,
        tx: &Tx<'_>,
        project: &ProjectId,
        grouping: GroupOutput,
    ) -> Result<Value> {
        let rows: HashMap<String, ImportRow> = tx
            .read()
            .import_rows(project)?
            .into_iter()
            .filter(|row| State::parse(&row.state) == Some(State::Pending))
            .map(|row| (row.fingerprint.clone(), row))
            .collect();
        let named = grouping
            .groups
            .iter()
            .flat_map(|g| g.items.iter().map(|i| &i.fingerprint))
            .chain(
                grouping
                    .duplicates
                    .iter()
                    .flat_map(|d| std::iter::once(&d.keep).chain(&d.drop)),
            );
        for fingerprint in named {
            if !rows.contains_key(fingerprint) {
                return Err(Error::refused(format!(
                    "{fingerprint} is not a pending import candidate: nothing was changed"
                )));
            }
        }
        let mut dropped = HashSet::new();
        for duplicates in &grouping.duplicates {
            if duplicates.drop.contains(&duplicates.keep)
                || duplicates.drop.iter().any(|d| !dropped.insert(d.clone()))
            {
                return Err(Error::refused(
                    "a duplicate is dropped once, and never into itself: nothing was changed",
                ));
            }
        }
        for item in grouping.groups.iter().flat_map(|g| &g.items) {
            tags("a tag", &item.tags)?;
        }
        let mut merged = 0;
        for duplicates in &grouping.duplicates {
            let mut fingerprints = vec![duplicates.keep.clone()];
            fingerprints.extend(duplicates.drop.clone());
            self.import_command(
                tx,
                Command::ImportMerge {
                    project: project.0.clone(),
                    fingerprints,
                    title: None,
                },
            )?;
            merged += duplicates.drop.len();
        }
        let mut changed = 0;
        for cluster in &grouping.groups {
            text("a group's name", &cluster.name, TITLE)?;
            for item in &cluster.items {
                if dropped.contains(&item.fingerprint) {
                    continue;
                }
                let Some(row) = tx.read().import_row(project, &item.fingerprint)? else {
                    continue;
                };
                let mut candidate: ImportCandidate =
                    serde_json::from_str(&row.data).map_err(|e| damaged(&e))?;
                candidate.group = cluster.name.clone();
                if let Some(class) = &item.class {
                    let class = match class.as_str() {
                        "todo" => Class::Todo,
                        "in_progress" => Class::InProgress,
                        _ => Class::Done,
                    };
                    candidate.class = class;
                    candidate.target = match (class, candidate.target) {
                        (Class::Done, Target::Card { .. }) => Target::Knowledge {
                            kind: board_core::KnowledgeKind::ImplementedFeature,
                        },
                        (Class::Todo | Class::InProgress, Target::Knowledge { .. }) => {
                            Target::Card {
                                stage: Stage::Build,
                            }
                        }
                        (_, target) => target,
                    };
                }
                if let Some(confidence) = item.confidence {
                    candidate.confidence = candidate.confidence.min(confidence);
                }
                for tag in &item.tags {
                    if !candidate.tags.contains(tag) && candidate.tags.len() < 20 {
                        candidate.tags.push(tag.clone());
                    }
                }
                let data = serde_json::to_string(&candidate).map_err(|e| damaged(&e))?;
                tx.put_import(project, &ImportRow { data, ..row })?;
                changed += 1;
            }
        }
        tx.log(
            self.now,
            "import.grouped",
            None,
            None,
            &json!({ "changed": changed, "merged": merged }),
        )?;
        Ok(json!({ "changed": changed, "merged": merged }))
    }

    /// Why a card has its agent, for the card's detail.
    pub(crate) fn assignment_of(&self, tx: &Tx<'_>, card: CardId) -> Result<Value> {
        match tx.read().assignment(card)? {
            Some(data) => serde_json::from_str(&data).map_err(|e| damaged(&e)),
            None => Ok(Value::Null),
        }
    }

    /// Records the user's own pick, which the orchestrator then never overrides.
    pub(crate) fn record_override(
        &self,
        tx: &Tx<'_>,
        card: CardId,
        agent: &str,
        model: Option<String>,
    ) -> Result<()> {
        let assignment = Assignment {
            source: AssignSource::Override,
            agent: agent.to_owned(),
            model,
            reason: "picked by the user".to_owned(),
            confidence: 100,
            alternatives: Vec::new(),
        };
        let data = serde_json::to_string(&assignment).map_err(|e| damaged(&e))?;
        tx.put_assignment(card, &data, self.now)?;
        Ok(())
    }
}

fn plan_view(row: &board_store::PlanRow) -> Result<Value> {
    let plan: Value = serde_json::from_str(&row.data).map_err(|e| damaged(&e))?;
    Ok(json!({
        "id": row.id,
        "project": row.project,
        "status": row.status,
        "plan": plan,
        "cards": row.cards,
        "created_ms": row.created_ms,
        "decided_ms": row.decided_ms,
    }))
}

fn call_view(call: &CallRow) -> Value {
    json!({
        "id": call.id, "at_ms": call.at_ms, "project": call.project, "purpose": call.purpose,
        "backend": call.backend, "agent": call.agent, "model": call.model, "ok": call.ok,
        "cost_micros": call.cost_micros, "input_chars": call.input_chars,
        "output_chars": call.output_chars, "note": call.note,
    })
}

/// What `board.orchestrator_log` takes.
#[derive(Debug, serde::Deserialize)]
pub struct CallEntry {
    pub project: Option<String>,
    pub purpose: String,
    pub backend: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub ok: bool,
    #[serde(default)]
    pub cost_micros: u64,
    #[serde(default)]
    pub input_chars: u64,
    #[serde(default)]
    pub output_chars: u64,
    #[serde(default)]
    pub note: String,
}
