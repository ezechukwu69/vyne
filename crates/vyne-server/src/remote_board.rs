//! The Board's tools for an agent on another machine (M41): a `board_exec::Session` per
//! host (this build installed there, the engine's socket tunnelled with `ssh -R`), kept
//! by the server so that it outlives the window that asked, and the MCP server the agent's
//! command is told of.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use board_core::{Auth, Remote};
use board_exec::{Builds, Executor, Session, quote};
use board_sync::RemoteSeen;

static ENGINE: OnceLock<PathBuf> = OnceLock::new();
static SESSIONS: Mutex<BTreeMap<String, Session>> = Mutex::new(BTreeMap::new());

/// The engine's socket, which the tunnels forward. Only the first is kept.
pub fn set_engine(socket: PathBuf) {
    let _ = ENGINE.set(socket);
}

/// `args` of `program` (`claude` or `codex`) with the Board's MCP server of `host` added,
/// for the project at `project` here. Connects, and uploads the build when it changed, so
/// it must not run on the server's thread.
pub fn with_tools(
    host: &str,
    program: &str,
    project: &str,
    args: Vec<String>,
) -> Result<Vec<String>, String> {
    let engine = ENGINE.get().ok_or("this server hosts no Board")?;
    let (host, remote) = remote_of(host);
    // One host at a time: two uploads to one file would spoil each other.
    let mut sessions = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    if !sessions.get_mut(host).is_some_and(Session::alive) {
        sessions.remove(host);
        let data = vyne_core::data_directory().ok_or("there is no data directory")?;
        // shortcut: `ssh` in batch mode, so a host that asks for a password gets no tools;
        // sharing Vyne's own connection would lift that.
        let session = Session::open(remote, &Builds::standard(data.join("builds")), engine)
            .map_err(|error| error.to_string())?;
        sessions.insert(host.to_owned(), session);
    }
    let session = sessions.get(host).ok_or("the session is gone")?;
    let vyne = &session.installed.path;
    Ok(add_server(program, vyne, &session.socket, project, args))
}

/// The name `host` is reached by: `tailscale:name` is reached with ssh too, as the name
/// resolves on the tailnet.
fn remote_of(host: &str) -> (&str, Remote) {
    let host = host.split_once(':').map_or(host, |(_, name)| name);
    let remote = Remote {
        name: host.to_owned(),
        host: host.to_owned(),
        port: None,
        user: None,
        auth: Auth::Default,
        jump: None,
    };
    (host, remote)
}

/// Where the board's agent runs have their directories on another machine, under its home.
const RUNS: &str = ".vyne/runs";

/// Starts and watches the board's agents on other machines (M57): the project readied there
/// as the editor's remote agents have it, this build installed, `vyne agent-host` run over
/// `ssh` in a run directory there.
pub struct Agents {
    /// The editor's socket, where a login's password or host key is asked.
    pub server: PathBuf,
}

impl board_sync::Remotes for Agents {
    fn start(
        &self,
        host: &str,
        project: &str,
        root: &str,
        id: i64,
        mut run: board_host::Run,
    ) -> Result<String, String> {
        let folder =
            vyne_script::ready_remote_project(host, Path::new(project), root, &self.server)?;
        // The agent's own name there: a path to it here means nothing on the host.
        let program = Path::new(&run.program)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&run.program)
            .to_owned();
        run.args = with_tools(host, &program, project, run.args)?;
        let (name, remote) = remote_of(host);
        let vyne = SESSIONS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .map(|session| session.installed.path.clone())
            .ok_or("the build there is gone")?;
        run.program = program;
        run.cwd = PathBuf::from(folder);
        let executor = Executor::ssh(remote);
        let dir = format!(
            "{}/{RUNS}/{id}",
            executor.home().map_err(|e| e.to_string())?
        );
        let json = serde_json::to_vec(&run).map_err(|error| error.to_string())?;
        executor
            .run(&start_script(&vyne, &dir), &json)
            .map_err(|error| error.to_string())?;
        Ok(dir)
    }

    fn observe(&self, host: &str, dir: &str) -> Result<RemoteSeen, String> {
        let (_, remote) = remote_of(host);
        let said = Executor::ssh(remote)
            .run(&observe_script(dir), b"")
            .map_err(|error| error.to_string())?;
        Ok(seen_in(&String::from_utf8_lossy(&said)))
    }
}

/// Makes the run directory, writes `run.json` from standard input and starts the host, which
/// leaves `ssh` as soon as it is up: its output goes to a file, not to the connection.
fn start_script(vyne: &str, dir: &str) -> String {
    let d = quote(dir);
    format!(
        "mkdir -p {d} && chmod 700 {d} && cat > {d}/{run} && {vyne} {host} {d} </dev/null \
         >/dev/null 2>{d}/start.err || {{ cat {d}/start.err >&2; exit 1; }}",
        run = board_host::RUN,
        vyne = quote(vyne),
        host = board_host::SUBCOMMAND,
    )
}

/// Prints the run's `exit.json` (one line, or none), a line `--`, then `started` once its host
/// wrote its pid and `alive` while that pid runs.
/// shortcut: a pid reused after a reboot reads as alive, until the run's own host is asked
/// over a tunnel to its socket.
fn observe_script(dir: &str) -> String {
    let d = quote(dir);
    format!(
        "cat {d}/{exit} 2>/dev/null; echo; echo --; if [ -f {d}/{pid} ]; then echo started; \
         p=$(sed -n 's/.*\"pid\": *\\([0-9][0-9]*\\).*/\\1/p' {d}/{pid}); \
         [ -n \"$p\" ] && kill -0 \"$p\" 2>/dev/null && echo alive; fi; true",
        exit = board_host::EXIT,
        pid = board_host::HOST_PID,
    )
}

/// What `observe_script` printed.
fn seen_in(said: &str) -> RemoteSeen {
    let (exit, rest) = said.split_once("\n--\n").unwrap_or(("", said));
    RemoteSeen {
        exit: serde_json::from_str(exit.trim()).ok(),
        alive: rest.lines().any(|line| line == "alive"),
        started: rest.lines().any(|line| line == "started"),
    }
}

/// The agent's own way of being told of an MCP server on its command line.
fn add_server(
    program: &str,
    vyne: &str,
    socket: &str,
    project: &str,
    mut args: Vec<String>,
) -> Vec<String> {
    let relay = [
        "relay",
        "--remote",
        "--socket",
        socket,
        "--project",
        project,
    ];
    if program == "codex" {
        // `-c key=value`, the value as TOML, which a JSON string or array of strings is.
        let mut told = vec![
            "-c".to_owned(),
            format!("mcp_servers.vyne-board.command={}", serde_json::json!(vyne)),
            "-c".to_owned(),
            format!("mcp_servers.vyne-board.args={}", serde_json::json!(relay)),
        ];
        told.append(&mut args);
        told
    } else {
        // Last: `--mcp-config` takes every word after it, so the prompt comes before.
        let config = serde_json::json!({
            "mcpServers": { "vyne-board": { "command": vyne, "args": relay } }
        });
        args.extend(["--mcp-config".to_owned(), config.to_string()]);
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_directory_is_read_for_its_exit_and_its_hosts_life() {
        let dir = std::env::temp_dir().join(format!("vobserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.to_string_lossy().into_owned();
        let look = || {
            seen_in(&String::from_utf8_lossy(
                &Executor::Local.run(&observe_script(&path), b"").unwrap(),
            ))
        };
        assert_eq!(look(), RemoteSeen::default());
        // This test's own pid stands for a host that runs.
        let pid = board_host::Proc {
            pid: std::process::id(),
            started: None,
        };
        board_host::write_json(&dir.join(board_host::HOST_PID), &pid).unwrap();
        let seen = look();
        assert!(
            seen.started && seen.alive && seen.exit.is_none(),
            "{seen:?}"
        );
        let exit = board_host::Exit {
            code: Some(3),
            signal: None,
            at_ms: 9,
        };
        board_host::write_json(&dir.join(board_host::EXIT), &exit).unwrap();
        assert_eq!(look().exit, Some(exit));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_host_is_started_in_a_run_directory_of_its_own_with_run_json_from_input() {
        let dir = std::env::temp_dir().join(format!("vstart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("runs/7").to_string_lossy().into_owned();
        // `echo` stands for vyne: it is "started" with the subcommand and the directory.
        Executor::Local
            .run(&start_script("echo", &path), b"{\"program\":\"claude\"}")
            .unwrap();
        let written = std::fs::read_to_string(dir.join("runs/7").join(board_host::RUN)).unwrap();
        assert_eq!(written, "{\"program\":\"claude\"}");
        let failed = Executor::Local.run(&start_script("false", &path), b"{}");
        assert!(failed.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_agent_is_told_of_the_server_without_losing_its_prompt() {
        let prompt = vec!["do card 3".to_owned()];
        let claude = add_server("claude", "/h/vyne", "/h/e.sock", "/p q", prompt.clone());
        assert_eq!(claude[..2], ["do card 3", "--mcp-config"]);
        let config: serde_json::Value = serde_json::from_str(&claude[2]).unwrap();
        assert_eq!(config["mcpServers"]["vyne-board"]["args"][5], "/p q");
        let codex = add_server("codex", "/h/vyne", "/h/e.sock", "/p", prompt);
        assert_eq!(codex[1], "mcp_servers.vyne-board.command=\"/h/vyne\"");
        assert!(codex[3].starts_with("mcp_servers.vyne-board.args=[\"relay\""));
        assert_eq!(codex.last().unwrap(), "do card 3");
    }
}
