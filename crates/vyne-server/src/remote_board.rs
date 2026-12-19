//! The Board's tools for an agent on another machine (M41): a `board_exec::Session` per
//! host (this build installed there, the engine's socket tunnelled with `ssh -R`), kept
//! by the server so that it outlives the window that asked, and the MCP server the agent's
//! command is told of.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use board_core::{Auth, Remote};
use board_exec::{Builds, Executor, Session, Tunnel, quote};
use board_sync::{RemoteSeen, RemoteStarted};

static ENGINE: OnceLock<PathBuf> = OnceLock::new();
static SESSIONS: Mutex<BTreeMap<String, Session>> = Mutex::new(BTreeMap::new());

/// The forwards of remote agents' host sockets, by the directory here they are forwarded to;
/// `None` while one is being made.
// A forward ends with its run (`let_go`), its ssh, or the server.
static NEAR: Mutex<BTreeMap<PathBuf, Option<Tunnel>>> = Mutex::new(BTreeMap::new());

/// The directory here a run directory on a host is forwarded to: short, as a socket's path
/// must be.
fn near_dir(host: &str, dir: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (host, dir).hash(&mut hasher);
    std::env::temp_dir()
        .join("vyne-near")
        .join(format!("{:016x}", hasher.finish()))
}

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
        node: Option<(&str, i64)>,
        mut run: board_host::Run,
    ) -> Result<RemoteStarted, String> {
        let folder =
            vyne_script::ready_remote_project(host, Path::new(project), root, &self.server)?;
        let (name, remote) = remote_of(host);
        let executor = Executor::ssh(remote);
        // A goal's node works in a worktree of its own there, from the goal's branch as it
        // stands here (M58).
        let worktree = match node {
            Some((goal, node)) => {
                let url = format!("{name}:{folder}");
                board_git::push_goal(Path::new(project), &url, goal)
                    .map_err(|error| error.to_string())?;
                let made = executor
                    .run(&worktree_script(&folder, goal, node), b"")
                    .map_err(|error| error.to_string())?;
                String::from_utf8_lossy(&made).trim().to_owned()
            }
            None => folder,
        };
        // The agent's own name there: a path to it here means nothing on the host.
        let program = Path::new(&run.program)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&run.program)
            .to_owned();
        run.args = with_tools(host, &program, project, run.args)?;
        let (vyne, socket) = SESSIONS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .map(|session| (session.installed.path.clone(), session.socket.clone()))
            .ok_or("the build there is gone")?;
        run.args = add_hooks(&program, &vyne, &socket, run.args);
        if board_host::is_opencode(&program) {
            opencode_there(&mut run, &socket);
        }
        run.program = program;
        run.cwd = PathBuf::from(&worktree);
        let dir = format!(
            "{}/{RUNS}/{id}",
            executor.home().map_err(|e| e.to_string())?
        );
        let json = serde_json::to_vec(&run).map_err(|error| error.to_string())?;
        executor
            .run(&start_script(&vyne, &dir), &json)
            .map_err(|error| error.to_string())?;
        Ok(RemoteStarted { dir, worktree })
    }

    fn bring(
        &self,
        host: &str,
        worktree: &str,
        here: &Path,
        goal: &str,
        node: i64,
    ) -> Result<(), String> {
        let (name, remote) = remote_of(host);
        Executor::ssh(remote)
            .run(&leftovers_script(worktree, node), b"")
            .map_err(|error| error.to_string())?;
        board_git::fetch_node(here, &format!("{name}:{worktree}"), goal, node)
            .map_err(|error| error.to_string())
    }

    fn here(&self, host: &str, dir: &str) -> Option<PathBuf> {
        let near = near_dir(host, dir);
        let mut forwards = NEAR.lock().unwrap_or_else(PoisonError::into_inner);
        match forwards.get_mut(&near) {
            Some(None) => return Some(near),
            Some(Some(tunnel)) => {
                if tunnel.running() {
                    return Some(near);
                }
            }
            None => {}
        }
        {
            use std::os::unix::fs::DirBuilderExt;
            // Only this user reaches the agent through it.
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&near)
                .ok()?;
        }
        forwards.insert(near.clone(), None);
        let (_, remote) = remote_of(host);
        let (there, socket) = (
            format!("{dir}/{}", board_host::SOCKET),
            near.join(board_host::SOCKET),
        );
        let key = near.clone();
        std::thread::spawn(move || {
            let made = Tunnel::bring(&Executor::ssh(remote), &there, &socket);
            let mut forwards = NEAR.lock().unwrap_or_else(PoisonError::into_inner);
            match made {
                // Kept only if its run has not ended meanwhile; else dropped, which ends it.
                Ok(tunnel) => {
                    if let Some(slot @ None) = forwards.get_mut(&key) {
                        *slot = Some(tunnel);
                    }
                }
                // Asked again on the next look.
                Err(_) => {
                    forwards.remove(&key);
                }
            }
        });
        Some(near)
    }

    fn let_go(&self, host: &str, dir: &str) {
        let near = near_dir(host, dir);
        // Dropping the tunnel kills its ssh; one still being made is dropped once made.
        let gone = NEAR
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&near);
        drop(gone);
        let _ = std::fs::remove_dir_all(&near);
    }

    fn forget(&self, host: &str, worktree: &str) {
        let (_, remote) = remote_of(host);
        if let Some(script) = forget_script(worktree) {
            let _ = Executor::ssh(remote).run(&script, b"");
        }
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

/// Where a node's worktree is in a project's folder, as `board_git::node_dir` has it here.
fn node_place(goal: &str, node: i64) -> String {
    format!(".vyne/worktrees/{goal}.nodes/{node}")
}

/// Makes a node's worktree in the project's `folder` there, on the node's branch (made from
/// the goal's branch when it is not there), keeps the worktrees out of `git status`, and
/// prints the worktree's path. One already there is kept, with whatever it holds.
fn worktree_script(folder: &str, goal: &str, node: i64) -> String {
    let place = quote(&node_place(goal, node));
    let branch = quote(&board_git::node_branch(goal, node));
    let from = quote(&board_git::goal_branch(goal));
    format!(
        "cd {folder} && if [ -e {place}/.git ]; then :; \
         elif git rev-parse -q --verify refs/heads/{branch} >/dev/null; then \
         git worktree add -q {place} {branch}; \
         else git worktree add -q -b {branch} {place} {from}; fi && \
         x=$(git rev-parse --git-path info/exclude) && \
         {{ grep -qx '.vyne/worktrees/' \"$x\" 2>/dev/null || echo '.vyne/worktrees/' >> \"$x\"; }} && \
         cd {place} && pwd",
        folder = quote(folder),
    )
}

/// Commits what a node's worktree there left uncommitted, as the merge here does for a
/// worktree here.
fn leftovers_script(worktree: &str, node: i64) -> String {
    format!(
        "cd {w} && if [ -n \"$(git status --porcelain)\" ]; then git add -A && \
         if git config user.email >/dev/null; then git commit -q -m {m}; \
         else git -c user.name='Vyne Board' -c user.email=board@vyne.invalid commit -q -m {m}; \
         fi; fi",
        w = quote(worktree),
        m = quote(&format!("Work left uncommitted by node {node}")),
    )
}

/// Removes a merged node's worktree there, and its branch, from the project's folder that
/// holds it; `None` for a path that is not a node's worktree.
fn forget_script(worktree: &str) -> Option<String> {
    let (folder, place) = worktree.rsplit_once("/.vyne/worktrees/")?;
    let (goal, node) = place.split_once(".nodes/")?;
    let branch = board_git::node_branch(goal, node.parse().ok()?);
    Some(format!(
        "cd {} && git worktree remove --force {} && git branch -q -D {}",
        quote(folder),
        quote(worktree),
        quote(&branch)
    ))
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

/// `args` of Claude Code with the board's hooks for this run added, as a run here has them: the
/// `vyne` there tells the engine here, through its forwarded socket. First, as `--mcp-config`
/// must stay last.
fn add_hooks(program: &str, vyne: &str, socket: &str, mut args: Vec<String>) -> Vec<String> {
    if program == "claude"
        && let Some(hooks) = board_integrations::claude_code::run_hooks(vyne, socket, true)
    {
        args.splice(0..0, ["--settings".to_owned(), hooks]);
    }
    args
}

/// What OpenCode needs beside its arguments in a run on another machine: its tools in its
/// environment, where the host there adds that machine's own configuration to them, and the
/// words its host tells this engine with.
fn opencode_there(run: &mut board_host::Run, socket: &str) {
    let told = format!("{}=", board_host::OPENCODE_CONFIG);
    if let Some(config) = run.args.first().and_then(|arg| arg.strip_prefix(&told)) {
        let config = config.to_owned();
        run.args.remove(0);
        run.env
            .insert(board_host::OPENCODE_CONFIG.to_owned(), config);
    }
    run.hook = ["--injected", "--remote", "--socket", socket]
        .map(str::to_owned)
        .to_vec();
}

/// The agent's own way of being told of an MCP server on its command line. OpenCode has none:
/// its first argument is then the variable it reads, for whoever starts it to put before it.
// shortcut: in a terminal there (not a run) it replaces an OPENCODE_CONFIG_CONTENT set on that
// machine; run it under `vyne agent-host` there if one is ever met.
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
            // Codex gives an MCP server few variables: these bind it to its run and tab.
            "-c".to_owned(),
            "mcp_servers.vyne-board.env_vars=[\"VYNE_BOARD_RUN\",\"VYNE_BOARD_ROLE\",\"VYNE_BOARD_TERMINAL\"]"
                .to_owned(),
        ];
        told.append(&mut args);
        told
    } else if board_host::is_opencode(program) {
        let command: Vec<&str> = [vyne].into_iter().chain(relay).collect();
        let config = board_host::opencode_tools(&command);
        args.insert(0, format!("{}={config}", board_host::OPENCODE_CONFIG));
        args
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

    /// Runs git in `dir` as a test's user.
    fn git(dir: &Path, args: &[&str]) -> String {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
        String::from_utf8_lossy(&done.stdout).into_owned()
    }

    #[test]
    fn a_nodes_worktree_there_is_made_kept_its_leftovers_committed_and_removed() {
        let folder = std::env::temp_dir().join(format!("vtree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        git(&folder, &["init", "-q", "-b", "main"]);
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        git(&folder, &["add", "a.txt"]);
        git(&folder, &["commit", "-q", "-m", "first"]);
        git(&folder, &["branch", "task/auth"]);
        let path = folder.to_string_lossy().into_owned();
        let make = || {
            let made = Executor::Local
                .run(&worktree_script(&path, "auth", 3), b"")
                .unwrap();
            String::from_utf8_lossy(&made).trim().to_owned()
        };
        let worktree = make();
        assert_eq!(worktree, format!("{path}/.vyne/worktrees/auth.nodes/3"));
        assert_eq!(git(&folder, &["status", "--porcelain"]), "");
        std::fs::write(Path::new(&worktree).join("b.txt"), "left\n").unwrap();
        // Made again, it is kept with what it holds.
        assert_eq!(make(), worktree);
        Executor::Local
            .run(&leftovers_script(&worktree, 3), b"")
            .unwrap();
        let shown = git(&folder, &["show", "task/auth-node-3:b.txt"]);
        assert_eq!(shown, "left\n");
        Executor::Local
            .run(&forget_script(&worktree).unwrap(), b"")
            .unwrap();
        assert!(!Path::new(&worktree).exists());
        assert_eq!(git(&folder, &["branch", "--list", "task/auth-node-3"]), "");
        assert_eq!(forget_script("/elsewhere/p"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_forward_being_made_is_let_go_with_its_run_and_its_folder_goes() {
        use board_sync::Remotes;
        let (host, dir) = ("ssh:nowhere-let-go", "/home/u/.vyne/runs/9");
        let near = near_dir(host, dir);
        std::fs::create_dir_all(&near).unwrap();
        NEAR.lock().unwrap().insert(near.clone(), None);
        let agents = Agents {
            server: PathBuf::from("/nowhere"),
        };
        agents.let_go(host, dir);
        assert!(!NEAR.lock().unwrap().contains_key(&near));
        assert!(!near.exists());
    }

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
        let hooked = add_hooks("claude", "/h/vyne", "/h/e.sock", claude.clone());
        assert_eq!(hooked[0], "--settings");
        assert!(hooked[1].contains("/h/vyne hook Stop --injected --remote --socket /h/e.sock"));
        assert_eq!(hooked[2..], claude);
        let codex = add_server("codex", "/h/vyne", "/h/e.sock", "/p", prompt);
        assert_eq!(
            add_hooks("codex", "/h/vyne", "/h/e.sock", codex.clone()),
            codex
        );
        assert_eq!(codex[1], "mcp_servers.vyne-board.command=\"/h/vyne\"");
        assert!(codex[3].starts_with("mcp_servers.vyne-board.args=[\"relay\""));
        assert!(codex[5].starts_with("mcp_servers.vyne-board.env_vars=[\"VYNE_BOARD_RUN\""));
        assert_eq!(codex.last().unwrap(), "do card 3");
        // OpenCode's tools are in its environment, and its host tells this engine of it.
        let named = vec!["--prompt".to_owned(), "do card 3".to_owned()];
        let mut run = board_host::Run {
            program: "opencode".to_owned(),
            args: add_server("opencode", "/h/vyne", "/h/e.sock", "/p", named.clone()),
            cwd: "/w".into(),
            env: Default::default(),
            cols: 80,
            rows: 24,
            hook: Vec::new(),
        };
        assert!(run.args[0].starts_with("OPENCODE_CONFIG_CONTENT={"));
        assert_eq!(run.args[1..], named);
        opencode_there(&mut run, "/h/e.sock");
        assert_eq!(run.args, named);
        let config: serde_json::Value =
            serde_json::from_str(&run.env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        assert_eq!(
            config["mcp"]["vyne-board"]["command"],
            serde_json::json!([
                "/h/vyne",
                "relay",
                "--remote",
                "--socket",
                "/h/e.sock",
                "--project",
                "/p"
            ])
        );
        assert_eq!(
            run.hook,
            ["--injected", "--remote", "--socket", "/h/e.sock"]
        );
    }
}
