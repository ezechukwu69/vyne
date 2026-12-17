//! The capability catalogue: which agents the orchestrator can send work to, what each is
//! good at (the user's `strengths` setting), which models it was seen on, whether a session
//! of it is live, and how its past cards ended (outcome stats). Built from what the engine
//! says (`board.sessions`, `board.cards`) and the backend's models, with no model call.

use std::collections::BTreeMap;

use board_core::AcpModel;
use serde_json::{Value, json};

/// How an agent's cards ended in one kind of node (plan, work or check).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub kind: String,
    pub completed: u32,
    pub failed: u32,
}

impl Outcome {
    /// Completed over finished, in percent, or `None` before anything finished.
    pub fn success_percent(&self) -> Option<u32> {
        let done = self.completed + self.failed;
        (done > 0).then(|| self.completed * 100 / done)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capability {
    /// The agent's kind, which cards are assigned to.
    pub agent: String,
    pub models: Vec<String>,
    /// Where its sessions run (`vyne_acp`, `vyne_terminal`, `external`).
    pub origins: Vec<String>,
    /// How many live sessions it has now.
    pub live: u32,
    /// What the user says it is good at.
    pub strengths: Vec<String>,
    pub outcomes: Vec<Outcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalogue {
    /// By agent name.
    pub entries: Vec<Capability>,
}

fn push_new(list: &mut Vec<String>, item: &str) {
    if !item.is_empty() && !list.iter().any(|have| have == item) {
        list.push(item.to_owned());
    }
}

impl Catalogue {
    /// `models` are the backend's, `sessions` the live ones as `board.sessions` lists them,
    /// `cards` as `board.cards` lists them.
    pub fn build(
        models: &[AcpModel],
        sessions: &[Value],
        cards: &[Value],
        strengths: &BTreeMap<String, Vec<String>>,
    ) -> Self {
        fn entry<'a>(by: &'a mut BTreeMap<String, Capability>, agent: &str) -> &'a mut Capability {
            by.entry(agent.to_owned()).or_insert_with(|| Capability {
                agent: agent.to_owned(),
                ..Capability::default()
            })
        }
        let mut by: BTreeMap<String, Capability> = BTreeMap::new();
        for model in models {
            let found = entry(&mut by, &model.agent);
            push_new(&mut found.models, &model.model);
            push_new(&mut found.origins, "vyne_acp");
        }
        for session in sessions {
            let Some(agent) = session["agent"].as_str() else {
                continue;
            };
            if agent == board_core::ORCHESTRATOR_AGENT {
                continue;
            }
            let found = entry(&mut by, agent);
            found.live += 1;
            if let Some(model) = session["model"].as_str() {
                push_new(&mut found.models, model);
            }
            if let Some(origin) = session["origin"].as_str() {
                push_new(&mut found.origins, origin);
            }
        }
        for (agent, tags) in strengths {
            let found = entry(&mut by, agent);
            for tag in tags {
                push_new(&mut found.strengths, tag);
            }
        }
        for card in cards {
            let (Some(agent), Some(kind), Some(status)) = (
                card["assignee"].as_str(),
                card["kind"].as_str(),
                card["status"].as_str(),
            ) else {
                continue;
            };
            if !matches!(status, "completed" | "failed") {
                continue;
            }
            let found = entry(&mut by, agent);
            let at = match found.outcomes.iter().position(|o| o.kind == kind) {
                Some(at) => at,
                None => {
                    found.outcomes.push(Outcome {
                        kind: kind.to_owned(),
                        ..Outcome::default()
                    });
                    found.outcomes.len() - 1
                }
            };
            if status == "completed" {
                found.outcomes[at].completed += 1;
            } else {
                found.outcomes[at].failed += 1;
            }
        }
        for found in by.values_mut() {
            found.outcomes.sort_by(|a, b| a.kind.cmp(&b.kind));
        }
        Self {
            entries: by.into_values().collect(),
        }
    }

    pub fn agent(&self, name: &str) -> Option<&Capability> {
        self.entries.iter().find(|entry| entry.agent == name)
    }

    /// For prompts and the Agents screen.
    pub fn to_json(&self) -> Value {
        Value::Array(
            self.entries
                .iter()
                .map(|e| {
                    json!({
                        "agent": e.agent,
                        "models": e.models,
                        "origins": e.origins,
                        "live_sessions": e.live,
                        "strengths": e.strengths,
                        "outcomes": e.outcomes.iter().map(|o| json!({
                            "kind": o.kind,
                            "completed": o.completed,
                            "failed": o.failed,
                            "success_percent": o.success_percent(),
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(agent: &str, model: &str) -> AcpModel {
        AcpModel {
            agent: agent.to_owned(),
            model: model.to_owned(),
        }
    }

    #[test]
    fn the_catalogue_joins_models_live_sessions_strengths_and_outcomes() {
        let sessions = [
            json!({ "agent": "claude-code", "origin": "external", "model": "m1" }),
            json!({ "agent": "claude-code", "origin": "vyne_terminal", "model": "m1" }),
            json!({ "agent": "codex", "origin": "external", "model": null }),
            json!({ "agent": "orchestrator", "origin": "vyne_acp" }),
        ];
        let cards = [
            json!({ "assignee": "claude-code", "kind": "work", "status": "completed" }),
            json!({ "assignee": "claude-code", "kind": "work", "status": "completed" }),
            json!({ "assignee": "claude-code", "kind": "work", "status": "failed" }),
            json!({ "assignee": "claude-code", "kind": "check", "status": "completed" }),
            json!({ "assignee": "claude-code", "kind": "work", "status": "claimed" }),
            json!({ "assignee": "gone", "kind": "work", "status": "failed" }),
            json!({ "assignee": null, "kind": "work", "status": "completed" }),
        ];
        let strengths = BTreeMap::from([(
            "codex".to_owned(),
            vec!["tests".to_owned(), "tests".to_owned()],
        )]);
        let found = Catalogue::build(
            &[
                model("main", "mA"),
                model("main", "mB"),
                model("main", "mA"),
            ],
            &sessions,
            &cards,
            &strengths,
        );
        let names: Vec<&str> = found.entries.iter().map(|e| e.agent.as_str()).collect();
        assert_eq!(
            names,
            ["claude-code", "codex", "gone", "main"],
            "the orchestrator is not a target"
        );

        let claude = found.agent("claude-code").unwrap();
        assert_eq!(claude.live, 2);
        assert_eq!(claude.models, ["m1"]);
        assert_eq!(claude.origins, ["external", "vyne_terminal"]);
        assert_eq!(
            claude.outcomes,
            [
                Outcome {
                    kind: "check".into(),
                    completed: 1,
                    failed: 0
                },
                Outcome {
                    kind: "work".into(),
                    completed: 2,
                    failed: 1
                },
            ]
        );
        assert_eq!(claude.outcomes[1].success_percent(), Some(66));

        let codex = found.agent("codex").unwrap();
        assert_eq!(
            (codex.live, codex.strengths.clone()),
            (1, vec!["tests".to_owned()])
        );
        assert!(codex.outcomes.is_empty());
        assert_eq!(found.agent("gone").unwrap().live, 0);
        let main = found.agent("main").unwrap();
        assert_eq!(
            (main.models.clone(), main.origins.clone()),
            (
                vec!["mA".to_owned(), "mB".to_owned()],
                vec!["vyne_acp".to_owned()]
            )
        );
        assert_eq!(found.to_json()[0]["outcomes"][1]["success_percent"], 66);
    }

    #[test]
    fn an_empty_world_gives_an_empty_catalogue() {
        let found = Catalogue::build(&[], &[], &[], &BTreeMap::new());
        assert!(found.entries.is_empty());
        assert_eq!(found.to_json(), json!([]));
        assert_eq!(Outcome::default().success_percent(), None);
    }
}
