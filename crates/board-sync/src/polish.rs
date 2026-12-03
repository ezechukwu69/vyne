//! What M48 adds to the engine, all of it `board.` commands that no agent is offered:
//!
//! - **Commits** (`board.record_commit`): a commit found on a deliverable's branch becomes a
//!   step of the card working on it. [`CommitWatch`] polls the branches (`board-git`'s
//!   `Watcher`); the server runs it on a thread of its own.
//! - **Knowledge export** (`board.knowledge_export`): a project's active entries as Markdown or
//!   JSON, returned and, when the project has a root, written beside its other Vyne files.
//! - **Blocked** (`board.orchestrator_blocked`): a card the orchestrator could not be asked
//!   about (the day's budget is spent, say) goes to Needs You with the reason.

use std::collections::HashMap;
use std::path::PathBuf;

use board_core::{Card, Knowledge, ProjectId, SessionId, Status, StepKind, StepStatus};
use board_git::Watcher;
use board_store::Tx;
use serde_json::{Value, json};

use crate::{Command, Context, Engine, Error, Result, TEXT, TITLE};

/// The folder of a project's own board files, under its root.
const EXPORT_DIR: &str = ".vyne";

impl Context<'_> {
    pub(crate) fn polish_command(&self, tx: &Tx<'_>, command: Command) -> Result<Value> {
        match command {
            Command::RecordCommit {
                project,
                slug,
                sha,
                subject,
            } => {
                let project = ProjectId(project);
                let short: String = sha.chars().take(7).collect();
                let cards: Vec<Card> = tx
                    .read()
                    .cards(Some(&project))?
                    .into_iter()
                    .filter(|c| c.deliverable.as_deref() == Some(slug.as_str()))
                    .filter(|c| !matches!(c.status, Status::Completed | Status::Failed))
                    .collect();
                // The card that holds the branch now, else the one that worked on it last.
                let holder = cards
                    .iter()
                    .find(|c| c.claim.is_some())
                    .or_else(|| cards.iter().max_by_key(|c| c.updated_ms));
                let Some(card) = holder else {
                    return Ok(json!({ "recorded": false }));
                };
                let steps = tx.read().steps(card.id)?;
                let prefix = format!("Commit {short}:");
                if steps.iter().any(|s| s.title.starts_with(&prefix)) {
                    return Ok(json!({ "recorded": false }));
                }
                // A step needs a session: the holder's, else the last that reported.
                let Some(session) = card
                    .claim
                    .map(|c| c.session)
                    .or_else(|| steps.last().map(|s| s.session))
                else {
                    return Ok(json!({ "recorded": false }));
                };
                let title: String = format!("{prefix} {subject}").chars().take(TITLE).collect();
                let id = tx.add_step(
                    card.id,
                    session,
                    &title,
                    &sha,
                    StepKind::Edit,
                    StepStatus::Done,
                    None,
                    self.now,
                )?;
                tx.log(
                    self.now,
                    "step.reported",
                    Some(session),
                    Some(card.id),
                    &json!({ "id": id, "commit": sha }),
                )?;
                Ok(json!({ "recorded": true, "card_id": card.id }))
            }
            Command::KnowledgeExport {
                project,
                format,
                path,
            } => {
                let project = ProjectId(project);
                let markdown = match format.as_deref().unwrap_or("markdown") {
                    "markdown" | "md" => true,
                    "json" => false,
                    other => {
                        return Err(Error::refused(format!(
                            "export format {other:?}: it is markdown or json"
                        )));
                    }
                };
                let mut entries = tx.read().recent_knowledge(&project, usize::MAX >> 1)?;
                entries.reverse();
                let text = if markdown {
                    knowledge_markdown(&entries)
                } else {
                    serde_json::to_string_pretty(&entries)
                        .map_err(|e| Error::refused(e.to_string()))?
                        + "\n"
                };
                let target = match path {
                    Some(path) => Some(PathBuf::from(path)),
                    None => self.registry.and_then(|r| r.project(&project)).map(|info| {
                        let name = if markdown {
                            "knowledge.md"
                        } else {
                            "knowledge.json"
                        };
                        info.root.join(EXPORT_DIR).join(name)
                    }),
                };
                let written = match target {
                    Some(target) => {
                        if let Some(parent) = target.parent() {
                            std::fs::create_dir_all(parent).map_err(|e| {
                                Error::refused(format!("{}: {e}", parent.display()))
                            })?;
                        }
                        std::fs::write(&target, &text)
                            .map_err(|e| Error::refused(format!("{}: {e}", target.display())))?;
                        Some(target.display().to_string())
                    }
                    None => None,
                };
                Ok(json!({ "count": entries.len(), "text": text, "path": written }))
            }
            Command::OrchestratorBlocked {
                session_id,
                card_id,
                reason,
            } => {
                let session = self.session(tx, SessionId(session_id))?;
                let mut card = self.card(tx, card_id)?;
                if card.status != Status::Queued {
                    return Ok(json!({ "blocked": false }));
                }
                card.escalate(self.now)?;
                self.save(tx, &card, "card.escalated", Some(session.id))?;
                let question = format!(
                    "The orchestrator was not asked about this card: {reason}. Pick an agent yourself."
                );
                tx.add_question(
                    card.id,
                    session.id,
                    &question.chars().take(TEXT).collect::<String>(),
                    self.now,
                )?;
                Ok(json!({ "blocked": true }))
            }
            _ => Err(Error::refused("not a polish command")),
        }
    }
}

fn knowledge_markdown(entries: &[Knowledge]) -> String {
    let mut out = String::from("# Knowledge\n");
    for e in entries {
        out.push_str(&format!(
            "\n## {} ({:?})\n\n{}\n",
            e.title,
            e.kind,
            e.body.trim()
        ));
        if let Some(card) = e.card {
            out.push_str(&format!("\nCard: {}\n", card.0));
        }
        if !e.files.is_empty() {
            out.push_str(&format!("\nFiles: {}\n", e.files.join(", ")));
        }
    }
    out
}

/// Polls the branches of the deliverables that have open cards, and records new commits as
/// steps. The first poll of a branch reports all it holds; the engine records a commit once,
/// so a restart adds nothing.
#[derive(Default)]
pub struct CommitWatch {
    watchers: HashMap<(String, String), Watcher>,
}

impl CommitWatch {
    /// One pass; returns how many commits became steps. Git runs outside the engine's lock.
    pub fn tick(&mut self, engine: &Engine) -> usize {
        let Ok(said) = engine.call("board.cards", json!({})) else {
            return 0;
        };
        let mut open: Vec<(String, String)> = Vec::new();
        for card in said["cards"].as_array().cloned().unwrap_or_default() {
            let (Some(project), Some(slug)) =
                (card["project"].as_str(), card["deliverable"].as_str())
            else {
                continue;
            };
            if matches!(card["status"].as_str(), Some("completed" | "failed")) {
                continue;
            }
            let key = (project.to_owned(), slug.to_owned());
            if !open.contains(&key) {
                open.push(key);
            }
        }
        self.watchers.retain(|key, _| open.contains(key));
        let mut found = 0;
        for key in open {
            let Some(root) = engine.registered_root(&key.0) else {
                continue;
            };
            let watcher = self.watchers.entry(key.clone()).or_default();
            let Ok(commits) = watcher.poll(&root, &key.1) else {
                continue;
            };
            for commit in commits {
                let done = engine.call(
                    "board.record_commit",
                    json!({ "project": key.0, "slug": key.1, "sha": commit.sha, "subject": commit.subject }),
                );
                if matches!(done, Ok(ref v) if v["recorded"] == json!(true)) {
                    found += 1;
                }
            }
        }
        found
    }
}
