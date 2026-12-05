//! The window's side of the engine's socket: what is asked and what comes back. The
//! window only asks (`board.` commands and reads); whatever changes is changed by
//! `board-sync` in the engine.
//!
//! It keeps no connection: each batch of questions connects, which costs a handshake on
//! a local socket and means an engine that restarted is found again at the next poll.

use std::path::{Path, PathBuf};

use board_core::CardId;
use board_integrations::{Adapter, Scope, claude_code::ClaudeCode, others};
use board_ipc::Client;
use serde_json::{Value, json};

use crate::model::{Detail, Snapshot, parse_knowledge};
use crate::views::{
    CandidateView, Coverage, DeliverableView, PlanView, RuleView, parse_candidates, parse_coverage,
    parse_deliverables, parse_plans, parse_preview, parse_rules,
};
use board_core::Knowledge;
use board_core::Rule;

/// Where the engine listens.
#[derive(Clone, Debug)]
pub struct Link(pub PathBuf);

impl Link {
    pub fn client(&self) -> Result<Client, String> {
        Client::connect(&self.0).map_err(|error| match error {
            board_ipc::Error::Io(_) => format!(
                "the engine is not running at {}: start it with `vyne server`",
                self.0.display()
            ),
            other => other.to_string(),
        })
    }

    pub fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
        self.client()?.call(tool, args).map_err(|e| e.to_string())
    }
}

/// What one poll found.
#[derive(Debug, Default)]
pub struct Polled {
    /// The last event the poll saw: the next poll asks after it.
    pub seq: i64,
    pub snapshot: Option<Snapshot>,
    pub detail: Option<(CardId, Detail)>,
    pub needs_you: u32,
}

/// Asks what changed since event `after`, and fetches the board again if something did,
/// or every `refresh`th poll (the sessions' ages move without any event).
pub fn poll(
    link: &Link,
    after: i64,
    first: bool,
    refresh: bool,
    card: Option<CardId>,
    project: Option<&board_core::ProjectId>,
) -> Result<Polled, String> {
    let mut client = link.client()?;
    let call = |client: &mut Client, tool: &str, args: Value| {
        client.call(tool, args).map_err(|e| e.to_string())
    };
    let seq = call(&mut client, "board.changes", json!({ "after": after }))?["seq"]
        .as_i64()
        .unwrap_or(after);
    let status = client.status().map_err(|e| e.to_string())?;
    let all = first || refresh || seq != after;
    let mut polled = Polled {
        seq,
        needs_you: status.needs_you,
        ..Polled::default()
    };
    if all {
        let cards = call(&mut client, "board.cards", json!({}))?;
        let sessions = call(&mut client, "board.sessions", json!({}))?;
        let projects = call(&mut client, "board.projects", json!({}))?;
        let remotes = call(&mut client, "board.remotes", json!({}))?;
        let settings = call(&mut client, "board.settings", json!({}))?;
        let mut snapshot = Snapshot::parse(&cards, &sessions, &projects, &remotes, &settings)?;
        snapshot.paused = status.paused;
        snapshot.orchestrator = client
            .call("board.orchestrator_settings", json!({}))
            .ok()
            .and_then(|said| serde_json::from_value(said).ok())
            .unwrap_or_default();
        snapshot.import = client
            .call("board.import_settings", json!({ "project": project }))
            .ok()
            .and_then(|said| serde_json::from_value(said).ok())
            .unwrap_or_default();
        polled.snapshot = Some(snapshot);
        if let Some(id) = card {
            polled.detail = detail(&mut client, id).ok().map(|d| (id, d));
        }
    }
    Ok(polled)
}

pub fn detail(client: &mut Client, card: CardId) -> Result<Detail, String> {
    let said = client
        .call("board.card", json!({ "card_id": card }))
        .map_err(|e| e.to_string())?;
    Detail::parse(&said)
}

pub fn card_detail(link: &Link, card: CardId) -> Result<Detail, String> {
    detail(&mut link.client()?, card)
}

pub fn knowledge(link: &Link, project: &str, query: &str) -> Result<Vec<Knowledge>, String> {
    let said = link.call(
        "board.knowledge",
        json!({ "project": project, "query": query, "limit": 100 }),
    )?;
    parse_knowledge(&said)
}

/// Writes the project's knowledge to a file in its `.vyne` folder; the words say where.
pub fn export_knowledge(link: &Link, project: &str, format: &str) -> Result<String, String> {
    let said = link.call(
        "board.knowledge_export",
        json!({ "project": project, "format": format }),
    )?;
    let count = said["count"].as_u64().unwrap_or(0);
    match said["path"].as_str() {
        Some(path) => Ok(format!("{count} entries exported to {path}")),
        None => Err("this project has no folder to write to".to_owned()),
    }
}

/// The DirectApi key's place is the OS keychain: these are the only ways the window touches it.
pub fn set_key(key: &str) -> Result<(), String> {
    use board_orchestrator::KeyStore;
    board_orchestrator::KeychainKeys
        .set(key)
        .map_err(|e| e.to_string())
}

pub fn clear_key() -> Result<(), String> {
    use board_orchestrator::KeyStore;
    board_orchestrator::KeychainKeys
        .clear()
        .map_err(|e| e.to_string())
}

pub fn key_set() -> bool {
    use board_orchestrator::KeyStore;
    board_orchestrator::KeychainKeys.get().is_some()
}

pub fn rules(link: &Link, project: &str) -> Result<Vec<RuleView>, String> {
    parse_rules(&link.call("board.rules", json!({ "project": project }))?)
}

pub fn coverage(link: &Link, project: &str) -> Result<Coverage, String> {
    Ok(parse_coverage(&link.call(
        "board.rule_coverage",
        json!({ "project": project }),
    )?))
}

pub fn preview(link: &Link, args: Value) -> Result<Vec<String>, String> {
    Ok(parse_preview(&link.call("board.rule_preview", args)?))
}

/// The rule the engine drafts of a card.
pub fn draft(link: &Link, card: CardId) -> Result<Rule, String> {
    let said = link.call("board.rule_draft", json!({ "card_id": card }))?;
    serde_json::from_value(said["rule"].clone()).map_err(|e| format!("rule: {e}"))
}

/// What the Deliverables screen shows: its three tabs' data and the last scan's state.
#[derive(Clone, Debug, Default)]
pub struct Work {
    pub deliverables: Vec<DeliverableView>,
    pub plans: Vec<PlanView>,
    pub candidates: Vec<CandidateView>,
    pub scan: String,
}

pub fn work(link: &Link, project: &str) -> Result<Work, String> {
    let mut client = link.client()?;
    let mut ask = |tool: &str, args: Value| client.call(tool, args).map_err(|e| e.to_string());
    let arg = json!({ "project": project });
    let deliverables = parse_deliverables(&ask("board.deliverables", arg.clone())?)?;
    let plans = parse_plans(&ask("board.plans", arg.clone())?)?;
    let mut candidates = parse_candidates(&ask(
        "board.import_candidates",
        json!({ "project": project, "state": "pending" }),
    )?);
    candidates.sort_by(|a, b| a.group.cmp(&b.group));
    let status = ask("board.import_status", arg)?;
    let scan = status["state"].as_str().unwrap_or("idle").to_owned();
    Ok(Work {
        deliverables,
        plans,
        candidates,
        scan,
    })
}

/// Writes the project's rules to `path` as JSON, for another project or a teammate.
pub fn export_rules(link: &Link, project: &str, path: &Path) -> Result<String, String> {
    let said = link.call("board.rules_export", json!({ "project": project }))?;
    let text = serde_json::to_string_pretty(&said).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    let n = said["rules"].as_array().map_or(0, Vec::len);
    Ok(format!("{n} rules written to {}", path.display()))
}

/// Reads rules from `path` (`{ "rules": [...] }` or a list) and adds them, active.
pub fn import_rules(link: &Link, project: &str, path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let said: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let rules = if said.is_array() {
        said
    } else {
        said["rules"].clone()
    };
    let n = rules.as_array().map_or(0, Vec::len);
    link.call(
        "board.rules_import",
        json!({ "project": project, "rules": rules }),
    )?;
    Ok(format!("{n} rules read from {}", path.display()))
}

/// A tool of the agents that the board may be detected with, as the Agents screen shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub slug: &'static str,
    pub name: &'static str,
    /// What was found on this machine, in words; empty if nothing.
    pub found: Vec<String>,
    pub installed: String,
}

/// Every adapter, for a home, a project and a `vyne`.
pub fn adapters(home: &Path, project: &Path, vyne: &Path) -> Vec<(&'static str, Box<dyn Adapter>)> {
    let mut all: Vec<(&'static str, Box<dyn Adapter>)> = vec![(
        "claude-code",
        Box::new(ClaudeCode {
            home: home.to_owned(),
            project: project.to_owned(),
            vyne: vyne.to_owned(),
            server: Default::default(),
        }),
    )];
    for tool in others::all(home, project, vyne) {
        all.push((tool.kind.slug(), Box::new(tool)));
    }
    all
}

pub fn agent_rows(adapters: &[(&'static str, Box<dyn Adapter>)]) -> Vec<AgentRow> {
    adapters
        .iter()
        .map(|(slug, adapter)| AgentRow {
            slug,
            name: adapter.name(),
            found: adapter.detect().found,
            installed: match adapter.status(Scope::User) {
                Ok(board_integrations::Status::Installed) => "connected".to_owned(),
                Ok(board_integrations::Status::NotInstalled) => "not connected".to_owned(),
                Ok(board_integrations::Status::Stale(why)) => {
                    format!("needs repair: {}", why.join(", "))
                }
                Err(error) => format!("unreadable: {error}"),
            },
        })
        .collect()
}

/// The diff that connecting (or disconnecting) `slug` would write, without writing it.
pub fn diff(
    adapters: &[(&'static str, Box<dyn Adapter>)],
    slug: &str,
    install: bool,
) -> Result<String, String> {
    let (_, adapter) = adapters
        .iter()
        .find(|(have, _)| *have == slug)
        .ok_or_else(|| format!("no agent {slug}"))?;
    let changes = adapter
        .config_diff(Scope::User, install)
        .map_err(|e| e.to_string())?;
    let text: String = changes
        .iter()
        .filter(|change| !change.is_noop())
        .map(board_integrations::Change::diff)
        .collect();
    Ok(text)
}

/// Writes what `diff` showed.
pub fn apply(
    adapters: &[(&'static str, Box<dyn Adapter>)],
    slug: &str,
    install: bool,
) -> Result<(), String> {
    let (_, adapter) = adapters
        .iter()
        .find(|(have, _)| *have == slug)
        .ok_or_else(|| format!("no agent {slug}"))?;
    let result = if install {
        adapter.install(Scope::User)
    } else {
        adapter.uninstall(Scope::User)
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Runs this `vyne` with `args` and returns what it said: how the window repairs the
/// launcher entries and rotates the HTTP token, which are subcommands of the one binary.
pub fn run_vyne(args: &[&str]) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::process::Command::new(exe)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if out.status.success() {
        Ok(said)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_core::ProjectInfo;
    use std::sync::Arc;

    #[test]
    fn a_poll_sees_new_cards_and_asks_only_after_what_it_has_seen() {
        let dir = std::env::temp_dir().join(format!("board-ui-poll-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("b.sock");
        let engine = board_sync::Engine::new(
            board_store::Store::in_memory().unwrap(),
            Some(Arc::new(Registry)),
            Arc::new(|| 1_000),
            board_sync::Timing::default(),
        );
        let _listening = board_ipc::listen_with(&socket, Arc::new(engine)).unwrap();
        let link = Link(socket);
        let first = poll(&link, 0, true, false, None, None).unwrap();
        assert!(first.snapshot.as_ref().unwrap().cards.is_empty());
        assert_eq!(first.snapshot.unwrap().projects.len(), 1);
        // Nothing changed: nothing is fetched.
        let quiet = poll(&link, first.seq, false, false, None, None).unwrap();
        assert!(quiet.snapshot.is_none());
        link.call(
            "board.add_card",
            json!({ "project": "/p", "stage": "build", "title": "t" }),
        )
        .unwrap();
        let after = poll(&link, first.seq, false, false, None, None).unwrap();
        assert!(after.seq > first.seq);
        assert_eq!(after.snapshot.unwrap().cards.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    struct Registry;

    impl board_core::ProjectRegistry for Registry {
        fn projects(&self) -> Vec<ProjectInfo> {
            vec![ProjectInfo {
                id: board_core::ProjectId("/p".into()),
                name: "p".into(),
                root: "/p".into(),
            }]
        }
        fn project_for_path(&self, _: &Path) -> Option<ProjectInfo> {
            None
        }
        fn add_project(&self, _: &Path) -> Result<ProjectInfo, String> {
            Err("no".into())
        }
        fn remove_project(&self, _: &board_core::ProjectId) -> Result<(), String> {
            Err("no".into())
        }
    }

    #[test]
    fn connecting_an_agent_shows_its_diff_then_writes_it_and_disconnecting_undoes_it() {
        let home = std::env::temp_dir().join(format!("board-ui-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let all = adapters(&home, &home, Path::new("/bin/vyne"));
        let before = agent_rows(&all);
        let claude = before.iter().find(|row| row.slug == "claude-code").unwrap();
        assert_eq!(claude.installed, "not connected");
        let shown = diff(&all, "claude-code", true).unwrap();
        assert!(shown.contains("vyne-board"), "{shown}");
        assert!(!home.join(".claude.json").exists(), "a diff writes nothing");
        apply(&all, "claude-code", true).unwrap();
        assert!(home.join(".claude.json").exists());
        let now = agent_rows(&all);
        assert_eq!(
            now.iter()
                .find(|r| r.slug == "claude-code")
                .unwrap()
                .installed,
            "connected"
        );
        apply(&all, "claude-code", false).unwrap();
        assert_eq!(
            agent_rows(&all)
                .iter()
                .find(|r| r.slug == "claude-code")
                .unwrap()
                .installed,
            "not connected"
        );
        assert!(diff(&all, "nope", true).is_err());
        std::fs::remove_dir_all(home).unwrap();
    }
}
