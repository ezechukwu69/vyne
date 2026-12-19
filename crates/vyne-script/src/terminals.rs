//! Agents in Vyne terminals (M46): `board_core::TerminalLauncher` over the M22 terminals.
//!
//! A terminal is a buffer that the editor's script thread starts a process in, so the
//! launcher cannot start one from another thread. `launch` queues the request; the script
//! thread takes the queue (`agent-terminal-take!`) when the user's command runs, and starts
//! each as `start-terminal!` of `env VYNE_BOARD_TERMINAL=<tab> <program> <args>`. `vyne mcp`
//! inside it reads that variable, so the agent's board session is of origin `vyne_terminal`.
//!
//! The tab is kept on the board session: `vyne mcp` reads the variable and `sync_start` stores
//! it. See `docs/features/agent.md`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use board_core::{
    TAB_ENV, TerminalError, TerminalHandle, TerminalLauncher, TerminalRequest, TerminalStatus,
};

#[derive(Default)]
struct Tabs {
    /// Launches the script thread has not started yet: tab, directory, command.
    pending: Vec<(String, String, Vec<String>)>,
    known: BTreeMap<String, TerminalStatus>,
    /// A tab asked for from outside the editor (the Board window), shown by the next
    /// `agent-terminal-jump`.
    jump: Option<String>,
    /// Text to type into an agent's terminal, from the Board's wake-up: tab, text.
    wakes: Vec<(String, String)>,
    /// The host each remote agent's tab runs on.
    hosts: BTreeMap<String, String>,
    made: u64,
}

static TABS: Mutex<Tabs> = Mutex::new(Tabs {
    pending: Vec::new(),
    known: BTreeMap::new(),
    jump: None,
    wakes: Vec::new(),
    hosts: BTreeMap::new(),
    made: 0,
});

fn tabs() -> std::sync::MutexGuard<'static, Tabs> {
    TABS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Vyne's launcher: the terminals of the editor in this process.
pub struct VyneTerminals;

impl TerminalLauncher for VyneTerminals {
    fn launch(&self, request: &TerminalRequest) -> Result<TerminalHandle, TerminalError> {
        if request.program.is_empty() {
            return Err(TerminalError::Launch(
                "there is no program to run".to_owned(),
            ));
        }
        if !request.cwd.is_absolute() {
            let cwd = request.cwd.display();
            return Err(TerminalError::Launch(format!("{cwd} is not a full path")));
        }
        let mut held = tabs();
        held.made += 1;
        // The tab the request names, which `vyne mcp` will report; else one made here.
        let tab = request
            .env
            .iter()
            .find(|(name, _)| name == TAB_ENV)
            .map_or_else(
                || format!("*{} {}*", request.title, held.made),
                |(_, tab)| tab.clone(),
            );
        if held.known.get(&tab) == Some(&TerminalStatus::Running) {
            return Err(TerminalError::Launch(format!("{tab} is still running")));
        }
        let mut command = vec!["env".to_owned()];
        command.extend(
            request
                .env
                .iter()
                .map(|(name, value)| format!("{name}={value}")),
        );
        command.push(request.program.clone());
        command.extend(request.args.iter().cloned());
        let cwd = request.cwd.display().to_string();
        held.pending.push((tab.clone(), cwd.clone(), command));
        held.known.insert(tab.clone(), TerminalStatus::Running);
        drop(held);
        Ok(TerminalHandle(tab))
    }

    /// Asks for the tab to be shown: the script thread does it at `agent-terminal-jump`.
    fn focus(&self, handle: &TerminalHandle) -> Result<(), TerminalError> {
        let mut held = tabs();
        if !held.known.contains_key(&handle.0) {
            return Err(TerminalError::Unknown(handle.0.clone()));
        }
        held.jump = Some(handle.0.clone());
        Ok(())
    }

    fn status(&self, handle: &TerminalHandle) -> TerminalStatus {
        tabs()
            .known
            .get(&handle.0)
            .copied()
            .unwrap_or(TerminalStatus::Gone)
    }
}

/// Asks the editor in this process to show a terminal tab (the next `agent-terminal-jump`).
pub fn request_jump(tab: &str) {
    tabs().jump = Some(tab.to_owned());
}

/// Queues text to type into an agent's terminal, for the next `agent-terminal-wake`.
pub fn queue_wake(tab: &str, text: &str) {
    tabs().wakes.push((tab.to_owned(), text.to_owned()));
}

/// What says which board card each agent works on, as rows of the folder, the terminal's tab
/// and the card's label (`#12 title`). The server that hosts the board's engine sets it.
type CardLookup = Box<dyn Fn() -> Vec<[String; 3]> + Send + Sync>;
static CARDS: std::sync::OnceLock<CardLookup> = std::sync::OnceLock::new();

/// Sets what `agent_cards` asks. Only the first is kept.
pub fn set_card_lookup(lookup: impl Fn() -> Vec<[String; 3]> + Send + Sync + 'static) {
    let _ = CARDS.set(Box::new(lookup));
}

/// The cards the agents hold, as rows of the folder, the tab and the label; none where no
/// board is hosted. It asks the engine, so a task calls it.
pub(crate) fn agent_cards() -> Vec<Vec<String>> {
    CARDS
        .get()
        .map(|lookup| lookup().into_iter().map(Vec::from).collect())
        .unwrap_or_default()
}

/// What lists the board's agent runs (M55), as rows of the run's label, its directory and
/// its state, live ones first. The server that hosts the board's engine sets it.
type RunLookup = Box<dyn Fn() -> Vec<[String; 3]> + Send + Sync>;
static RUNS: std::sync::OnceLock<RunLookup> = std::sync::OnceLock::new();

/// Sets what `agent_runs` asks. Only the first is kept.
pub fn set_run_lookup(lookup: impl Fn() -> Vec<[String; 3]> + Send + Sync + 'static) {
    let _ = RUNS.set(Box::new(lookup));
}

/// The board's agent runs, as rows of the label, the directory and the state; none where no
/// board is hosted. It asks the engine, so a task calls it.
pub(crate) fn agent_runs() -> Vec<Vec<String>> {
    RUNS.get()
        .map(|lookup| lookup().into_iter().map(Vec::from).collect())
        .unwrap_or_default()
}

/// The agent terminals not known to have ended.
pub fn running_agent_tabs() -> Vec<String> {
    tabs()
        .known
        .iter()
        .filter(|(_, status)| matches!(status, TerminalStatus::Running))
        .map(|(tab, _)| tab.clone())
        .collect()
}

/// What `queue_wake` queued, as rows of the tab and the text, and forgets it.
pub(crate) fn agent_terminal_wakes_take() -> Vec<Vec<String>> {
    let taken = std::mem::take(&mut tabs().wakes);
    taken
        .iter()
        .map(|(tab, text)| row([tab.as_str(), text.as_str()]))
        .collect()
}

fn row<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_owned()).collect()
}

/// Queues an agent's command line for a terminal, from outside the editor (the Board's
/// "start agent"); `agent-terminal-start-queued` starts it. Returns the tab's name.
pub fn queue_agent_terminal(
    title: String,
    program: String,
    args: Vec<String>,
    directory: String,
) -> Result<String, String> {
    agent_terminal_launch(title, program, args, directory)
}

/// Queues an agent's command line for a terminal on another machine, in a folder there, as
/// `agent-terminal-launch-on!` does; the server's "start agent" from the Board. Returns the
/// tab's name.
pub fn queue_agent_terminal_on(
    title: String,
    program: String,
    args: Vec<String>,
    directory: String,
    host: String,
) -> Result<String, String> {
    agent_terminal_launch_on(title, program, args, directory, host)
}

/// Queues an agent's command line for a terminal. Returns the tab's name.
pub(crate) fn agent_terminal_launch(
    title: String,
    program: String,
    args: Vec<String>,
    directory: String,
) -> Result<String, String> {
    let mut args = args;
    // Codex's shared daemon runs hooks and MCP servers with its own environment, not this
    // terminal's, so the Board would not know the tab. shortcut: an old Codex without the
    // flag does not start; ask its version if that is ever met.
    if program == "codex" {
        args.insert(0, "--no-daemon".to_owned());
    }
    agent_terminal_launch_with(title, |_| (program, args, directory))
}

/// As `agent_terminal_launch`, with the command made once the tab's name is known.
fn agent_terminal_launch_with(
    title: String,
    command: impl FnOnce(&str) -> (String, Vec<String>, String),
) -> Result<String, String> {
    let tab = {
        let held = tabs();
        let mut n = held.made + 1;
        let mut tab = format!("*{title}*");
        while held.known.contains_key(&tab) {
            n += 1;
            tab = format!("*{title}<{n}>*");
        }
        tab
    };
    let (program, args, directory) = command(&tab);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let request = TerminalRequest::agent(&program, &refs, PathBuf::from(directory), &tab, &title);
    VyneTerminals
        .launch(&request)
        .map(|handle| handle.0)
        .map_err(|e| e.to_string())
}

/// Queues an agent's command line for a terminal on another machine: `ssh -t host` (or
/// `tailscale ssh`) runs it in the folder there. Returns the tab's name.
pub(crate) fn agent_terminal_launch_on(
    title: String,
    program: String,
    args: Vec<String>,
    directory: String,
    host: String,
) -> Result<String, String> {
    let Some(remote) = vyne_acp::remote::Remote::parse(&host)? else {
        return agent_terminal_launch(title, program, args, directory);
    };
    // In tmux there when it is installed: the agent outlives a dropped connection, and the
    // same agent started again in the same folder attaches to it.
    let session = vyne_acp::remote::session_name(&program, &directory);
    let here = std::env::var_os("HOME").map_or_else(std::env::temp_dir, PathBuf::from);
    // The agent's tools there report this tab, as `vyne mcp` does here.
    let tab = agent_terminal_launch_with(format!("{title} @ {}", remote.host), |tab| {
        let there = remote_words(tab, &program, &args);
        let script = vyne_acp::remote::in_tmux_or_folder(&directory, "env", &there, &session);
        // A terminal can ask for a password, so no BatchMode.
        let mut argv = remote.argv(true, false, &["-o", "ControlMaster=no"], &script);
        let program = argv.remove(0);
        (program, argv, here.display().to_string())
    })?;
    tabs().hosts.insert(tab.clone(), remote.host.clone());
    Ok(tab)
}

/// What `env` is given on the other machine: the tab, the variable OpenCode has its tools in
/// (its first argument, as it takes none for them), then the program and its arguments.
fn remote_words(tab: &str, program: &str, args: &[String]) -> Vec<String> {
    let vars = usize::from(
        args.first()
            .is_some_and(|arg| arg.starts_with("OPENCODE_CONFIG_CONTENT=")),
    );
    let mut words = vec![format!("{TAB_ENV}={tab}")];
    words.extend_from_slice(&args[..vars]);
    words.push(program.to_owned());
    words.extend_from_slice(&args[vars..]);
    words
}

/// What waits to be started, as rows of the tab, the directory and the command, and forgets it.
pub(crate) fn agent_terminal_take() -> Vec<Vec<String>> {
    let taken = std::mem::take(&mut tabs().pending);
    taken
        .into_iter()
        .map(|(tab, cwd, command)| {
            let mut cells = row([tab.as_str(), cwd.as_str()]);
            cells.extend(command);
            cells
        })
        .collect()
}

/// The terminals started for agents: the tab, the state (running, exited or gone) and the
/// host it runs on ("" for this machine). The directory is not kept here.
pub(crate) fn agent_terminals() -> Vec<Vec<String>> {
    let held = tabs();
    held.known
        .iter()
        .map(|(tab, status)| {
            let state = match status {
                TerminalStatus::Running => "running",
                TerminalStatus::Exited(_) => "exited",
                TerminalStatus::Gone => "gone",
            };
            let host = held.hosts.get(tab).map_or("", String::as_str);
            row([tab.as_str(), state, host])
        })
        .collect()
}

/// Says that an agent's terminal ended (`exited`) or is no longer open (`gone`).
pub(crate) fn agent_terminal_ended(tab: String, gone: bool) {
    let status = if gone {
        TerminalStatus::Gone
    } else {
        TerminalStatus::Exited(None)
    };
    if let Some(known) = tabs().known.get_mut(&tab) {
        *known = status;
    }
}

/// The tab a jump was asked for from outside, once.
pub(crate) fn agent_terminal_jump_asked() -> Vec<String> {
    tabs().jump.take().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_is_queued_as_an_env_command_and_the_tab_is_found_again() {
        let dir = std::env::temp_dir().join(format!("vyne-term-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cwd = dir.display().to_string();
        let tab = agent_terminal_launch(
            "Claude test".to_owned(),
            "claude".to_owned(),
            vec!["--resume".to_owned()],
            cwd.clone(),
        )
        .unwrap();
        assert_eq!(tab, "*Claude test*");
        let taken = agent_terminal_take();
        let ours = taken.iter().find(|r| r[0] == tab).unwrap();
        assert_eq!(
            ours[2..],
            [
                "env",
                "VYNE_BOARD_TERMINAL=*Claude test*",
                "claude",
                "--resume"
            ]
        );
        let handle = TerminalHandle(tab.clone());
        assert_eq!(VyneTerminals.status(&handle), TerminalStatus::Running);
        agent_terminal_ended(tab.clone(), false);
        assert_eq!(VyneTerminals.status(&handle), TerminalStatus::Exited(None));
        let codex = agent_terminal_launch(
            "Codex test".to_owned(),
            "codex".to_owned(),
            vec!["go".to_owned()],
            cwd.clone(),
        )
        .unwrap();
        let taken = agent_terminal_take();
        let ours = taken.iter().find(|r| r[0] == codex).unwrap();
        assert_eq!(ours[4..], ["codex", "--no-daemon", "go"]);
        // On another machine: OpenCode's tools are a variable, before its name.
        let args = ["OPENCODE_CONFIG_CONTENT={}", "--prompt", "go"].map(str::to_owned);
        assert_eq!(
            remote_words("*t*", "opencode", &args),
            [
                "VYNE_BOARD_TERMINAL=*t*",
                "OPENCODE_CONFIG_CONTENT={}",
                "opencode",
                "--prompt",
                "go"
            ]
        );
        assert_eq!(
            remote_words("*t*", "claude", &args[2..]),
            ["VYNE_BOARD_TERMINAL=*t*", "claude", "go"]
        );
        agent_terminal_ended(codex, false);
        // A second launch of the same title gets another tab.
        let second =
            agent_terminal_launch("Claude test".to_owned(), "claude".to_owned(), vec![], cwd)
                .unwrap();
        assert_ne!(second, tab);
        assert!(
            VyneTerminals
                .focus(&TerminalHandle("*nope*".to_owned()))
                .is_err()
        );
        assert!(
            VyneTerminals
                .launch(&TerminalRequest::agent(
                    "x",
                    &[],
                    "relative".into(),
                    "t",
                    "T"
                ))
                .is_err()
        );
    }
}
