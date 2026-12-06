//! The Board's tools for an agent on another machine (M41): a `board_exec::Session` per
//! host (this build installed there, the engine's socket tunnelled with `ssh -R`), kept
//! by the server so that it outlives the window that asked, and the MCP server the agent's
//! command is told of.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use board_core::{Auth, Remote};
use board_exec::{Builds, Session};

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
    // `tailscale:name` is reached with ssh too: the name resolves on the tailnet.
    let host = host.split_once(':').map_or(host, |(_, name)| name);
    let remote = Remote {
        name: host.to_owned(),
        host: host.to_owned(),
        port: None,
        user: None,
        auth: Auth::Default,
        jump: None,
    };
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
