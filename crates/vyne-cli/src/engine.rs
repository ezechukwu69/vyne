//! `vyne mcp`, the stdio relay that goes in every agent's MCP config, and
//! `vyne engine --background`, the engine with its tray icon. See docs/board/wiring.md.

/// `vyne relay --remote`: the agents' MCP server on a remote host. It relays to the
/// desktop engine through the socket that `ssh -R` forwards (`board_exec::REMOTE_SOCKET`
/// below the home directory, or `socket`), and never starts an engine: there is none here.
/// Linked in the headless build too, which is the one remotes get.
/// `project` names the board project on the desktop, whose path the folder here is not.
pub fn relay_remote(
    socket: Option<std::path::PathBuf>,
    project: Option<String>,
) -> Result<(), crate::Failure> {
    use std::io;
    use std::sync::Arc;

    use board_mcp::Server;
    use board_mcp::relay::{self, Connect, Relay};

    let socket = socket
        .or_else(|| {
            let home = std::env::var_os("HOME")?;
            Some(std::path::Path::new(&home).join(board_exec::REMOTE_SOCKET))
        })
        .ok_or_else(|| "no HOME to find the tunnel's socket in: give --socket".to_owned())?;
    let connect: Connect = Arc::new(move || {
        board_ipc::Client::connect(&socket).map_err(|error| {
            format!(
                "the desktop engine is not reachable through {}: {error} (is the remote connected in Vyne Board?)",
                socket.display()
            )
        })
    });
    // As in `mcp`: set when the agent runs in a Vyne terminal, which the Board can jump to.
    let tab = std::env::var("VYNE_BOARD_TERMINAL").ok();
    let origin = tab.as_ref().map(|_| "vyne_terminal".to_owned());
    let relay = Relay::new(connect, relay::current_directory(), project)
        .with_origin(origin)
        .with_tab(tab);
    let mut server = Server::new(relay);
    let (input, output) = (io::stdin().lock(), io::stdout().lock());
    relay::serve(&mut server, input, output).map_err(|error| error.to_string())?;
    Ok(())
}

/// Without the board, there is no engine to relay to or to run.
#[cfg(not(feature = "board"))]
pub fn mcp(
    _: &std::path::Path,
    _: Option<String>,
    _: Option<u16>,
    _: bool,
) -> Result<(), crate::Failure> {
    Err(crate::BOARD_OFF.to_owned().into())
}

#[cfg(not(feature = "board"))]
pub fn background(_: &std::path::Path) -> Result<(), crate::Failure> {
    mcp(std::path::Path::new(""), None, None, false)
}

#[cfg(not(feature = "board"))]
pub fn hook(_: &std::path::Path, _: &str, _: Option<&str>) -> Result<(), crate::Failure> {
    mcp(std::path::Path::new(""), None, None, false)
}

#[cfg(not(feature = "board"))]
pub fn integrations(_: &str, _: &str, _: bool, _: &str, _: bool) -> Result<(), crate::Failure> {
    mcp(std::path::Path::new(""), None, None, false)
}

#[cfg(feature = "board")]
pub use with_board::{background, hook, integrations, mcp};

#[cfg(feature = "board")]
mod with_board {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    use board_ipc::Client;
    use board_mcp::Server;
    use board_mcp::relay::{self, Connect, Relay};

    use crate::Failure;

    /// How long an agent waits for an engine it had to start. Starting a server loads
    /// the user's init file, so it is not instant.
    const STARTING: Duration = Duration::from_secs(60);

    /// `VYNE_ENGINE_WAIT` (seconds) overrides it: a debug build on a busy machine is slow.
    fn starting() -> Duration {
        std::env::var("VYNE_ENGINE_WAIT")
            .ok()
            .and_then(|secs| secs.parse().ok())
            .map_or(STARTING, Duration::from_secs)
    }

    /// How long the engine has to leave after Quit.
    const LEAVING: Duration = Duration::from_secs(5);

    /// Starts `vyne` again with `arguments`, detached: it outlives this process.
    fn spawn(arguments: &[&std::ffi::OsStr]) -> io::Result<()> {
        // The program itself, not the link to it in ~/.local/bin: started from inside
        // Vyne.app, a window is the app's, with its name and icon.
        let exe = std::env::current_exe()?;
        let exe = exe.canonicalize().unwrap_or(exe);
        Command::new(exe)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Its own group: a signal to the agent's does not reach the engine.
            .process_group(0)
            .spawn()
            .map(drop)
    }

    /// A connection to the engine of `socket`, which is started if none runs, and waited
    /// for up to `patience`.
    fn connector(socket: &Path, patience: Duration) -> Connect {
        let board = board_ipc::socket_beside(socket);
        let socket: PathBuf = socket.to_owned();
        Arc::new(move || {
            let start = || {
                spawn(&[
                    "engine".as_ref(),
                    "--background".as_ref(),
                    "--socket".as_ref(),
                    socket.as_os_str(),
                ])
            };
            relay::connect_starting(&board, &start, patience)
        })
    }

    /// How long a hook waits for an engine it started: Claude Code gives it ten seconds.
    const HOOK_PATIENCE: Duration = Duration::from_secs(8);

    /// `vyne hook EVENT [codex]`: Claude Code's hook, or Codex's. Reads the event's JSON on standard input,
    /// hands it to the engine (started if none runs, except for `SessionEnd`, which has
    /// 1.5 seconds and nothing to tell an engine that is not there) and prints what the
    /// engine answers. It never fails the agent: a board that cannot be reached is said on
    /// standard error, with exit code 0, since another code would show Claude Code an error.
    pub fn hook(socket: &Path, event: &str, agent: Option<&str>) -> Result<(), Failure> {
        use std::io::{Read, Write};
        let mut input = String::new();
        let _ = io::stdin().take(1 << 20).read_to_string(&mut input);
        let mut payload = serde_json::from_str(&input).unwrap_or_else(|_| serde_json::json!({}));
        // `board_core::TAB_ENV`: the hook runs in the agent's Vyne terminal, if it has one.
        if let (Some(object), Ok(tab)) = (
            payload.as_object_mut(),
            std::env::var("VYNE_BOARD_TERMINAL"),
        ) {
            object.insert("vyne_tab".to_owned(), serde_json::Value::String(tab));
        }
        // Set by the engine on an agent it started under a host (M52).
        if let (Some(object), Ok(run)) = (payload.as_object_mut(), std::env::var("VYNE_BOARD_RUN"))
        {
            object.insert("vyne_run".to_owned(), serde_json::Value::String(run));
        }
        if let (Some(object), Some(agent)) = (payload.as_object_mut(), agent) {
            object.insert("vyne_agent".to_owned(), agent.into());
        }
        let args = serde_json::json!({ "event": event, "payload": payload });
        let reached = if event == "SessionEnd" {
            Client::connect(&board_ipc::socket_beside(socket)).map_err(|error| error.to_string())
        } else {
            connector(socket, HOOK_PATIENCE)()
        };
        match reached.and_then(|mut engine| {
            engine
                .call("board.hook", args)
                .map_err(|error| error.to_string())
        }) {
            Ok(answer) => {
                let _ = writeln!(io::stdout(), "{answer}");
            }
            Err(why) => eprintln!("vyne hook: the board did not take {event}: {why}"),
        }
        Ok(())
    }

    /// `vyne integrations install|uninstall|status`: the configuration of one agent, or of
    /// all of them with `--agent all`.
    pub fn integrations(
        action: &str,
        scope: &str,
        dry_run: bool,
        agent: &str,
        editor: bool,
    ) -> Result<(), Failure> {
        use board_integrations::claude_code::ClaudeCode;
        use board_integrations::{Adapter, Scope, Server, others};
        let server = if editor {
            Server::Editor
        } else {
            Server::Board
        };
        let scope = match scope {
            "project" => Scope::Project,
            _ => Scope::User,
        };
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME is not set".to_owned())?;
        let project = std::env::current_dir().map_err(|error| error.to_string())?;
        let vyne = board_integrations::vyne_path(
            &home,
            std::env::current_exe().map_err(|error| error.to_string())?,
        );
        let mut adapters: Vec<(&str, Box<dyn Adapter>)> = vec![(
            "claude-code",
            Box::new(ClaudeCode {
                home: home.clone(),
                project: project.clone(),
                vyne: vyne.clone(),
                server,
            }),
        )];
        for mut tool in others::all(&home, &project, &vyne) {
            tool.server = server;
            adapters.push((tool.kind.slug(), Box::new(tool)));
        }
        if agent != "all" && !adapters.iter().any(|(slug, _)| *slug == agent) {
            let known: Vec<_> = adapters.iter().map(|(slug, _)| *slug).collect();
            return Err(format!("no agent {agent}; one of {} or all", known.join(", ")).into());
        }
        let mut failed = Vec::new();
        for (slug, adapter) in &adapters {
            if agent != "all" && agent != *slug {
                continue;
            }
            // Not every agent has a file of this server's to write.
            let nothing = adapter
                .config_diff(scope, true)
                .is_ok_and(|changes| changes.is_empty());
            if editor && nothing {
                if agent != "all" {
                    println!("{}: cannot be set up for the editor here", adapter.name());
                }
                continue;
            }
            // `all` does not write config for a tool that is not on this machine.
            if agent == "all" && action == "install" && !adapter.detect().is_found() {
                println!("{}: not found on this machine, skipped", adapter.name());
                continue;
            }
            if let Err(error) = integrate(adapter.as_ref(), action, scope, dry_run) {
                failed.push(format!("{}: {}", adapter.name(), error.why));
            }
            if editor && action == "status" {
                println!("{}: {}", adapter.name(), granted(slug));
            }
        }
        if editor && action == "install" && !dry_run {
            println!(
                "Each may read. To let one edit or run commands, give a grant its name \
                 (such as `codex`) with M-x grant-outside-access."
            );
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed.join("\n").into())
        }
    }

    /// What the agent `slug` may do in the editor.
    fn granted(slug: &str) -> String {
        let grants = vyne_core::outside::grants();
        match grants.iter().find(|grant| grant.name == slug) {
            Some(grant) => {
                let may: Vec<_> = grant.scopes.iter().map(|scope| scope.name()).collect();
                format!("granted {} (as {slug})", may.join(", "))
            }
            None => format!("may only read (nothing granted as {slug})"),
        }
    }

    fn integrate(
        adapter: &dyn board_integrations::Adapter,
        action: &str,
        scope: board_integrations::Scope,
        dry_run: bool,
    ) -> Result<(), Failure> {
        let name = adapter.name();
        if action == "status" {
            let found = adapter.detect();
            println!(
                "{name}: {}",
                if found.is_found() {
                    found.found.join(", ")
                } else {
                    "not found on this machine".to_owned()
                }
            );
            println!(
                "{name} {scope:?}: {:?}",
                adapter.status(scope).map_err(|error| error.to_string())?
            );
            return Ok(());
        }
        let install = action == "install";
        let changes = adapter
            .config_diff(scope, install)
            .map_err(|error| error.to_string())?;
        let changed: Vec<_> = changes.iter().filter(|change| !change.is_noop()).collect();
        if changed.is_empty() {
            println!("{name}: nothing to change");
            return Ok(());
        }
        for change in &changed {
            print!("{}", change.diff());
        }
        if dry_run {
            println!("(dry run: nothing was written)");
        } else {
            board_integrations::write(&changes).map_err(|error| error.to_string())?;
            println!("{name}: {action}ed");
        }
        Ok(())
    }

    /// `vyne mcp`: serves the agent on standard input and output, relaying to the engine
    /// that `socket` belongs to, which is started if none runs. With `http`, it serves
    /// `http://127.0.0.1:PORT/mcp` instead, for clients that take only a URL; with
    /// `rotate_token`, it first writes a new token (and, alone, only that).
    pub fn mcp(
        socket: &Path,
        project: Option<String>,
        http: Option<u16>,
        rotate_token: bool,
    ) -> Result<(), Failure> {
        let connect = connector(socket, starting());
        // `board_core::TAB_ENV`: set by the terminal launcher of a Vyne terminal.
        let tab = std::env::var("VYNE_BOARD_TERMINAL").ok();
        let origin = tab.as_ref().map(|_| "vyne_terminal".to_owned());
        // Set by the engine on an agent it started under a host (M52).
        let run = std::env::var("VYNE_BOARD_RUN")
            .ok()
            .and_then(|run| run.parse().ok());
        let relay = Relay::new(connect, relay::current_directory(), project)
            .with_origin(origin)
            .with_tab(tab)
            .with_run(run);
        let mut server = Server::new(relay);
        if http.is_none() && !rotate_token {
            let (input, output) = (io::stdin().lock(), io::stdout().lock());
            relay::serve(&mut server, input, output).map_err(|error| error.to_string())?;
            return Ok(());
        }
        let file = vyne_core::state_directory()
            .ok_or("there is no state directory to keep the token in".to_owned())?
            .join("board/http-token");
        let token = board_mcp::http::token_at(&file, rotate_token).map_err(|e| e.to_string())?;
        let Some(port) = http else {
            println!("a new token is in {}", file.display());
            return Ok(());
        };
        let listener = board_mcp::http::bind(port).map_err(|e| e.to_string())?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        println!("serving http://{at}{}", board_mcp::http::PATH);
        println!(
            "send `Authorization: Bearer <the token in {}>`",
            file.display()
        );
        board_mcp::http::serve(&listener, &token, server).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// `vyne engine --background`: the server, with the engine in it, kept up when its
    /// last window closes, and a tray icon (where there is one) to see it by and to quit it.
    pub fn background(socket: &Path) -> Result<(), Failure> {
        let board = board_ipc::socket_beside(socket);
        let (done, finished) = mpsc::channel();
        let served = socket.to_owned();
        thread::Builder::new()
            .name("vyne-engine".to_owned())
            .spawn(move || {
                let _ = done.send(vyne_server::serve(&served, true));
            })
            .map_err(|error| error.to_string())?;
        let finished = Arc::new(Mutex::new(finished));

        // Until the engine answers, or the server is found to have ended: another server
        // has the socket, which is then the engine, with or without a tray of its own.
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let ended = finished
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .try_recv();
            match ended {
                Ok(Err(error)) => {
                    let code = match error.kind() {
                        io::ErrorKind::AddrInUse => vyne_server::TAKEN,
                        _ => 1,
                    };
                    return Err(Failure {
                        why: error.to_string(),
                        code,
                    });
                }
                Ok(Ok(())) => return Ok(()),
                Err(_) => {}
            }
            if Client::connect(&board).is_ok() {
                break;
            }
            if Instant::now() > deadline {
                return Err("the engine did not start in time".to_owned().into());
            }
            thread::sleep(Duration::from_millis(50));
        }

        let no_tray = std::env::var_os("VYNE_NO_TRAY").is_some_and(|set| !set.is_empty());
        if !no_tray {
            let (status_board, pause_board) = (board.clone(), board.clone());
            let (open_socket, quit_socket) = (socket.to_owned(), socket.to_owned());
            let waiting = Arc::clone(&finished);
            let actions = board_tray::Actions {
                status: Box::new(move || Client::connect(&status_board).ok()?.status().ok()),
                open_board: Box::new(move || {
                    let _ = spawn(&[
                        "board".as_ref(),
                        "--socket".as_ref(),
                        open_socket.as_os_str(),
                    ]);
                }),
                open_editor: Box::new(|| {
                    let _ = spawn(&[]);
                }),
                pause: Box::new(move |paused| {
                    let args = serde_json::json!({ "key": "paused", "value": paused.to_string() });
                    let _ = Client::connect(&pause_board)
                        .and_then(|mut engine| engine.call("board.set_setting", args));
                }),
                quit: Box::new(move || {
                    let _ = crate::stop(&quit_socket, true);
                    // So that the sockets are gone before this process is.
                    let ended = waiting.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = ended.recv_timeout(LEAVING);
                }),
            };
            // Returns only where there is no tray.
            if let Err(why) = board_tray::run(actions) {
                eprintln!("vyne: engine runs without a tray icon: {why}");
            }
        }
        let ended = finished
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv();
        match ended {
            Ok(Err(error)) => Err(error.to_string().into()),
            _ => Ok(()),
        }
    }
}
