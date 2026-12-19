//! Running a server as a program, and starting one for a client that finds none.
//! Shared by the programs that do either.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use vyne_core::data_directory;
use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage, WindowKind};
use vyne_script::Packages;

use crate::history::{default_defaults_file, default_history_file};
use crate::recovery::{Recovery, default_recovery_directory};
use crate::server::{Options, Server};
use crate::socket::{claim, connect, default_socket};
use crate::workspaces::default_workspaces_file;

/// The exit code of a server program that finds another has its socket.
pub const TAKEN: u8 = 3;

/// How long a server just started has to listen.
const STARTING: Duration = Duration::from_secs(30);

/// How long a running window process has to say it will open a window.
const ASKING: Duration = Duration::from_secs(5);

/// How long the server has to upload its build to a remote host and tunnel to it.
const REACHING: Duration = Duration::from_secs(600);

/// How often a server copies unsaved text, so that a crash loses no more than this.
const COPIES: Duration = Duration::from_secs(5);

/// How long to wait before starting another server when one has made way for another
/// that does not answer.
const AGAIN: Duration = Duration::from_millis(200);

/// Serves everyone who connects to `socket`, until a client stops the server, or the
/// last client leaves and neither `keep` nor the init file asks for the server to be
/// kept. With the `board` feature, the board's engine is hosted here, on a socket of its
/// own beside this one, under the same lock.
///
/// The error is of the kind `AddrInUse` only if another server has the socket; a
/// program then exits with [`TAKEN`].
pub fn serve(socket: &Path, keep: bool) -> io::Result<()> {
    let claim = claim(socket)?;
    // The engine is opened first: its `keep_background` setting says whether the server
    // stays up with no window, and it is read once, here, so a change is for the next start.
    #[cfg(feature = "board")]
    let engine = crate::board::engine(socket);
    #[cfg(feature = "board")]
    let keep = keep
        && engine.as_ref().is_none_or(|engine| {
            engine
                .call("board.settings", serde_json::json!({}))
                .map_or(true, |all| all["keep_background"] != "false")
        });
    // Past this point no failure means that the socket is another server's.
    let other = |error: io::Error| io::Error::other(error.to_string());
    let recovery = default_recovery_directory().map(|directory| Recovery {
        directory,
        every: COPIES,
    });
    if recovery.is_none() {
        eprintln!("vyne: no home directory, so unsaved text is not copied for recovery");
    }
    let options = Options {
        recovery,
        history: default_history_file(),
        defaults: default_defaults_file(),
        // The server on the usual socket alone, so that a second one does not write
        // over what it keeps.
        workspaces: default_workspaces_file().filter(|_| socket == default_socket()),
        // Safe start loads nothing of the user's.
        init: init_file().filter(|_| !safe_start()),
        packages: packages(),
        home: directory("HOME"),
        quit_when_alone: !keep,
        // So that whoever comes next starts a server instead of finding this one.
        leaving: Some(Box::new({
            let socket = socket.to_owned();
            move || {
                let _ = fs::remove_file(socket);
            }
        })),
        ..Options::default()
    };
    vyne_script::note_socket(socket);
    let server = Server::start(options).map_err(other)?;
    vyne_script::monitor::track(vyne_script::monitor::Tracked {
        pid: std::process::id(),
        name: "vyne server".to_owned(),
        kind: "server".to_owned(),
        started_by: "the first client to need it".to_owned(),
        why: "holds every buffer, window and session".to_owned(),
        group: false,
        stop: vyne_script::monitor::Stop::Never(
            "Stopping the server ends every window and loses what is unsaved; quit the editor instead"
                .to_owned(),
        ),
    });
    let listening = claim.listen(server.connector()).map_err(other)?;
    // With the lock held, a board socket left here belongs to no running engine.
    #[cfg(feature = "board")]
    if let Some(engine) = engine.clone() {
        let runs = engine.clone();
        let screens = engine.clone();
        let watched = engine.clone();
        vyne_script::set_card_lookup(move || crate::board::held_cards(&engine));
        vyne_script::set_run_lookup(move || crate::board::agent_runs(&runs));
        // The board's screens ask for the user's tools only; `%board-call` refuses the rest.
        vyne_script::set_board_call(move |tool, args| screens.call(tool, args));
        crate::board::watch(watched);
    }
    #[cfg(feature = "board")]
    let (_engine, _host) = {
        let path = board_ipc::socket_beside(socket);
        let host = engine.clone().map(crate::board::host);
        let listening = match engine {
            Some(engine) => board_ipc::listen_with(&path, engine),
            None => board_ipc::listen(&path),
        }
        .map_err(other)?;
        crate::remote_board::set_engine(path.clone());
        wake_idle_agents(path, socket.to_owned(), server.connector());
        (listening, host)
    };
    eprintln!("vyne: listening on {}", socket.display());
    let stopped = server.wait().map_err(other);
    drop(listening);
    stopped
}

/// How often the engine beats (`board.tick`): workers started, overlaps compared (M54).
#[cfg(feature = "board")]
const BEAT_EVERY: Duration = Duration::from_secs(10);

/// How often the engine is asked which agents to start or wake: every other beat.
#[cfg(feature = "board")]
const WAKE_EVERY: Duration = Duration::from_secs(20);

/// Every [`WAKE_EVERY`], asks the board's engine (`board.wake`) which cards to start an
/// agent for, and starts each in a terminal of this editor, and which agents in its
/// terminals, idle at their prompt, are to be given a card, and types each its prompt, then
/// Enter a moment later, so that the agent reads it as typed and not pasted.
#[cfg(feature = "board")]
fn wake_idle_agents(engine: PathBuf, server: PathBuf, connector: crate::server::Connector) {
    let _ = std::thread::Builder::new()
        .name("vyne-board-wake".to_owned())
        .spawn(move || {
            for beat in 1u64.. {
                std::thread::sleep(BEAT_EVERY);
                let Ok(mut client) = board_ipc::Client::connect(&engine) else {
                    continue;
                };
                // The engine's beat: lost masters restarted, messages typed in (M53), workers
                // started and overlaps compared (M54).
                let _ = client.call("board.tick", serde_json::json!({}));
                if beat % (WAKE_EVERY.as_secs() / BEAT_EVERY.as_secs()) != 0 {
                    continue;
                }
                let tabs = vyne_script::running_agent_tabs();
                let Ok(answer) = client.call("board.wake", serde_json::json!({ "tabs": tabs }))
                else {
                    continue;
                };
                for start in answer["starts"].as_array().into_iter().flatten() {
                    let (Some(agent), Some(directory), Some(prompt)) = (
                        start["agent"].as_str(),
                        start["directory"].as_str(),
                        start["prompt"].as_str(),
                    ) else {
                        continue;
                    };
                    // The agents the engine asks for (`Context::starts`); others are left.
                    let (title, program) = match agent {
                        "claude-code" => ("Claude Code", "claude"),
                        "codex" => ("Codex", "codex"),
                        "opencode" => ("OpenCode", "opencode"),
                        _ => continue,
                    };
                    if !Path::new(directory).is_dir() {
                        continue;
                    }
                    let model = start["model"].as_str();
                    let mut args = agent_args(program, model, prompt);
                    // The Agents run on setting: the folder there, and the Board's tools.
                    let host = start["host"].as_str().unwrap_or_default();
                    let mut there = directory.to_owned();
                    if !host.is_empty() {
                        let root = start["root"].as_str().unwrap_or_default();
                        let path = Path::new(directory);
                        match vyne_script::ready_remote_project(host, path, root, &server) {
                            Ok(folder) => there = folder,
                            Err(why) => {
                                eprintln!("vyne: no agent started on {host}: {why}");
                                continue;
                            }
                        }
                        match crate::remote_board::with_tools(
                            host,
                            program,
                            directory,
                            args.clone(),
                        ) {
                            Ok(tooled) => args = tooled,
                            Err(why) => {
                                eprintln!("vyne: no agent started on {host}: {why}");
                                continue;
                            }
                        }
                    }
                    if !connector.start_agent(title, program, args, &there, host) {
                        return;
                    }
                }
                for wake in answer["wakes"].as_array().into_iter().flatten() {
                    let (Some(tab), Some(prompt)) = (wake["tab"].as_str(), wake["prompt"].as_str())
                    else {
                        continue;
                    };
                    if !connector.wake_agent(tab, prompt) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                    connector.wake_agent(tab, "\r");
                }
            }
        });
}

/// Asks the window process connected to the server at `socket`, if there is one, to open
/// a window, and returns whether it will. Any other answer, or none, means there is no
/// window process to ask.
pub fn request_window(
    socket: &Path,
    path: Option<String>,
    session: Option<u64>,
    kind: WindowKind,
) -> bool {
    let Ok(stream) = connect(socket) else {
        return false;
    };
    let Ok(mut client) = Client::greet(stream, Attach::Control, Capabilities::default()) else {
        return false;
    };
    if client
        .send(Request::OpenWindow {
            path,
            session,
            kind,
        })
        .is_err()
    {
        return false;
    }
    loop {
        match client.receive(ASKING) {
            Ok(ServerMessage::Message { .. }) => return true,
            Ok(ServerMessage::Error { .. } | ServerMessage::Closed { .. }) | Err(_) => {
                return false;
            }
            Ok(_) => {}
        }
    }
}

/// Asks the server at `socket` to show an agent's terminal in an open editor window, and
/// returns why not if it cannot.
pub fn request_terminal(socket: &Path, tab: &str) -> Result<(), String> {
    let stream = connect(socket).map_err(|error| error.to_string())?;
    let mut client = Client::greet(stream, Attach::Control, Capabilities::default())
        .map_err(|error| error.to_string())?;
    client
        .send(Request::JumpTerminal {
            tab: tab.to_owned(),
        })
        .map_err(|error| error.to_string())?;
    loop {
        match client.receive(ASKING) {
            Ok(ServerMessage::Message { .. }) => return Ok(()),
            Ok(ServerMessage::Error { text, .. }) => return Err(text),
            Ok(ServerMessage::Closed { .. }) => return Err("the server closed".to_owned()),
            Err(error) => return Err(error.to_string()),
            Ok(_) => {}
        }
    }
}

/// Asks the server at `socket` to start a coding agent in a terminal and show it. Returns
/// what the server says, such as the buffer it started in.
pub fn request_agent_terminal(
    socket: &Path,
    title: &str,
    program: &str,
    args: Vec<String>,
    directory: &Path,
    host: &str,
    board: &str,
) -> Result<String, String> {
    let stream = connect(socket).map_err(|error| error.to_string())?;
    let mut client = Client::greet(stream, Attach::Control, Capabilities::default())
        .map_err(|error| error.to_string())?;
    client
        .send(Request::AgentTerminal {
            title: title.to_owned(),
            program: program.to_owned(),
            args,
            directory: directory.display().to_string(),
            host: host.to_owned(),
            board: board.to_owned(),
        })
        .map_err(|error| error.to_string())?;
    let patience = if board.is_empty() { ASKING } else { REACHING };
    loop {
        match client.receive(patience) {
            Ok(ServerMessage::Message { text }) => return Ok(text),
            Ok(ServerMessage::Error { text, .. }) => return Err(text),
            Ok(ServerMessage::Closed { .. }) => return Err("the server closed".to_owned()),
            Err(error) => return Err(error.to_string()),
            Ok(_) => {}
        }
    }
}

/// The directory a variable names. A relative path would depend on where the server
/// happened to be started, so it counts for nothing.
fn directory(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The user's init file: `init.scm` in `VYNE_CONFIG_DIR`, else in `vyne` under
/// `XDG_CONFIG_HOME`, else under `~/.config`. None if `VYNE_NO_INIT` is set to
/// anything, the way to start when the file leaves the editor unusable.
pub(crate) fn init_file() -> Option<PathBuf> {
    if set("VYNE_NO_INIT") {
        return None;
    }
    Some(config_directory()?.join("init.scm"))
}

/// Where the user's own files for Vyne are.
pub(crate) fn config_directory() -> Option<PathBuf> {
    directory("VYNE_CONFIG_DIR")
        .or_else(|| Some(directory("XDG_CONFIG_HOME")?.join("vyne")))
        .or_else(|| Some(directory("HOME")?.join(".config/vyne")))
}

/// Whether a variable is set to anything.
fn set(variable: &str) -> bool {
    env::var_os(variable).is_some_and(|value| !value.is_empty())
}

/// Whether nothing of the user's is to be loaded, packages nor init file, the way to
/// start when a package leaves the editor unusable.
fn safe_start() -> bool {
    set("VYNE_SAFE")
}

/// The lockfile beside the init file, and the store among the user's data.
pub(crate) fn packages() -> Option<Packages> {
    Some(Packages {
        lock: config_directory()?.join("packages.lock"),
        store: data_directory()?.join("packages"),
        safe: safe_start(),
    })
}

/// What a first init file holds: the basic settings at their defaults.
const STARTER: &str = include_str!("starter-init.scm");

/// Writes a first [init file](init_file) for the user to change, if there is nothing
/// where it goes and init files are not turned off. Returns where it was written.
pub fn write_starter_init() -> io::Result<Option<PathBuf>> {
    match init_file() {
        Some(path) => Ok(write_starter(&path)?.then_some(path)),
        None => Ok(None),
    }
}

/// Whether the file was written. Nothing already there is touched.
fn write_starter(path: &Path) -> io::Result<bool> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    file.write_all(STARTER.as_bytes())?;
    Ok(true)
}

/// Connects to the server at `socket`. If none is there, starts one first by running
/// `program server --socket PATH`, where `program` must call [`serve`] for that.
pub fn connect_or_start(socket: &Path, program: &Path) -> Result<UnixStream, String> {
    let failed = |what: &str, error: io::Error| format!("{what}: {error}");
    match connect(socket) {
        Ok(_) if safe_start() => {
            return Err(
                "a server is already running, with your packages loaded: run `vyne stop` \
                 first (--force loses unsaved changes), then start again with VYNE_SAFE set"
                    .to_owned(),
            );
        }
        Ok(stream) => return Ok(stream),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) => {}
        Err(error) => return Err(failed("cannot connect", error)),
    }
    // The server says what goes wrong here, once nobody sees its terminal. Its
    // directory does not exist the first time, and the server must make it.
    let log = socket.with_extension("log");
    let log_file = socket
        .parent()
        .filter(|directory| directory.is_dir())
        .and_then(|_| {
            let mut options = OpenOptions::new();
            options.create(true).append(true).mode(0o600);
            options.open(&log).ok()
        });
    // The server runs the user's programs, so it needs what their shell sets up.
    let environment = crate::shell::environment().unwrap_or_else(|why| {
        if let Some(mut log) = log_file.as_ref() {
            let _ = writeln!(log, "vyne: {why}");
        }
        Vec::new()
    });
    let start = || {
        Command::new(program)
            .envs(environment.iter().map(|(name, value)| (name, value)))
            .arg("server")
            .arg("--socket")
            .arg(socket)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(
                log_file
                    .as_ref()
                    .and_then(|file| file.try_clone().ok())
                    .map_or_else(Stdio::null, Stdio::from),
            )
            // So that interrupting this program leaves the server running.
            .process_group(0)
            .spawn()
            .map_err(|error| failed("cannot start a server", error))
    };
    let mut server = start()?;
    let mut started = Instant::now();
    let deadline = Instant::now() + STARTING;
    loop {
        // Seen before connecting, so that no server is missed that this one made
        // way for.
        let exited = server.try_wait().ok().flatten();
        let taken = exited.is_some_and(|status| status.code() == Some(TAKEN.into()));
        let gave_up = exited.is_some() && !taken;
        if let Ok(stream) = connect(socket) {
            return Ok(stream);
        }
        // The server that had the socket may have been on its way out.
        if taken && started.elapsed() >= AGAIN && Instant::now() <= deadline {
            server = start()?;
            started = Instant::now();
        }
        if gave_up || Instant::now() > deadline {
            let _ = server.kill();
            let name = program
                .file_name()
                .map_or_else(|| "vyne".into(), |name| name.to_string_lossy());
            return Err(format!(
                "no server answered at {}; see {} or run `{name} server`",
                socket.display(),
                log.display(),
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// The arguments of an agent's command: its model, if one was chosen (Claude Code, Codex and
/// OpenCode all take `--model`), then the first prompt, which OpenCode must have named: a bare
/// word is a folder to it.
pub fn agent_args(program: &str, model: Option<&str>, prompt: &str) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(model) = model.filter(|m| !m.is_empty()) {
        args.extend(["--model".to_owned(), model.to_owned()]);
    }
    if program == "opencode" {
        args.push("--prompt".to_owned());
    }
    args.push(prompt.to_owned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_init_file_is_written_and_never_over_another() {
        let name = format!("vyne-starter-{}", std::process::id());
        let directory = env::temp_dir().join(name);
        let path = directory.join("vyne/init.scm");
        assert!(write_starter(&path).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), STARTER);
        fs::write(&path, "mine").unwrap();
        assert!(!write_starter(&path).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn an_agent_is_given_its_model_before_its_prompt() {
        assert_eq!(agent_args("claude", None, "go"), ["go"]);
        assert_eq!(agent_args("codex", Some(""), "go"), ["go"]);
        assert_eq!(
            agent_args("claude", Some("opus"), "go"),
            ["--model", "opus", "go"]
        );
        assert_eq!(
            agent_args("opencode", Some("a/b"), "go"),
            ["--model", "a/b", "--prompt", "go"]
        );
    }
}
