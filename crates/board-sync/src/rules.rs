//! Routing rules in the engine (M43) and the deliverables of M39. `board-core`'s `resolve` is
//! the pure decision; this module gives it the cards, the live sessions and the stored
//! rules, and acts on the verdict, before the orchestrator is asked anything:
//!
//! - a card override (the deliverable's agent) or an active rule gives the card an agent,
//!   with the reason kept as the card's assignment (`Why this agent?`);
//! - when no live session of that agent exists, the card is `WaitingForAgent`, and it goes
//!   back to `Assigned` when one appears (`wake`, run at `sync_start` and `next_work`);
//! - a rule that requires approval puts the card in Needs You with the proposal as its
//!   assignment, and the user's pick (`board.assign`) is the approval;
//! - when nothing decides, the card stays queued, which is what the orchestrator's host
//!   looks for.
//!
//! Only the user changes a rule's status: these are `board.` commands, which no agent is
//! offered, and an orchestrator's rule is stored `suggested`.

use board_core::{
    Allow, AssignSource, Assignment, Card, CardId, Deliverable, Entry, Fleet, Live, ProjectId,
    Resolution, Rule, RuleStatus, Scope, Stage, Status, Subject, first_match, resolve,
};
use board_store::{RuleRow, Tx};
use serde_json::{Value, json};

use crate::{Command, Context, Error, Result};

/// The `project` of a rule that belongs to no project.
pub const GLOBAL: &str = "*";

fn damaged(error: &serde_json::Error) -> Error {
    Error::refused(format!("stored data is damaged: {error}"))
}

fn global() -> ProjectId {
    ProjectId(GLOBAL.to_owned())
}

/// What kind of work a card is, as rules say `kind`: `fix` and `test` for the cards the
/// lifecycle makes ("Fix: ...", "Test: ..."), and `feature` for the rest.
pub fn kind_of(card: &Card) -> &'static str {
    if card.title.starts_with("Fix: ") {
        "fix"
    } else if card.title.starts_with("Test: ") {
        "test"
    } else {
        "feature"
    }
}

/// The comma-separated list on the last line of a card's detail that starts `label`: a
/// plan's approval writes `Tags:` and `Files:` there.
fn listed(detail: &str, label: &str) -> Vec<String> {
    detail
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(label))
        .map(|rest| {
            rest.split(',')
                .map(|item| item.trim().to_owned())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

impl Context<'_> {
    fn rule_project(&self, project: &str) -> Result<ProjectId> {
        if project == GLOBAL {
            Ok(global())
        } else {
            self.project(project)
        }
    }

    /// The names a project goes by, for a rule that names projects.
    fn names(&self, project: &ProjectId) -> Vec<String> {
        let mut names = vec![project.0.clone()];
        if let Some(info) = self.registry.and_then(|r| r.project(project)) {
            names.push(info.name);
        }
        names
    }

    pub(crate) fn subject(&self, card: &Card) -> Subject {
        let mut files = card.files.clone();
        files.extend(listed(&card.detail, "Files: "));
        Subject {
            project_names: self.names(&card.project),
            stage: card.stage,
            tags: listed(&card.detail, "Tags: "),
            files,
            kind: Some(kind_of(card).to_owned()),
            attempt: card.attempt,
        }
    }

    /// The project's active rules, then the global ones, each in the user's order. A rule
    /// whose stored JSON no longer reads is skipped, not fatal.
    fn entries(&self, tx: &Tx<'_>, project: &ProjectId) -> Result<Vec<Entry>> {
        let read = tx.read();
        let mut all = Vec::new();
        for (scope, owner) in [(Scope::Project, project.clone()), (Scope::Global, global())] {
            for row in read.rules(&owner, Some("active"))? {
                if let Ok(rule) = serde_json::from_str::<Rule>(&row.data) {
                    all.push(Entry {
                        id: row.id,
                        scope,
                        rule,
                    });
                }
            }
        }
        Ok(all)
    }

    /// The sessions that can take this project's cards now, and what each agent holds.
    fn fleet(&self, tx: &Tx<'_>, project: &ProjectId) -> Result<Fleet> {
        let read = tx.read();
        let live = read
            .open_sessions()?
            .into_iter()
            .filter(|s| {
                s.live(self.now, self.timing.session_ms)
                    && s.agent != board_core::ORCHESTRATOR_AGENT
                    && s.project.as_ref().is_none_or(|p| p == project)
            })
            .map(|s| Live {
                agent: s.agent,
                model: s.model,
            })
            .collect();
        let mut busy: Vec<(String, u32)> = Vec::new();
        for card in read.cards(Some(project))? {
            let holds = matches!(
                card.status,
                Status::Assigned | Status::Claimed | Status::NeedsYou
            );
            if let (true, Some(agent)) = (holds, card.assignee) {
                match busy.iter_mut().find(|(name, _)| *name == agent) {
                    Some((_, n)) => *n += 1,
                    None => busy.push((agent, 1)),
                }
            }
        }
        Ok(Fleet { live, busy })
    }

    pub(crate) fn deliverable(&self, tx: &Tx<'_>, card: &Card) -> Result<Option<Deliverable>> {
        let Some(slug) = &card.deliverable else {
            return Ok(None);
        };
        for row in tx.read().deliverables(&card.project)? {
            if &row.slug == slug {
                return Ok(Some(
                    serde_json::from_str(&row.data).map_err(|e| damaged(&e))?,
                ));
            }
        }
        Ok(None)
    }

    fn assignment(&self, tx: &Tx<'_>, card: CardId) -> Result<Option<Assignment>> {
        tx.read()
            .assignment(card)?
            .map(|text| serde_json::from_str(&text).map_err(|e| damaged(&e)))
            .transpose()
    }

    fn put(&self, tx: &Tx<'_>, card: CardId, assignment: &Assignment) -> Result<()> {
        let data = serde_json::to_string(assignment).map_err(|e| damaged(&e))?;
        tx.put_assignment(card, &data, self.now)?;
        Ok(())
    }

    /// Gives a queued card to an agent by the rules, before the orchestrator is asked. A
    /// card that already has an agent, or that no rule covers, is left as it is.
    pub(crate) fn route(&self, tx: &Tx<'_>, card: &mut Card) -> Result<()> {
        if card.status != Status::Queued || card.assignee.is_some() {
            return Ok(());
        }
        let chosen = self.deliverable(tx, card)?.and_then(|d| {
            d.agent.map(|agent| Allow {
                agent,
                model: d.model,
            })
        });
        let entries = self.entries(tx, &card.project)?;
        let fleet = self.fleet(tx, &card.project)?;
        let resolved = resolve(&self.subject(card), chosen.as_ref(), &entries, &fleet);
        let mut waiting = false;
        let (allow, source, reason, approval) = match resolved.resolution {
            Resolution::Orchestrator => return Ok(()),
            Resolution::Override { allow } => {
                let reason = format!("the deliverable names {}", allow.agent);
                (allow, AssignSource::Override, reason, false)
            }
            Resolution::Rule {
                id,
                name,
                allow,
                approval,
                ..
            } => {
                let reason = format!("rule {name:?} matched and {} is available", allow.agent);
                (allow, AssignSource::Rule(id), reason, approval)
            }
            Resolution::Waiting {
                id,
                name,
                wanted,
                approval,
                ..
            } => {
                let reason = format!(
                    "rule {name:?} matched, but no session of {} is free to take it yet",
                    wanted.agent
                );
                waiting = true;
                (wanted, AssignSource::Rule(id), reason, approval)
            }
        };
        let assignment = Assignment {
            source,
            agent: allow.agent.clone(),
            model: allow.model.clone(),
            reason: if approval {
                format!("{reason}; the rule asks you to approve the agent")
            } else {
                reason
            },
            confidence: 100,
            alternatives: Vec::new(),
        };
        if approval {
            card.escalate(self.now)?;
            self.save(tx, card, "card.escalated", None)?;
        } else {
            card.assign(&allow.agent, self.now)?;
            if waiting || !fleet.has(&allow) {
                card.no_agent(self.now)?;
            }
            self.save(tx, card, "card.assigned", None)?;
        }
        self.put(tx, card.id, &assignment)
    }

    /// A card that was just given an agent waits for one if no live session is that agent.
    pub(crate) fn settle(&self, tx: &Tx<'_>, card: &mut Card) -> Result<()> {
        let Some(agent) = card.assignee.clone() else {
            return Ok(());
        };
        if card.status != Status::Assigned {
            return Ok(());
        }
        let fleet = self.fleet(tx, &card.project)?;
        let wanted = Allow { agent, model: None };
        if !fleet.has(&wanted) {
            card.no_agent(self.now)?;
        }
        Ok(())
    }

    /// Routes the queued cards nobody has taken yet, after the rules changed.
    pub(crate) fn route_queued(&self, tx: &Tx<'_>, project: Option<&ProjectId>) -> Result<()> {
        for mut card in tx.read().cards(project)? {
            if card.status == Status::Queued && card.assignee.is_none() {
                self.route(tx, &mut card)?;
            }
        }
        Ok(())
    }

    /// Lets the cards that wait for an agent have one, now that a session may have come.
    pub(crate) fn wake(&self, tx: &Tx<'_>, project: Option<&ProjectId>) -> Result<()> {
        for mut card in tx.read().cards(project)? {
            if card.status != Status::WaitingForAgent {
                continue;
            }
            let Some(assignee) = card.assignee.clone() else {
                continue;
            };
            let fleet = self.fleet(tx, &card.project)?;
            let known = self.assignment(tx, card.id)?;
            let mut agent = assignee.clone();
            let mut model = known.as_ref().and_then(|a| a.model.clone());
            if let Some(Assignment {
                source: AssignSource::Rule(_),
                ..
            }) = known
            {
                let entries = self.entries(tx, &card.project)?;
                if let Resolution::Rule { allow, .. } =
                    resolve(&self.subject(&card), None, &entries, &fleet).resolution
                {
                    agent = allow.agent;
                    model = allow.model;
                }
            }
            let allow = Allow {
                agent: agent.clone(),
                model,
            };
            if fleet.has(&allow) {
                card.agent_appeared(self.now)?;
                card.assignee = Some(agent);
                self.save(tx, &card, "card.agent_appeared", None)?;
            }
        }
        Ok(())
    }

    fn rule_row(&self, tx: &Tx<'_>, id: i64) -> Result<RuleRow> {
        tx.read()
            .rule(id)?
            .ok_or_else(|| Error::refused(format!("there is no rule {id}")))
    }

    fn checked(&self, rule: &Rule) -> Result<String> {
        rule.check().map_err(|e| Error::refused(e.to_string()))?;
        serde_json::to_string(rule).map_err(|e| damaged(&e))
    }

    /// The commands of the Rules screen and the Deliverables screen.
    pub(crate) fn rules_command(&self, tx: &Tx<'_>, command: Command) -> Result<Value> {
        match command {
            Command::Rules { project, status } => {
                let project = self.rule_project(&project)?;
                let mut rules = Vec::new();
                let mut owners = vec![project.clone()];
                if project.0 != GLOBAL {
                    owners.push(global());
                }
                for owner in owners {
                    for row in tx.read().rules(&owner, status.as_deref())? {
                        rules.push(row_view(&row));
                    }
                }
                Ok(json!({ "rules": rules }))
            }
            Command::AddRule { project, rule } => {
                let project = self.rule_project(&project)?;
                let data = self.checked(&rule)?;
                let id = tx.add_rule(&project, "user", "active", &data, self.now)?;
                tx.log(
                    self.now,
                    "rule.added",
                    None,
                    None,
                    &json!({ "rule": id, "name": rule.name }),
                )?;
                self.rules_changed(tx, &project)?;
                Ok(json!({ "rule_id": id }))
            }
            Command::EditRule { rule_id, rule } => {
                let row = self.rule_row(tx, rule_id)?;
                let data = self.checked(&rule)?;
                tx.update_rule(rule_id, &row.status, Some(&data))?;
                tx.log(
                    self.now,
                    "rule.edited",
                    None,
                    None,
                    &json!({ "rule": rule_id }),
                )?;
                self.rules_changed(tx, &row.project)?;
                Ok(json!({}))
            }
            Command::SetRuleStatus { rule_id, status } => {
                let row = self.rule_row(tx, rule_id)?;
                let status = RuleStatus::parse(&status)
                    .ok_or_else(|| Error::refused(format!("{status:?} is not a rule status")))?;
                tx.update_rule(rule_id, status.as_str(), None)?;
                tx.log(
                    self.now,
                    "rule.status",
                    None,
                    None,
                    &json!({ "rule": rule_id, "status": status.as_str() }),
                )?;
                self.rules_changed(tx, &row.project)?;
                Ok(json!({ "status": status.as_str() }))
            }
            Command::MoveRule { rule_id, by } => {
                let row = self.rule_row(tx, rule_id)?;
                let same: Vec<RuleRow> = tx.read().rules(&row.project, Some(&row.status))?;
                let at = same.iter().position(|r| r.id == rule_id).unwrap_or(0);
                let to = (at as i64 + by.signum()).clamp(0, same.len() as i64 - 1) as usize;
                if to != at {
                    tx.swap_rules(rule_id, same[to].id)?;
                    tx.log(
                        self.now,
                        "rule.moved",
                        None,
                        None,
                        &json!({ "rule": rule_id }),
                    )?;
                    self.rules_changed(tx, &row.project)?;
                }
                Ok(json!({ "place": to }))
            }
            Command::DeleteRule { rule_id } => {
                let row = self.rule_row(tx, rule_id)?;
                tx.delete_rule(rule_id)?;
                tx.log(
                    self.now,
                    "rule.deleted",
                    None,
                    None,
                    &json!({ "rule": rule_id }),
                )?;
                self.rules_changed(tx, &row.project)?;
                Ok(json!({}))
            }
            Command::RulePreview {
                project,
                stage,
                tags,
                files,
                kind,
                attempt,
            } => {
                let project = self.project(&project)?;
                let entries = self.entries(tx, &project)?;
                let fleet = self.fleet(tx, &project)?;
                let subject = Subject {
                    project_names: self.names(&project),
                    stage,
                    tags,
                    files,
                    kind,
                    attempt,
                };
                let resolved = resolve(&subject, None, &entries, &fleet);
                let names: Vec<Value> = resolved
                    .matched
                    .iter()
                    .filter_map(|id| entries.iter().find(|e| e.id == *id))
                    .map(|e| json!({ "id": e.id, "name": e.rule.name }))
                    .collect();
                Ok(json!({ "resolution": resolved.resolution, "matched": names }))
            }
            Command::RuleCoverage { project } => {
                let project = self.project(&project)?;
                let entries = self.entries(tx, &project)?;
                let mut stages = serde_json::Map::new();
                let mut uncovered = Vec::new();
                let mut hits = vec![0_u32; entries.len()];
                let open: Vec<Card> = tx
                    .read()
                    .cards(Some(&project))?
                    .into_iter()
                    .filter(|c| !matches!(c.status, Status::Completed | Status::Failed))
                    .collect();
                for stage in [Stage::Plan, Stage::Build, Stage::Test] {
                    let mut total = 0;
                    let mut covered = 0;
                    for card in open.iter().filter(|c| c.stage == stage) {
                        total += 1;
                        match first_match(&self.subject(card), &entries) {
                            Some(found) => {
                                covered += 1;
                                if let Some(at) = entries.iter().position(|e| e.id == found.id) {
                                    hits[at] += 1;
                                }
                            }
                            None if uncovered.len() < 50 => uncovered.push(json!({
                                "id": card.id, "title": card.title, "stage": stage,
                            })),
                            None => {}
                        }
                    }
                    stages.insert(
                        stage.as_str().to_owned(),
                        json!({ "cards": total, "covered": covered }),
                    );
                }
                let rules: Vec<Value> = entries
                    .iter()
                    .zip(hits)
                    .map(|(e, n)| json!({ "id": e.id, "name": e.rule.name, "wins": n }))
                    .collect();
                Ok(json!({ "stages": stages, "uncovered": uncovered, "rules": rules }))
            }
            Command::RulesExport { project } => {
                let project = self.rule_project(&project)?;
                let mut out = Vec::new();
                for status in ["active", "disabled"] {
                    for row in tx.read().rules(&project, Some(status))? {
                        out.push(
                            serde_json::from_str::<Value>(&row.data).map_err(|e| damaged(&e))?,
                        );
                    }
                }
                Ok(json!({ "rules": out }))
            }
            Command::RulesImport { project, rules } => {
                let project = self.rule_project(&project)?;
                if rules.len() > 100 {
                    return Err(Error::refused("import at most 100 rules at once"));
                }
                let mut data = Vec::new();
                for (at, rule) in rules.iter().enumerate() {
                    data.push(
                        self.checked(rule)
                            .map_err(|e| Error::refused(format!("rule {}: {e}", at + 1)))?,
                    );
                }
                let mut ids = Vec::new();
                for text in &data {
                    ids.push(tx.add_rule(&project, "user", "active", text, self.now)?);
                }
                tx.log(
                    self.now,
                    "rule.imported",
                    None,
                    None,
                    &json!({ "count": ids.len() }),
                )?;
                self.rules_changed(tx, &project)?;
                Ok(json!({ "rule_ids": ids }))
            }
            Command::RuleDraft { card_id } => {
                let card = self.card(tx, card_id)?;
                let known = self.assignment(tx, card.id)?;
                let agent = known
                    .as_ref()
                    .map(|a| a.agent.clone())
                    .or(card.assignee.clone())
                    .ok_or_else(|| Error::refused("the card has no agent yet to make a rule of"))?;
                let subject = self.subject(&card);
                let rule = Rule {
                    name: format!("{} cards go to {agent}", card.stage.as_str()),
                    stage: Some(card.stage),
                    tags: subject.tags,
                    kind: subject.kind,
                    allow: vec![Allow {
                        agent,
                        model: known.and_then(|a| a.model),
                    }],
                    evidence: format!("made from card {}: {}", card.id.0, card.title),
                    ..Rule::default()
                };
                Ok(json!({ "rule": rule }))
            }
            Command::Deliverables { project } => {
                let project = self.project(&project)?;
                let cards = tx.read().cards(Some(&project))?;
                let mut out = Vec::new();
                for row in tx.read().deliverables(&project)? {
                    let mut item: Value =
                        serde_json::from_str(&row.data).map_err(|e| damaged(&e))?;
                    let mine: Vec<&Card> = cards
                        .iter()
                        .filter(|c| c.deliverable.as_deref() == Some(row.slug.as_str()))
                        .collect();
                    item["cards"] = json!(mine.len());
                    item["completed"] = json!(
                        mine.iter()
                            .filter(|c| c.status == Status::Completed)
                            .count()
                    );
                    item["created_ms"] = json!(row.created_ms);
                    out.push(item);
                }
                Ok(json!({ "deliverables": out }))
            }
            Command::SetDeliverable {
                project,
                deliverable,
            } => {
                let project = self.project(&project)?;
                deliverable
                    .check()
                    .map_err(|e| Error::refused(e.to_string()))?;
                let data = serde_json::to_string(&deliverable).map_err(|e| damaged(&e))?;
                let new = tx.put_deliverable(&project, &deliverable.slug, &data, self.now)?;
                tx.log(
                    self.now,
                    if new {
                        "deliverable.created"
                    } else {
                        "deliverable.edited"
                    },
                    None,
                    None,
                    &json!({ "project": project.0, "slug": deliverable.slug }),
                )?;
                Ok(json!({ "slug": deliverable.slug, "new": new }))
            }
            Command::RemoveDeliverable { project, slug } => {
                let project = self.project(&project)?;
                let used = tx
                    .read()
                    .cards(Some(&project))?
                    .iter()
                    .any(|c| c.deliverable.as_deref() == Some(slug.as_str()));
                if used {
                    return Err(Error::refused(
                        "cards still belong to this deliverable: cancel or finish them first",
                    ));
                }
                if !tx.delete_deliverable(&project, &slug)? {
                    return Err(Error::refused(format!("there is no deliverable {slug}")));
                }
                tx.log(
                    self.now,
                    "deliverable.removed",
                    None,
                    None,
                    &json!({ "slug": slug }),
                )?;
                Ok(json!({}))
            }
            _ => Err(Error::refused("not a rules command")),
        }
    }

    /// After the rules changed: queued cards are routed by them, and waiting ones may go.
    fn rules_changed(&self, tx: &Tx<'_>, owner: &ProjectId) -> Result<()> {
        let project = (owner.0 != GLOBAL).then_some(owner);
        self.route_queued(tx, project)?;
        self.wake(tx, project)
    }
}

fn row_view(row: &RuleRow) -> Value {
    let rule = match serde_json::from_str::<Rule>(&row.data) {
        Ok(rule) => json!(rule),
        Err(_) => serde_json::from_str(&row.data).unwrap_or(Value::Null),
    };
    json!({
        "id": row.id,
        "scope": if row.project.0 == GLOBAL { "global" } else { "project" },
        "project": row.project.0,
        "author": row.author,
        "status": row.status,
        "rule": rule,
        "at_ms": row.at_ms,
        "position": row.position,
    })
}
