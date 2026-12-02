//! The orchestrator's host (M43): what decides when the orchestrator is asked. The server
//! builds an [`Orchestrator`] over `VyneAcpBackend` and gives it to a [`Host`], which a
//! thread ticks every couple of seconds. It does nothing while the `enabled` orchestrator
//! setting is off (the default), and then it only follows what the spec says:
//!
//! - a new deliverable (`deliverable.created`) is planned (`plan`);
//! - a finished import scan (`import.scanned`) has its candidates grouped (`group_import`);
//! - a queued card that no rule covered (still queued, with no agent, after the engine
//!   routed it) is assigned (`assign`).
//!
//! One operation runs per tick, and only what happened after the host first looked is
//! considered for plans and groups, so enabling the orchestrator does not plan the past.
//! Cards that were already queued are assigned, within the day's budget. Nothing here
//! changes the board: each operation sends the orchestrator's output to the engine, which
//! checks it, and a plan still waits for the user's approval.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use board_core::Cancel;
use serde_json::{Value, json};

use crate::{Error, Orchestrator, PlanRequest, Sink};

/// What waits to be asked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Work {
    Plan { project: String, slug: String },
    Group { project: String },
    Assign { project: String, card: i64 },
}

/// What one tick did, for the log.
#[derive(Debug)]
pub struct Done {
    pub work: Work,
    pub result: Result<String, String>,
}

/// Ticks after an unavailable or over-budget orchestrator before asking again.
const COOLDOWN: u32 = 30;

pub struct Host<S> {
    orchestrator: Orchestrator<S>,
    seq: i64,
    started: bool,
    queue: VecDeque<Work>,
    /// Cards already asked about: each is tried once until the host restarts.
    tried: HashSet<i64>,
    cooldown: u32,
}

impl<S: Sink> Host<S> {
    pub fn new(orchestrator: Orchestrator<S>) -> Self {
        Self {
            orchestrator,
            seq: 0,
            started: false,
            queue: VecDeque::new(),
            tried: HashSet::new(),
            cooldown: 0,
        }
    }

    fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
        self.orchestrator.sink().call(tool, args)
    }

    /// Reads the events since the last tick and queues what they ask for. The first tick
    /// only finds where the log is.
    fn watch(&mut self) -> Result<(), String> {
        loop {
            let said = self.call("board.changes", json!({ "after": self.seq }))?;
            let seen = said["seq"].as_i64().unwrap_or(self.seq);
            if self.started {
                for event in said["events"].as_array().cloned().unwrap_or_default() {
                    let data = &event["data"];
                    let project = data["project"].as_str().unwrap_or_default().to_owned();
                    match event["kind"].as_str() {
                        Some("deliverable.created") => self.queue.push_back(Work::Plan {
                            project,
                            slug: data["slug"].as_str().unwrap_or_default().to_owned(),
                        }),
                        Some("import.scanned") if !project.is_empty() => {
                            self.queue.push_back(Work::Group { project });
                        }
                        _ => {}
                    }
                }
            }
            self.seq = seen;
            if said["more"] != json!(true) {
                break;
            }
        }
        self.started = true;
        Ok(())
    }

    /// Queues the cards nobody has been asked to assign.
    fn queued(&mut self) -> Result<(), String> {
        let said = self.call("board.cards", json!({}))?;
        for card in said["cards"].as_array().cloned().unwrap_or_default() {
            let (Some(id), Some(project)) = (card["id"].as_i64(), card["project"].as_str()) else {
                continue;
            };
            let free = card["status"] == "queued" && card["assignee"].is_null();
            let work = Work::Assign {
                project: project.to_owned(),
                card: id,
            };
            if free && !self.tried.contains(&id) && !self.queue.contains(&work) {
                self.queue.push_back(work);
            }
        }
        Ok(())
    }

    fn plan(&self, project: &str, slug: &str, cancel: &Cancel) -> Result<String, String> {
        let said = self.call("board.deliverables", json!({ "project": project }))?;
        let found = said["deliverables"]
            .as_array()
            .and_then(|all| all.iter().find(|d| d["slug"] == slug))
            .ok_or_else(|| format!("deliverable {slug} is gone"))?;
        let request = PlanRequest {
            title: found["title"].as_str().unwrap_or(slug).to_owned(),
            description: found["description"].as_str().unwrap_or_default().to_owned(),
            criteria: found["criteria"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        };
        let id = self
            .orchestrator
            .plan(project, &request, cancel)
            .map_err(|e| e.to_string())?;
        Ok(format!("plan {id} of {slug} waits for approval"))
    }

    /// One tick: looks at the engine and runs at most one operation. Returns what it did.
    pub fn tick(&mut self, cancel: &Cancel) -> Option<Done> {
        // Whatever the setting, keep the log position, so that turning the orchestrator on
        // does not replay what happened while it was off.
        let enabled = self
            .orchestrator
            .settings()
            .map(|s| s.enabled)
            .unwrap_or(false);
        if self.watch().is_err() {
            return None;
        }
        if !enabled {
            self.queue.clear();
            return None;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return None;
        }
        if self.queued().is_err() {
            return None;
        }
        let work = self.queue.pop_front()?;
        let result = match &work {
            Work::Plan { project, slug } => self.plan(project, slug, cancel),
            Work::Group { project } => self
                .orchestrator
                .group_import(project, cancel)
                .map(|g| match g {
                    crate::Grouping::Orchestrated { changed, merged } => {
                        format!("grouped the import: {changed} changed, {merged} merged")
                    }
                    crate::Grouping::Fallback(why) => {
                        format!("the scanner's grouping stands: {why}")
                    }
                })
                .map_err(|e| e.to_string()),
            Work::Assign { project, card } => {
                let tried = self.orchestrator.assign(project, *card, cancel);
                match &tried {
                    // Not the card's fault: ask again later.
                    Err(Error::Unavailable(_) | Error::OverBudget(_) | Error::NotBuilt(_)) => {
                        self.cooldown = COOLDOWN;
                    }
                    _ => {
                        self.tried.insert(*card);
                    }
                }
                tried
                    .map(|a| {
                        if a.assigned {
                            format!("card {card} assigned")
                        } else {
                            format!("card {card} needs you to pick an agent")
                        }
                    })
                    .map_err(|e| e.to_string())
            }
        };
        Some(Done { work, result })
    }

    /// Ticks every `every` until `cancel`, calling `report` with what each tick did.
    pub fn run(&mut self, every: Duration, cancel: &Cancel, report: impl Fn(&Done)) {
        while !cancel.is_cancelled() {
            if let Some(done) = self.tick(cancel) {
                report(&done);
            }
            std::thread::sleep(every);
        }
    }
}
