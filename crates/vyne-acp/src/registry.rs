//! The agents that are running, by number, for the editor's helpers, and the agents Vyne
//! knows how to start.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::agent::{Agent, Config};

static AGENTS: Mutex<Vec<(u64, Arc<Agent>)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn add(agent: Agent) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    AGENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((id, Arc::new(agent)));
    id
}

pub fn get(id: u64) -> Option<Arc<Agent>> {
    AGENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|a| a.0 == id)
        .map(|a| Arc::clone(&a.1))
}

/// Takes the agent out; it is stopped when the last holder lets go.
pub fn remove(id: u64) -> Option<Arc<Agent>> {
    let mut all = AGENTS.lock().unwrap_or_else(PoisonError::into_inner);
    let at = all.iter().position(|a| a.0 == id)?;
    Some(all.remove(at).1)
}

pub fn all() -> Vec<(u64, Arc<Agent>)> {
    AGENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The agents Vyne starts with, as the ACP registry (2026-12-02) says to run them: those
/// run through `npx` need Node, and OpenCode its own `opencode`. The version 2 request is on in each (decided
/// 2026-12-02): an agent that does not speak 2 answers 1 and is served as v1.
pub fn defaults() -> Vec<Config> {
    let npx = |name: &str, package: &str, more: &[&str]| Config {
        name: name.to_owned(),
        command: "npx".to_owned(),
        args: ["-y", package]
            .into_iter()
            .chain(more.iter().copied())
            .map(str::to_owned)
            .collect(),
        env: Vec::new(),
        v2: true,
    };
    vec![
        npx(
            "Claude",
            "@agentclientprotocol/claude-agent-acp@0.114.0",
            &[],
        ),
        npx("Codex", "@agentclientprotocol/codex-acp@2.13.0", &[]),
        npx("Gemini CLI", "@google/gemini-cli@0.72.0", &["--acp"]),
        // Speaks version 1 only (checked 2026-12-03 against 1.19.6), so it answers 1.
        Config {
            name: "OpenCode".to_owned(),
            command: "opencode".to_owned(),
            args: vec!["acp".to_owned()],
            env: Vec::new(),
            v2: true,
        },
    ]
}

/// Whether a program of this name is where the shell would find it.
pub fn on_path(command: &str) -> bool {
    if command.contains('/') {
        return std::path::Path::new(command).is_file();
    }
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(command).is_file()))
}
