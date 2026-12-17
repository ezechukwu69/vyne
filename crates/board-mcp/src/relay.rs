//! The stdio relay: the process an agent starts as its MCP server. It forwards tool calls
//! to the engine's socket, which it starts if none runs, and keeps the agent's session
//! alive with heartbeats for as long as the agent's connection (this process) lives.

use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use board_ipc::Client;
use serde_json::{Value, json};

use crate::{Backend, Server};

/// The longest message read from the agent, in bytes.
const MAX_LINE: u64 = 4 * 1024 * 1024;

/// How often the engine is asked for if it was just started.
const POLL: Duration = Duration::from_millis(50);

/// Makes a connection to the engine, starting it if need be.
pub type Connect = Arc<dyn Fn() -> Result<Client, String> + Send + Sync>;

/// Connects to the engine at `socket`; with none there, runs `start` and waits up to
/// `patience` for it to listen. `start` must not wait for the engine.
pub fn connect_starting(
    socket: &Path,
    start: &dyn Fn() -> io::Result<()>,
    patience: Duration,
) -> Result<Client, String> {
    let gone = |error: &board_ipc::Error| {
        matches!(error, board_ipc::Error::Io(io) if matches!(
            io.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        ))
    };
    match Client::connect(socket) {
        Ok(client) => return Ok(client),
        Err(error) if gone(&error) => {}
        Err(error) => return Err(error.to_string()),
    }
    start().map_err(|error| format!("cannot start the engine: {error}"))?;
    let deadline = Instant::now() + patience;
    loop {
        match Client::connect(socket) {
            Ok(client) => return Ok(client),
            Err(error) if gone(&error) && Instant::now() < deadline => thread::sleep(POLL),
            Err(error) if gone(&error) => {
                return Err("the engine did not start in time".to_owned());
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

/// The backend of `vyne mcp`.
pub struct Relay {
    connect: Connect,
    client: Option<Client>,
    /// The session `sync_start` made, 0 before it.
    session: Arc<AtomicI64>,
    stopping: Arc<AtomicBool>,
    heartbeats: bool,
    /// What `sync_start` is told when its caller says nothing.
    cwd: String,
    project: Option<String>,
    /// What `sync_start` says of where the agent runs, when its caller does not.
    origin: Option<String>,
    /// The Vyne terminal tab, told with the origin.
    tab: Option<String>,
    /// The agent run the engine started this agent as: `VYNE_BOARD_RUN`.
    run: Option<i64>,
}

impl Relay {
    /// Sessions of this relay are of `origin` (`vyne_terminal` in a Vyne terminal).
    pub fn with_tab(mut self, tab: Option<String>) -> Self {
        self.tab = tab;
        self
    }

    /// Sessions of this relay are of the agent run `run` (M52).
    pub fn with_run(mut self, run: Option<i64>) -> Self {
        self.run = run;
        self
    }

    pub fn with_origin(mut self, origin: Option<String>) -> Self {
        self.origin = origin;
        self
    }

    pub fn new(connect: Connect, cwd: String, project: Option<String>) -> Self {
        Self {
            connect,
            client: None,
            session: Arc::new(AtomicI64::new(0)),
            stopping: Arc::new(AtomicBool::new(false)),
            heartbeats: false,
            cwd,
            project,
            origin: None,
            tab: None,
            run: None,
        }
    }

    fn send(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        for attempt in 0..2 {
            if self.client.is_none() {
                self.client = Some((self.connect)()?);
            }
            let client = self.client.as_mut().ok_or("no engine")?;
            match client.call(tool, args.clone()) {
                Err(board_ipc::Error::Failed(why)) => return Err(why),
                // The connection broke: the engine restarted, or went. Once more, afresh.
                Err(error @ (board_ipc::Error::Io(_) | board_ipc::Error::Bad(_))) => {
                    self.client = None;
                    if attempt == 1 {
                        return Err(format!("the engine is not answering: {error}"));
                    }
                }
                Err(error) => return Err(error.to_string()),
                Ok(value) => return Ok(value),
            }
        }
        Err("the engine is not answering".to_owned())
    }

    fn start_heartbeats(&mut self, every: Duration) {
        if std::mem::replace(&mut self.heartbeats, true) {
            return;
        }
        let (connect, session, stopping) = (
            Arc::clone(&self.connect),
            Arc::clone(&self.session),
            Arc::clone(&self.stopping),
        );
        // Its own connection: the agent's calls never wait behind a heartbeat.
        let _ = thread::Builder::new()
            .name("board-heartbeat".to_owned())
            .spawn(move || {
                let mut client: Option<Client> = None;
                loop {
                    let napping = Instant::now() + every;
                    while Instant::now() < napping {
                        if stopping.load(Ordering::Acquire) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    if client.is_none() {
                        client = connect().ok();
                    }
                    let id = session.load(Ordering::Acquire);
                    if let Some(open) = client.as_mut()
                        && open
                            .call("board.heartbeat", json!({ "session_id": id }))
                            .is_err()
                    {
                        // An engine that restarted does not know the session: the next
                        // call of the agent says so, and it starts another.
                        client = None;
                    }
                }
            });
    }
}

impl Backend for Relay {
    fn call(&mut self, tool: &str, mut args: Value) -> Result<Value, String> {
        if tool == "sync_start" {
            args["cwd"] = args.get("cwd").cloned().unwrap_or(json!(self.cwd));
            if let Some(project) = &self.project {
                args["project"] = args.get("project").cloned().unwrap_or(json!(project));
            }
            // Only the relay knows where it runs: an agent's own claim of an origin (of the
            // orchestrator's, say) is not believed.
            if let Some(fields) = args.as_object_mut() {
                fields.remove("origin");
                fields.remove("tab");
                fields.remove("run");
            }
            if let Some(run) = self.run {
                args["run"] = json!(run);
            }
            if let Some(origin) = &self.origin {
                args["origin"] = json!(origin);
                if let Some(tab) = &self.tab {
                    args["tab"] = json!(tab);
                }
            }
            let started = self.send(tool, &args)?;
            if let Some(id) = started["session_id"].as_i64() {
                self.session.store(id, Ordering::Release);
                let secs = started["heartbeat_every_secs"].as_u64().unwrap_or(15);
                self.start_heartbeats(Duration::from_secs(secs.clamp(1, 60)));
            }
            return Ok(started);
        }
        match self.session.load(Ordering::Acquire) {
            0 => Err("call sync_start first".to_owned()),
            id => {
                args["session_id"] = json!(id);
                self.send(tool, &args)
            }
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let id = self.session.load(Ordering::Acquire);
        // So that what the agent held is free at once, not when its lease lapses. On the
        // connection there is: leaving never starts an engine.
        if id != 0
            && let Some(client) = self.client.as_mut()
        {
            let _ = client.call("board.end_session", json!({ "session_id": id }));
        }
    }
}

/// Serves the agent on `input` and `output` until it closes `input`.
pub fn serve<B: Backend>(
    server: &mut Server<B>,
    input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let mut input = input;
    loop {
        let mut line = String::new();
        let read = input.by_ref().take(MAX_LINE).read_line(&mut line)?;
        if read == 0 {
            return Ok(());
        }
        if !line.ends_with('\n') && read as u64 >= MAX_LINE {
            // Cannot be answered without reading the rest; stop rather than guess.
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a message too long",
            ));
        }
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(line.trim_end()) {
            output.write_all(reply.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

/// The directory the relay was started in, as text.
pub fn current_directory() -> String {
    std::env::current_dir()
        .ok()
        .map(PathBuf::into_os_string)
        .and_then(|path| path.into_string().ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// An engine that remembers what it was asked.
    #[derive(Default)]
    struct Spy(Mutex<Vec<(String, Value)>>);

    impl board_ipc::Engine for Spy {
        fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
            self.0.lock().unwrap().push((tool.to_owned(), args));
            match tool {
                "sync_start" => Ok(json!({ "session_id": 42, "heartbeat_every_secs": 1 })),
                "claim" => Err("held".to_owned()),
                _ => Ok(json!({})),
            }
        }

        fn status(&self) -> board_ipc::Status {
            board_ipc::Status {
                pid: 1,
                sessions: 0,
                needs_you: 0,
                paused: false,
            }
        }
    }

    #[test]
    fn the_relay_adds_what_the_agent_does_not_know_and_frees_its_cards_on_leaving() {
        let directory = std::env::temp_dir().join(format!("board-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let socket = directory.join("b.sock");
        let spy = Arc::new(Spy::default());
        let _listening = board_ipc::listen_with(&socket, spy.clone()).unwrap();

        let path = socket.clone();
        let connect: Connect = Arc::new(move || Client::connect(&path).map_err(|e| e.to_string()));
        let mut relay = Relay::new(connect, "/work".to_owned(), Some("/p".to_owned()));
        assert_eq!(
            relay.call("claim", json!({"card_id": 1})),
            Err("call sync_start first".to_owned())
        );
        // A run the agent names itself is not believed: only `VYNE_BOARD_RUN` is.
        relay
            .call("sync_start", json!({"agent": "claude", "run": 7}))
            .unwrap();
        assert_eq!(
            relay.call("claim", json!({"card_id": 1})),
            Err("held".to_owned())
        );
        drop(relay);

        let calls = spy.0.lock().unwrap().clone();
        assert_eq!(calls[0].0, "sync_start");
        assert_eq!(
            calls[0].1,
            json!({"agent": "claude", "cwd": "/work", "project": "/p"})
        );
        assert_eq!(
            calls[1],
            ("claim".to_owned(), json!({"card_id": 1, "session_id": 42}))
        );
        assert_eq!(calls.last().unwrap().0, "board.end_session");

        let path = socket.clone();
        let connect: Connect = Arc::new(move || Client::connect(&path).map_err(|e| e.to_string()));
        let mut hosted = Relay::new(connect, "/work".to_owned(), None).with_run(Some(3));
        hosted
            .call("sync_start", json!({"agent": "claude", "run": 7}))
            .unwrap();
        drop(hosted);
        let calls = spy.0.lock().unwrap().clone();
        let started = calls.iter().rev().find(|(tool, _)| tool == "sync_start");
        assert_eq!(started.unwrap().1["run"], 3);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn an_engine_that_is_not_there_is_started_once_and_waited_for() {
        let directory =
            std::env::temp_dir().join(format!("board-mcp-start-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let socket = directory.join("b.sock");
        let starts = std::sync::atomic::AtomicUsize::new(0);
        let listening = Mutex::new(None);
        let start = || {
            starts.fetch_add(1, Ordering::SeqCst);
            *listening.lock().unwrap() = Some(board_ipc::listen(&socket)?);
            Ok(())
        };
        let mut client = connect_starting(&socket, &start, Duration::from_secs(5)).unwrap();
        assert!(client.status().is_ok());
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        // Already there: not started again.
        connect_starting(&socket, &start, Duration::from_secs(5)).unwrap();
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        // One that never comes is given up on.
        drop(listening.lock().unwrap().take());
        let never = || Ok(());
        let said = connect_starting(&socket, &never, Duration::from_millis(200));
        assert!(said.is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn lines_are_read_and_answered_until_the_agent_closes_its_end() {
        struct Echo;
        impl Backend for Echo {
            fn call(&mut self, _: &str, args: Value) -> Result<Value, String> {
                Ok(args)
            }
        }
        let mut server = Server::new(Echo);
        let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n";
        let mut output = Vec::new();
        serve(&mut server, &input[..], &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
    }
}
