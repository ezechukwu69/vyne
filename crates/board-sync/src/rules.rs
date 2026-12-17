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
//! The commands that listed, added, edited and ordered rules went with the old Board's
//! Rules screen (2026-12-17); the rules already stored still route. An orchestrator's rule
//! is stored `suggested`, which only a rebuilt Rules screen can accept.

use board_core::{
    Allow, AssignSource, Assignment, Card, CardId, Deliverable, Entry, Fleet, Live, ProjectId,
    Resolution, Rule, Scope, Status, Subject, resolve,
};
use board_store::Tx;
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

    /// The commands of goals as deliverables: listing, setting and removing them.
    pub(crate) fn rules_command(&self, tx: &Tx<'_>, command: Command) -> Result<Value> {
        match command {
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
            _ => Err(Error::refused("not a deliverables command")),
        }
    }
}
