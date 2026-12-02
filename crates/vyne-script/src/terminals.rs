//! Agents in Vyne terminals (M46): `board_core::TerminalLauncher` over the M22 terminals.
//!
//! A terminal is a buffer that the editor's script thread starts a process in, so the
//! launcher cannot start one from another thread. `launch` queues the request; the script
//! thread takes the queue (`agent-terminal-take!`) when the user's command runs, and starts
//! each as `start-terminal!` of `env VYNE_BOARD_TERMINAL=<tab> <program> <args>`. `vyne mcp`
//! inside it reads that variable, so the agent's board session is of origin `vyne_terminal`.
//!
//! The tab of a session is not kept by the engine's store, which the Board crates own: each
//! launch is written to `<state>/board/terminals` (a line of tab, directory, title and start
//! time, separated by tabs), and [`tab_for`] finds the tab a session belongs to from its
//! directory and its start. See `docs/features/agent.md`.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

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
    made: u64,
}

static TABS: Mutex<Tabs> = Mutex::new(Tabs {
    pending: Vec::new(),
    known: BTreeMap::new(),
    jump: None,
    made: 0,
});

fn tabs() -> std::sync::MutexGuard<'static, Tabs> {
    TABS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn record_file() -> Option<PathBuf> {
    vyne_core::state_directory().map(|d| d.join("board/terminals"))
}

/// Vyne's launcher: the terminals of the editor in this process.
pub struct VyneTerminals;

impl TerminalLauncher for VyneTerminals {
    fn launch(&self, request: &TerminalRequest) -> Result<TerminalHandle, TerminalError> {
        if request.program.is_empty() {
            return Err(TerminalError::Launch("there is no program to run".to_owned()));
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
            .map_or_else(|| format!("*{} {}*", request.title, held.made), |(_, tab)| tab.clone());
        if held.known.get(&tab) == Some(&TerminalStatus::Running) {
            return Err(TerminalError::Launch(format!("{tab} is still running")));
        }
        let mut command = vec!["env".to_owned()];
        command.extend(request.env.iter().map(|(name, value)| format!("{name}={value}")));
        command.push(request.program.clone());
        command.extend(request.args.iter().cloned());
        let cwd = request.cwd.display().to_string();
        held.pending.push((tab.clone(), cwd.clone(), command));
        held.known.insert(tab.clone(), TerminalStatus::Running);
        drop(held);
        record(&tab, &cwd, &request.title);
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
        tabs().known.get(&handle.0).copied().unwrap_or(TerminalStatus::Gone)
    }
}

fn record(tab: &str, cwd: &str, title: &str) {
    // The tests of this crate must not write to the user's state directory.
    if cfg!(test) {
        return;
    }
    let Some(file) = record_file() else { return };
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let clean = |text: &str| text.replace(['\t', '\n'], " ");
    let line = format!("{}\t{}\t{}\t{}\n", clean(tab), clean(cwd), clean(title), now_ms());
    if let Ok(mut open) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = open.write_all(line.as_bytes());
    }
}

/// The terminal tab of a board session that started in `cwd` at `started_ms`: the latest
/// launch in that directory that was not later than the session. Read from the file the
/// launches are written to, so a window process finds what the server's launched.
#[must_use]
pub fn tab_for(cwd: &str, started_ms: u64) -> Option<String> {
    let text = std::fs::read_to_string(record_file()?).ok()?;
    text.lines()
        .filter_map(|line| {
            let mut cells = line.split('\t');
            let (tab, dir, _title, at) = (cells.next()?, cells.next()?, cells.next()?, cells.next()?);
            let at: u64 = at.parse().ok()?;
            // A little before the start: the clocks are one machine's, the launch comes first.
            (dir == cwd && at <= started_ms.saturating_add(1000)).then(|| (at, tab.to_owned()))
        })
        .max()
        .map(|(_, tab)| tab)
}

/// Asks the editor in this process to show a terminal tab (the next `agent-terminal-jump`).
pub fn request_jump(tab: &str) {
    tabs().jump = Some(tab.to_owned());
}

fn row<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_owned()).collect()
}

/// Queues an agent's command line for a terminal. Returns the tab's name.
pub(crate) fn agent_terminal_launch(
    title: String,
    program: String,
    args: Vec<String>,
    directory: String,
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
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let request =
        TerminalRequest::agent(&program, &refs, PathBuf::from(directory), &tab, &title);
    VyneTerminals.launch(&request).map(|handle| handle.0).map_err(|e| e.to_string())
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
/// directory is not kept here.
pub(crate) fn agent_terminals() -> Vec<Vec<String>> {
    tabs()
        .known
        .iter()
        .map(|(tab, status)| {
            let state = match status {
                TerminalStatus::Running => "running",
                TerminalStatus::Exited(_) => "exited",
                TerminalStatus::Gone => "gone",
            };
            row([tab.as_str(), state])
        })
        .collect()
}

/// Says that an agent's terminal ended (`exited`) or is no longer open (`gone`).
pub(crate) fn agent_terminal_ended(tab: String, gone: bool) {
    let status = if gone { TerminalStatus::Gone } else { TerminalStatus::Exited(None) };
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
            ["env", "VYNE_BOARD_TERMINAL=*Claude test*", "claude", "--resume"]
        );
        let handle = TerminalHandle(tab.clone());
        assert_eq!(VyneTerminals.status(&handle), TerminalStatus::Running);
        agent_terminal_ended(tab.clone(), false);
        assert_eq!(VyneTerminals.status(&handle), TerminalStatus::Exited(None));
        // A second launch of the same title gets another tab.
        let second =
            agent_terminal_launch("Claude test".to_owned(), "claude".to_owned(), vec![], cwd).unwrap();
        assert_ne!(second, tab);
        assert!(VyneTerminals.focus(&TerminalHandle("*nope*".to_owned())).is_err());
        assert!(
            VyneTerminals
                .launch(&TerminalRequest::agent("x", &[], "relative".into(), "t", "T"))
                .is_err()
        );
    }
}
