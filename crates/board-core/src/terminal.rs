//! `TerminalLauncher`: how the board starts an agent in a Vyne terminal, jumps to that
//! terminal and asks whether it still runs. Vyne implements it over its terminals (M22);
//! the sync engine never calls it on its own, only a user's action in Vyne's UI does.
//! See docs/vyne-integration.md.

use std::path::PathBuf;

/// The variable that tells `vyne mcp` it runs in a Vyne terminal, and which tab: its
/// sessions are then of origin `VyneTerminal`.
pub const TAB_ENV: &str = "VYNE_BOARD_TERMINAL";

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub title: String,
}

impl TerminalRequest {
    /// An agent's command line, for the terminal tab `tab`: its session is tagged with the
    /// tab through [`TAB_ENV`], which `vyne mcp` (the agent's MCP server, installed by
    /// `vyne integrations`) reads.
    pub fn agent(program: &str, args: &[&str], cwd: PathBuf, tab: &str, title: &str) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            cwd,
            env: vec![(TAB_ENV.to_owned(), tab.to_owned())],
            title: title.to_owned(),
        }
    }
}

/// A terminal tab that Vyne opened.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TerminalHandle(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalStatus {
    Running,
    /// Ended, with its exit code if it had one.
    Exited(Option<i32>),
    /// The tab is not known: closed, or from an earlier run of Vyne.
    Gone,
}

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("Vyne could not open the terminal: {0}")]
    Launch(String),
    #[error("no such terminal: {0}")]
    Unknown(String),
}

pub trait TerminalLauncher: Send + Sync {
    /// Open a terminal running the request, returning its tab.
    fn launch(&self, request: &TerminalRequest) -> Result<TerminalHandle, TerminalError>;
    /// Bring the terminal's window and tab to the front.
    fn focus(&self, handle: &TerminalHandle) -> Result<(), TerminalError>;
    /// Whether the terminal is still running, and its exit status if it ended.
    fn status(&self, handle: &TerminalHandle) -> TerminalStatus;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_request_carries_its_tab() {
        let r = TerminalRequest::agent("codex", &["--full-auto"], "/p".into(), "tab-3", "Codex");
        assert_eq!(r.env, [(TAB_ENV.to_owned(), "tab-3".to_owned())]);
        assert_eq!(r.args, ["--full-auto"]);
    }
}
