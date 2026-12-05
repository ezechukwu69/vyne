//! One running ACP agent: its process, the connection, the version it settled on and
//! everything the editor shows of it. [`Agent::spawn`] starts a program; [`Agent::connect`]
//! takes any pair of streams, which is how the tests run fake agents.
//!
//! Threads: one reads the agent's output (`rpc`), one handles what it sends ([`dispatch`]),
//! one waits for each prompt's answer. The editor reads state by [`Agent::with`] and acts
//! with the methods; it never waits for the agent.

use std::collections::HashMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::hunks::Hunk;
use crate::model::{
    Answer, Ask, AskKind, Entry, FileAsk, PermissionOption, Role, State, Turn, short,
};
use crate::remote::{Remote, in_folder, under};
use crate::rpc::{Inbound, Rpc, RpcError};
use crate::terminals::{Terminal, Terminals};
use crate::version::{Refused, Version, initialize_params, settle};
use crate::{v1, v2};

const INIT: Duration = Duration::from_secs(60);
const CALL: Duration = Duration::from_secs(30);

/// What starts an agent, and whether to ask for version 2 of the protocol.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Ask for version 2. v2 is a Preview of the protocol, so this is a setting.
    pub v2: bool,
}

pub use board_core::McpServer;

#[derive(Clone, Debug)]
pub struct Options {
    /// The project: where the session works, and the root files are served under.
    pub cwd: PathBuf,
    /// Serve v1's `fs/*` and `terminal/*`. A headless run says no.
    pub files: bool,
    /// Nobody can be asked: every question is refused, and said so.
    pub headless: bool,
    pub mcp: Vec<McpServer>,
    /// Write files that were accepted straight away. The editor says no and takes the writes
    /// (`Agent::take_writes`) so that they land in buffers as the agent's own undo step.
    pub write_through: bool,
    /// The machine the agent runs on, when not this one: `cwd` is a folder there, and the
    /// files and commands it asks for are read, written and run there.
    pub remote: Option<Remote>,
}

impl Options {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            files: true,
            headless: false,
            mcp: Vec::new(),
            write_through: true,
            remote: None,
        }
    }

    /// The text of a file, here or on the remote.
    fn read(&self, path: &Path) -> std::io::Result<String> {
        match &self.remote {
            Some(remote) => remote.read(&path.display().to_string()),
            None => std::fs::read_to_string(path),
        }
    }

    /// Writes a file, here or on the remote.
    fn write(&self, path: &Path, text: &str) -> std::io::Result<()> {
        match &self.remote {
            Some(remote) => remote.write(&path.display().to_string(), text),
            None => std::fs::write(path, text),
        }
    }
}

/// A file the user accepted hunks of, waiting to be put where the agent wrote it.
#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    pub id: u64,
    pub path: String,
    pub text: String,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// Unsaved buffers' text by path, which the agent reads instead of the disk.
    overlay: Mutex<HashMap<String, String>>,
    /// Accepted hunks of files a permission was given for, by path, for the write that follows.
    grants: Mutex<HashMap<String, Vec<Hunk>>>,
    /// Commands allowed for the rest of the session, by their first word.
    always: Mutex<Vec<String>>,
    /// Allowed once by an answer to a question about running something.
    credit: AtomicU64,
    terminals: Mutex<Terminals>,
    writes: Mutex<Vec<(Write, Value)>>,
    next_write: AtomicU64,
    /// What the agent printed on its standard error, the end of it.
    stderr: Arc<Mutex<String>>,
    prompts: AtomicU64,
}

pub struct Agent {
    shared: Arc<Shared>,
    rpc: Arc<Rpc>,
    child: Mutex<Option<Child>>,
    pub version: Version,
    pub options: Options,
    pub config: Config,
    can_load: bool,
    pub pid: Option<u32>,
    /// When it was started, for how long it has run.
    pub started: std::time::Instant,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why an agent could not be started.
#[derive(Debug)]
pub enum StartError {
    Spawn(String),
    Refused(Refused),
    Session(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spawn(why) => write!(f, "{why}"),
            Self::Refused(why) => write!(f, "{why}"),
            Self::Session(why) => write!(f, "The agent would not start a session: {why}"),
        }
    }
}

impl Agent {
    /// Starts the program and talks to it.
    pub fn spawn(config: &Config, options: Options) -> Result<Agent, StartError> {
        let mut command = match &options.remote {
            // No terminal, so the agent's output is the protocol and nothing else.
            Some(remote) => remote.command(
                false,
                true,
                &in_folder(
                    &options.cwd.display().to_string(),
                    &config.command,
                    &config.args,
                    &config.env,
                ),
            ),
            None => {
                let mut command = Command::new(&config.command);
                command
                    .args(&config.args)
                    .envs(config.env.iter().map(|(n, v)| (n, v)))
                    .current_dir(&options.cwd);
                command
            }
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| StartError::Spawn(format!("Cannot start {}: {e}", config.command)))?;
        let pid = child.id();
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = (stdin, stdout, stderr) else {
            return Err(StartError::Spawn(
                "The agent's streams could not be opened".to_owned(),
            ));
        };
        let shared_stderr: Arc<Mutex<String>> = Arc::default();
        let tail = Arc::clone(&shared_stderr);
        thread::spawn(move || {
            use std::io::BufRead;
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut tail = lock(&tail);
                tail.push_str(&line);
                tail.push('\n');
                if tail.len() > 4096 {
                    let cut = tail.len() - 3072;
                    let at = (cut..tail.len())
                        .find(|i| tail.is_char_boundary(*i))
                        .unwrap_or(cut);
                    tail.drain(..at);
                }
            }
        });
        let mut agent = Self::connect(
            BufReader::new(stdout),
            stdin,
            config,
            options,
            Some(shared_stderr),
        )?;
        *lock(&agent.child) = Some(child);
        agent.pid = Some(pid);
        Ok(agent)
    }

    /// Talks to an agent over these streams.
    pub fn connect(
        input: impl std::io::BufRead + Send + 'static,
        output: impl std::io::Write + Send + 'static,
        config: &Config,
        options: Options,
        stderr: Option<Arc<Mutex<String>>>,
    ) -> Result<Agent, StartError> {
        let (rpc, inbound) = Rpc::start(input, output);
        let asked = if config.v2 { Version::V2 } else { Version::V1 };
        let answer = rpc.request(
            "initialize",
            initialize_params(asked, options.files && !options.headless),
            INIT,
        );
        let (version, answer) = settle(asked, answer).map_err(StartError::Refused)?;
        let mut state = State::new(version);
        let info = match version {
            Version::V1 => &answer["agentInfo"],
            Version::V2 => &answer["info"],
        };
        state.agent = [
            info["title"].as_str().or(info["name"].as_str()),
            info["version"].as_str(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        if state.agent.is_empty() {
            state.agent = config.name.clone();
        }
        state.auth_methods = answer["authMethods"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let id = m["methodId"].as_str().or(m["id"].as_str())?;
                Some((id.to_owned(), m["name"].as_str().unwrap_or(id).to_owned()))
            })
            .collect();
        let can_load = version == Version::V2
            || answer["agentCapabilities"]["loadSession"].as_bool() == Some(true);
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            changed: Condvar::new(),
            overlay: Mutex::default(),
            grants: Mutex::default(),
            always: Mutex::default(),
            credit: AtomicU64::new(0),
            terminals: Mutex::default(),
            writes: Mutex::default(),
            next_write: AtomicU64::new(1),
            stderr: stderr.unwrap_or_default(),
            prompts: AtomicU64::new(1),
        });
        let agent = Agent {
            shared: Arc::clone(&shared),
            rpc: Arc::clone(&rpc),
            child: Mutex::new(None),
            version,
            options: options.clone(),
            config: config.clone(),
            can_load,
            pid: None,
            started: std::time::Instant::now(),
        };
        let roots = vec![options.cwd.clone()];
        let ctx = Ctx {
            shared,
            rpc,
            version,
            options,
            roots,
        };
        thread::Builder::new()
            .name("acp-dispatch".into())
            .spawn(move || dispatch(&ctx, &inbound))
            .map_err(|e| StartError::Spawn(e.to_string()))?;
        Ok(agent)
    }

    /// Starts a session in the project's folder.
    pub fn new_session(&self) -> Result<(), StartError> {
        let cwd = self.options.cwd.display().to_string();
        let mcp = self.mcp_json();
        let params = match self.version {
            Version::V1 => v1::new_session_params(&cwd, &mcp),
            Version::V2 => v2::new_session_params(&cwd, &mcp),
        };
        match self.rpc.request("session/new", params, INIT) {
            Ok(answer) => {
                let mut state = self.state();
                match self.version {
                    Version::V1 => v1::read_session(&mut state, &answer),
                    Version::V2 => v2::read_session(&mut state, &answer),
                }
                state.turn = Turn::Idle(None);
                drop(state);
                self.shared.changed.notify_all();
                Ok(())
            }
            Err(error) => Err(StartError::Session(error.to_string())),
        }
    }

    /// Brings a session back: `session/load` on v1, `session/resume` replaying from the start on v2.
    pub fn resume(&self, session: &str) -> Result<(), String> {
        if !self.can_load {
            return Err("This agent cannot load an earlier session".to_owned());
        }
        let cwd = self.options.cwd.display().to_string();
        let mcp = self.mcp_json();
        let (method, params) = match self.version {
            Version::V1 => ("session/load", v1::load_params(session, &cwd, &mcp)),
            Version::V2 => ("session/resume", v2::resume_params(session, &cwd, &mcp)),
        };
        {
            let mut state = self.state();
            state.entries.clear();
            state.session_id = session.to_owned();
        }
        let answer = self
            .rpc
            .request(method, params, INIT)
            .map_err(|e| e.to_string())?;
        let mut state = self.state();
        match self.version {
            Version::V1 => v1::read_session(&mut state, &answer),
            Version::V2 => v2::read_session(&mut state, &answer),
        }
        state.session_id = session.to_owned();
        state.turn = Turn::Idle(None);
        state.touch();
        Ok(())
    }

    fn mcp_json(&self) -> Vec<Value> {
        self.options
            .mcp
            .iter()
            .map(|s| match self.version {
                Version::V1 => v1::mcp_server(&s.name, &s.command, &s.args, &s.env),
                Version::V2 => v2::mcp_server(&s.name, &s.command, &s.args, &s.env),
            })
            .collect()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.shared.state)
    }

    /// Reads the state the editor shows.
    pub fn with<R>(&self, read: impl FnOnce(&State) -> R) -> R {
        read(&self.state())
    }

    /// The text and name of a command that has run in a terminal of this agent: what a tool
    /// call that names one shows.
    pub fn terminal_output(&self, id: &str) -> Option<String> {
        lock(&self.shared.terminals).get(id).map(|t| t.output().0)
    }

    /// Replaces the unsaved buffers the agent reads (`fs/read_text_file`) in place of files.
    pub fn set_overlay(&self, buffers: HashMap<String, String>) {
        // This machine's buffers are not the remote's files, even at the same path.
        if self.options.remote.is_some() {
            return;
        }
        *lock(&self.shared.overlay) = buffers;
    }

    /// Sends a prompt. Attachments are a path and its text, put before the words.
    pub fn prompt(&self, text: &str, attachments: &[(String, String)]) -> Result<(), String> {
        {
            let state = self.state();
            if matches!(state.turn, Turn::Ended(_)) {
                return Err("The agent has stopped. Start it again".to_owned());
            }
            if matches!(state.turn, Turn::Running | Turn::NeedsYou) {
                return Err("The agent is working; stop it first or wait".to_owned());
            }
        }
        let mut blocks: Vec<Value> = attachments
            .iter()
            .map(|(path, body)| json!({"type": "text", "text": format!("{path}:\n```\n{body}\n```")}))
            .collect();
        blocks.push(json!({"type": "text", "text": text}));
        let (session, version) = (self.with(|s| s.session_id.clone()), self.version);
        let n = self.shared.prompts.fetch_add(1, Ordering::Relaxed);
        {
            let mut state = self.state();
            let shown = if attachments.is_empty() {
                text.to_owned()
            } else {
                format!(
                    "{text}\n[{}]",
                    attachments
                        .iter()
                        .map(|a| a.0.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            state.message(Role::User, &format!("vyne-{n}"), &shown, true);
            state.turn = Turn::Running;
        }
        let params = match version {
            Version::V1 => v1::prompt_params(&session, blocks),
            Version::V2 => v2::prompt_params(&session, blocks, &format!("vyne-prompt-{n}")),
        };
        let answer = self.rpc.call("session/prompt", params);
        let shared = Arc::clone(&self.shared);
        let rpc = Arc::clone(&self.rpc);
        thread::spawn(move || {
            let result = answer
                .recv()
                .unwrap_or_else(|_| Err(RpcError::new(RpcError::GONE, "no answer")));
            // The updates before the answer must be applied before the answer ends the turn.
            rpc.flush(Duration::from_secs(5));
            let mut state = lock(&shared.state);
            match (result, version) {
                // The answer ends the turn on v1 ...
                (Ok(answer), Version::V1) => {
                    state.turn = Turn::Idle(Some(v1::stop_reason(&answer)))
                }
                // ... and on v2 only says it was taken: the idle state update ends it.
                (Ok(_), Version::V2) => {}
                (Err(error), _) => {
                    if !matches!(state.turn, Turn::Ended(_)) {
                        state.turn = Turn::Idle(Some("error".to_owned()));
                    }
                    state.note(format!("The prompt failed: {error}"));
                }
            }
            state.touch();
            drop(state);
            shared.changed.notify_all();
        });
        Ok(())
    }

    /// Stops what the agent is doing. Questions waiting are answered as cancelled, as the
    /// protocol says to.
    pub fn cancel(&self) {
        let (session, asks) = {
            let mut state = self.state();
            let asks: Vec<Ask> = std::mem::take(&mut state.asks);
            state.touch();
            (state.session_id.clone(), asks)
        };
        for ask in asks {
            self.cancel_ask(&ask);
        }
        let _ = self
            .rpc
            .notify("session/cancel", json!({"sessionId": session}));
        self.shared.changed.notify_all();
    }

    fn cancel_ask(&self, ask: &Ask) {
        match ask.kind {
            AskKind::Permission { .. } => {
                let _ = self.rpc.respond(
                    &ask.rpc_id,
                    Ok(json!({"outcome": {"outcome": "cancelled"}})),
                );
            }
            AskKind::Write | AskKind::Command { .. } => {
                let _ = self
                    .rpc
                    .respond(&ask.rpc_id, Err(RpcError::new(-32800, "cancelled")));
            }
        }
    }

    /// v2: stops one tool call that said it can be stopped alone.
    pub fn cancel_tool(&self, id: &str) -> Result<(), String> {
        if self.version != Version::V2 {
            return Err(
                "Only ACP version 2 can stop a single tool call; stop the whole turn".to_owned(),
            );
        }
        let session = self.with(|s| s.session_id.clone());
        self.rpc
            .request(
                "tool_call/cancel",
                json!({"sessionId": session, "toolCallId": id}),
                CALL,
            )
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// v2: stops the process of one terminal that said it can be stopped.
    pub fn cancel_terminal(&self, id: &str) -> Result<(), String> {
        if self.version != Version::V2 {
            return Err("Only ACP version 2 can stop one terminal".to_owned());
        }
        let session = self.with(|s| s.session_id.clone());
        self.rpc
            .request(
                "terminal/cancel",
                json!({"sessionId": session, "terminalId": id}),
                CALL,
            )
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// Picks an option of a configuration, or a mode (which v1 keeps apart).
    pub fn set_config(&self, config: &str, value: &str) -> Result<(), String> {
        let session = self.with(|s| s.session_id.clone());
        let (method, params) = match (self.version, config) {
            (Version::V1, "mode") => (
                "session/set_mode",
                json!({"sessionId": session, "modeId": value}),
            ),
            (Version::V1, _) => (
                "session/set_config_option",
                json!({"sessionId": session, "configId": config, "value": value}),
            ),
            (Version::V2, _) => (
                "session/set_config_option",
                v2::set_config_params(&session, config, value),
            ),
        };
        let answer = self
            .rpc
            .request(method, params, CALL)
            .map_err(|e| e.to_string())?;
        let mut state = self.state();
        if let Some(option) = state.config.iter_mut().find(|o| o.id == config) {
            option.current = value.to_owned();
        }
        v1::config_options(&mut state, &answer["configOptions"]);
        state.touch();
        Ok(())
    }

    /// Signs in by one of the methods the agent named: `authenticate` on v1, `auth/login` on v2.
    pub fn login(&self, method: &str) -> Result<(), String> {
        let name = if self.version == Version::V1 {
            "authenticate"
        } else {
            "auth/login"
        };
        self.rpc
            .request(name, json!({"methodId": method}), INIT)
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// v2 only: `auth/logout`.
    pub fn logout(&self) -> Result<(), String> {
        if self.version != Version::V2 {
            return Err("Signing out is part of ACP version 2".to_owned());
        }
        self.rpc
            .request("auth/logout", json!({}), CALL)
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// Waits until the agent is idle, ended, or `limit` passes or `stop` is set. Returns the turn.
    pub fn wait_idle(&self, limit: Duration, stop: &AtomicBool) -> Turn {
        let end = Instant::now() + limit;
        let mut state = self.state();
        loop {
            if matches!(state.turn, Turn::Idle(_) | Turn::Ended(_)) || stop.load(Ordering::Relaxed)
            {
                return state.turn.clone();
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return state.turn.clone();
            }
            let wait = left.min(Duration::from_millis(100));
            state = self
                .shared
                .changed
                .wait_timeout(state, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Ends the agent: its process, its terminals, and what it waits on.
    pub fn stop(&self) {
        let asks = std::mem::take(&mut self.state().asks);
        for ask in asks {
            self.cancel_ask(&ask);
        }
        lock(&self.shared.terminals).kill_all();
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let mut state = self.state();
        if !matches!(state.turn, Turn::Ended(_)) {
            state.turn = Turn::Ended("stopped".to_owned());
        }
        state.touch();
        drop(state);
        self.shared.changed.notify_all();
    }

    // ----- Questions -----

    /// Answers a question of the whole: allow once, allow always (a command only), or deny.
    /// A question about hunks takes the answer for every hunk not yet decided.
    pub fn answer(&self, id: u64, answer: &Answer) -> Result<(), String> {
        {
            let mut state = self.state();
            let ask = state
                .asks
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or("That question is gone")?;
            let accept = *answer != Answer::Deny;
            for file in &mut ask.files {
                for decided in file.decided.iter_mut().filter(|d| d.is_none()) {
                    *decided = Some(accept);
                }
            }
        }
        self.finish(id, answer)
    }

    /// Accepts or rejects one hunk of one file. When none is left, the question is answered.
    pub fn decide(&self, id: u64, file: usize, hunk: usize, accept: bool) -> Result<(), String> {
        {
            let mut state = self.state();
            let ask = state
                .asks
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or("That question is gone")?;
            if ask.whole_only {
                return Err(
                    "This agent writes its own files, so only the whole edit can be answered"
                        .to_owned(),
                );
            }
            let slot = ask
                .files
                .get_mut(file)
                .and_then(|f| f.decided.get_mut(hunk))
                .ok_or("There is no such hunk")?;
            *slot = Some(accept);
            state.touch();
            let ask = state
                .asks
                .iter()
                .find(|a| a.id == id)
                .ok_or("That question is gone")?;
            if ask
                .files
                .iter()
                .any(|f| f.decided.iter().any(Option::is_none))
            {
                return Ok(());
            }
        }
        self.finish(id, &Answer::AllowOnce)
    }

    /// Sends what was decided to the agent, and takes the question away.
    fn finish(&self, id: u64, answer: &Answer) -> Result<(), String> {
        let ask = {
            let mut state = self.state();
            let at = state
                .asks
                .iter()
                .position(|a| a.id == id)
                .ok_or("That question is gone")?;
            let ask = state.asks.remove(at);
            let said = match answer {
                Answer::Deny => "denied",
                Answer::AllowAlways => "allowed for this session",
                Answer::AllowOnce => "allowed",
            };
            let any_hunk_kept = ask.files.iter().any(|f| f.decided.contains(&Some(true)));
            let kept = if ask.files.is_empty() {
                *answer != Answer::Deny
            } else {
                any_hunk_kept
            };
            state.entries.push(Entry::Note(format!(
                "{}: {}",
                ask.title,
                if kept || *answer == Answer::AllowAlways {
                    said
                } else {
                    "denied"
                }
            )));
            if state.asks.is_empty() && state.turn == Turn::NeedsYou {
                state.turn = Turn::Running;
            }
            state.touch();
            ask
        };
        let any_kept = ask.files.iter().any(|f| f.decided.contains(&Some(true)));
        let allowed = *answer != Answer::Deny && (ask.files.is_empty() || any_kept);
        match &ask.kind {
            AskKind::Permission { options, tool_kind } => {
                let choice = if !allowed {
                    pick(options, &["reject_once", "reject_always"])
                } else if *answer == Answer::AllowAlways {
                    pick(options, &["allow_always", "allow_once"])
                } else {
                    pick(options, &["allow_once", "allow_always"])
                };
                if allowed && *answer == Answer::AllowAlways {
                    self.remember(&ask.detail, tool_kind);
                }
                if allowed && tool_kind == "execute" {
                    self.shared.credit.fetch_add(1, Ordering::Relaxed);
                }
                if allowed {
                    for file in &ask.files {
                        let kept: Vec<Hunk> = file
                            .hunks
                            .iter()
                            .zip(&file.decided)
                            .filter(|(_, d)| **d == Some(true))
                            .map(|(h, _)| h.clone())
                            .collect();
                        lock(&self.shared.grants).insert(file.path.clone(), kept);
                    }
                }
                let outcome = match choice {
                    Some(option) => json!({"outcome": "selected", "optionId": option.id}),
                    None => json!({"outcome": "cancelled"}),
                };
                self.rpc
                    .respond(&ask.rpc_id, Ok(json!({"outcome": outcome})))
                    .map_err(|e| e.to_string())
            }
            AskKind::Write => {
                let Some(file) = ask.files.first() else {
                    return Ok(());
                };
                if !any_kept {
                    return self
                        .rpc
                        .respond(
                            &ask.rpc_id,
                            Err(RpcError::new(-32000, "The user did not accept this edit")),
                        )
                        .map_err(|e| e.to_string());
                }
                self.put(&ask.rpc_id, &file.path, file.result())
            }
            AskKind::Command { command, cwd } => {
                if !allowed {
                    return self
                        .rpc
                        .respond(
                            &ask.rpc_id,
                            Err(RpcError::new(-32000, "The user did not allow this command")),
                        )
                        .map_err(|e| e.to_string());
                }
                if *answer == Answer::AllowAlways {
                    self.remember(command, "execute");
                }
                let _ = cwd;
                // The command's parameters were kept with the question: start it now.
                self.start_terminal(&ask.rpc_id, &ask.detail)
                    .map_err(|e| e.to_string())
            }
        }
    }

    fn remember(&self, command: &str, kind: &str) {
        if kind == "execute"
            && let Some(first) = command.split_whitespace().next()
        {
            lock(&self.shared.always).push(first.to_owned());
        }
    }

    /// Writes an accepted file, or hands it to the editor to put in its buffer.
    fn put(&self, rpc_id: &Value, path: &str, text: String) -> Result<(), String> {
        if self.options.write_through {
            let done = self.options.write(Path::new(path), &text);
            lock(&self.shared.overlay).remove(path);
            return self
                .rpc
                .respond(
                    rpc_id,
                    done.map(|()| Value::Null)
                        .map_err(|e| RpcError::new(-32000, e.to_string())),
                )
                .map_err(|e| e.to_string());
        }
        let id = self.shared.next_write.fetch_add(1, Ordering::Relaxed);
        lock(&self.shared.overlay).insert(path.to_owned(), text.clone());
        lock(&self.shared.writes).push((
            Write {
                id,
                path: path.to_owned(),
                text,
            },
            rpc_id.clone(),
        ));
        Ok(())
    }

    /// The accepted writes the editor has not yet put in place. It answers each with `wrote`.
    pub fn take_writes(&self) -> Vec<Write> {
        lock(&self.shared.writes)
            .iter()
            .map(|(w, _)| w.clone())
            .collect()
    }

    /// The files the agent has changed itself (v2) since the last call.
    pub fn take_changed(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.shared.state).changed)
    }

    /// The editor has put (or failed to put) a write in place: tells the agent.
    pub fn wrote(&self, id: u64, result: Result<(), String>) {
        let mut writes = lock(&self.shared.writes);
        if let Some(at) = writes.iter().position(|(w, _)| w.id == id) {
            let (_, rpc_id) = writes.remove(at);
            let _ = self.rpc.respond(
                &rpc_id,
                result
                    .map(|()| Value::Null)
                    .map_err(|e| RpcError::new(-32000, e)),
            );
        }
    }

    fn start_terminal(&self, rpc_id: &Value, params: &str) -> Result<(), RpcError> {
        // The question kept the request's parameters as text.
        let params: Value = serde_json::from_str(params).unwrap_or(Value::Null);
        let ctx = self.ctx();
        create_terminal(&ctx, rpc_id, &params)
    }

    fn ctx(&self) -> Ctx {
        Ctx {
            shared: Arc::clone(&self.shared),
            rpc: Arc::clone(&self.rpc),
            version: self.version,
            options: self.options.clone(),
            roots: vec![self.options.cwd.clone()],
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.stop();
    }
}

fn pick<'a>(options: &'a [PermissionOption], kinds: &[&str]) -> Option<&'a PermissionOption> {
    kinds
        .iter()
        .find_map(|kind| options.iter().find(|o| o.kind == *kind))
}

// ----- What the agent sends -----

struct Ctx {
    shared: Arc<Shared>,
    rpc: Arc<Rpc>,
    version: Version,
    options: Options,
    roots: Vec<PathBuf>,
}

fn dispatch(ctx: &Ctx, inbound: &Receiver<Inbound>) {
    for message in inbound {
        match message {
            Inbound::Notification { method, params } => {
                if method == "session/update" {
                    let mut state = lock(&ctx.shared.state);
                    match ctx.version {
                        Version::V1 => v1::update(&mut state, &params),
                        Version::V2 => v2::update(&mut state, &params),
                    }
                    drop(state);
                    ctx.shared.changed.notify_all();
                }
            }
            Inbound::Request { id, method, params } => {
                let result = request(ctx, &id, &method, &params);
                if let Some(result) = result {
                    let _ = ctx.rpc.respond(&id, result);
                }
                ctx.shared.changed.notify_all();
            }
            Inbound::Flush(done) => {
                let _ = done.send(());
            }
            Inbound::Closed(why) => {
                let tail = lock(&ctx.shared.stderr).trim().to_owned();
                let mut state = lock(&ctx.shared.state);
                state.asks.clear();
                let said = if tail.is_empty() {
                    why
                } else {
                    format!("{why}: {}", short(&tail, 400))
                };
                if !matches!(state.turn, Turn::Ended(_)) {
                    state.turn = Turn::Ended(said);
                }
                state.touch();
                drop(state);
                lock(&ctx.shared.terminals).kill_all();
                ctx.shared.changed.notify_all();
                return;
            }
        }
    }
}

/// Handles one request. `None` when the answer comes later, from a question answered.
fn request(ctx: &Ctx, id: &Value, method: &str, params: &Value) -> Option<Result<Value, RpcError>> {
    let not_found = || {
        Some(Err(RpcError::new(
            RpcError::METHOD_NOT_FOUND,
            format!("{method} is not served here"),
        )))
    };
    match method {
        "session/request_permission" => permission(ctx, id, params),
        "fs/read_text_file" if ctx.version == Version::V1 && served(ctx) => {
            Some(read_file(ctx, params))
        }
        "fs/write_text_file" if ctx.version == Version::V1 && served(ctx) => {
            write_file(ctx, id, params)
        }
        "terminal/create" if ctx.version == Version::V1 && served(ctx) => command(ctx, id, params),
        "terminal/output" | "terminal/wait_for_exit" | "terminal/kill" | "terminal/release"
            if ctx.version == Version::V1 && served(ctx) =>
        {
            terminal_call(ctx, id, method, params)
        }
        _ => not_found(),
    }
}

fn served(ctx: &Ctx) -> bool {
    ctx.options.files && !ctx.options.headless
}

fn permission(ctx: &Ctx, id: &Value, params: &Value) -> Option<Result<Value, RpcError>> {
    let mut state = lock(&ctx.shared.state);
    match ctx.version {
        Version::V1 => v1::permission(&mut state, id.clone(), params),
        Version::V2 => v2::permission(&mut state, id.clone(), params),
    }
    let ask = state.asks.last()?.clone();
    let AskKind::Permission { options, tool_kind } = &ask.kind else {
        return None;
    };
    // Nobody to ask: refuse, and say so where the result is read.
    if ctx.options.headless {
        state.asks.pop();
        state.note(format!(
            "Refused, because nobody could be asked: {}",
            ask.title
        ));
        let choice = pick(options, &["reject_once", "reject_always"]);
        return Some(Ok(json!({"outcome": match choice {
            Some(o) => json!({"outcome": "selected", "optionId": o.id}),
            None => json!({"outcome": "cancelled"}),
        }})));
    }
    // A command the user allowed for the session is allowed again.
    let first = ask
        .detail
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned();
    if tool_kind == "execute" && !first.is_empty() && lock(&ctx.shared.always).contains(&first) {
        state.asks.pop();
        state.note(format!(
            "Allowed again, as allowed for this session: {}",
            ask.title
        ));
        ctx.shared.credit.fetch_add(1, Ordering::Relaxed);
        let choice = pick(options, &["allow_always", "allow_once"]);
        return Some(Ok(json!({"outcome": match choice {
            Some(o) => json!({"outcome": "selected", "optionId": o.id}),
            None => json!({"outcome": "cancelled"}),
        }})));
    }
    if ctx.version == Version::V1 {
        state.turn = Turn::NeedsYou;
    }
    state.touch();
    None
}

/// Resolves a path the agent named: absolute, and under the project.
fn inside(ctx: &Ctx, path: &str) -> Result<PathBuf, RpcError> {
    let path = Path::new(path);
    // The remote's files are not here to resolve: they are checked by their words.
    if ctx.options.remote.is_some() {
        return if ctx.roots.iter().any(|root| under(root, path)) {
            Ok(path.to_path_buf())
        } else {
            Err(RpcError::new(
                RpcError::INVALID_PARAMS,
                "the path must be absolute and inside the project",
            ))
        };
    }
    if !path.is_absolute() {
        return Err(RpcError::new(
            RpcError::INVALID_PARAMS,
            "the path must be absolute",
        ));
    }
    // A file that is not there yet is checked by the folder it goes in.
    let anchor = if path.exists() {
        path.to_path_buf()
    } else {
        path.parent().unwrap_or(path).to_path_buf()
    };
    let real = anchor
        .canonicalize()
        .map_err(|e| RpcError::new(RpcError::INVALID_PARAMS, format!("{}: {e}", path.display())))?;
    let roots: Vec<PathBuf> = ctx
        .roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .collect();
    if roots.iter().any(|root| real.starts_with(root)) {
        Ok(path.to_path_buf())
    } else {
        Err(RpcError::new(
            RpcError::INVALID_PARAMS,
            "the path is outside the project",
        ))
    }
}

fn read_file(ctx: &Ctx, params: &Value) -> Result<Value, RpcError> {
    let path = params["path"].as_str().unwrap_or_default();
    let real = inside(ctx, path)?;
    let text = match lock(&ctx.shared.overlay).get(path) {
        Some(text) => text.clone(),
        None => ctx
            .options
            .read(&real)
            .map_err(|e| RpcError::new(-32002, e.to_string()))?,
    };
    let from = params["line"]
        .as_u64()
        .map_or(0, |l| l.saturating_sub(1) as usize);
    let limit = params["limit"].as_u64().map_or(usize::MAX, |l| l as usize);
    let content: String = text.split_inclusive('\n').skip(from).take(limit).collect();
    Ok(json!({"content": content}))
}

fn write_file(ctx: &Ctx, id: &Value, params: &Value) -> Option<Result<Value, RpcError>> {
    let path = params["path"].as_str().unwrap_or_default();
    let content = params["content"].as_str().unwrap_or_default().to_owned();
    let real = match inside(ctx, path) {
        Ok(real) => real,
        Err(error) => return Some(Err(error)),
    };
    let old = lock(&ctx.shared.overlay)
        .get(path)
        .cloned()
        .or_else(|| ctx.options.read(&real).ok())
        .unwrap_or_default();
    let grant = lock(&ctx.shared.grants).remove(path);
    // A permission already said which hunks: only those are written.
    if let Some(grant) = grant {
        let written = crate::hunks::between(&old, &content);
        let accepted: Vec<bool> = written.iter().map(|h| grant.contains(h)).collect();
        let dropped = accepted.iter().filter(|a| !**a).count();
        let text = crate::hunks::apply(&old, &written, &accepted);
        if dropped > 0 {
            lock(&ctx.shared.state).note(format!(
                "{} change(s) to {path} that you rejected were left out of what was written",
                dropped
            ));
        }
        return put_from(ctx, id, path, text);
    }
    // No permission came first: the edit is shown, and nothing is written until it is accepted.
    let file = FileAsk::new(path.to_owned(), old, content);
    if file.hunks.is_empty() {
        return Some(Ok(Value::Null));
    }
    let mut state = lock(&ctx.shared.state);
    let ask = Ask {
        id: state.new_ask_id(),
        rpc_id: id.clone(),
        kind: AskKind::Write,
        title: format!("The agent wants to write {path}"),
        detail: String::new(),
        files: vec![file],
        whole_only: false,
    };
    state.asks.push(ask);
    state.turn = Turn::NeedsYou;
    state.touch();
    None
}

fn put_from(ctx: &Ctx, id: &Value, path: &str, text: String) -> Option<Result<Value, RpcError>> {
    if ctx.options.write_through {
        let done = ctx.options.write(Path::new(path), &text);
        lock(&ctx.shared.overlay).remove(path);
        return Some(
            done.map(|()| Value::Null)
                .map_err(|e| RpcError::new(-32000, e.to_string())),
        );
    }
    let n = ctx.shared.next_write.fetch_add(1, Ordering::Relaxed);
    lock(&ctx.shared.overlay).insert(path.to_owned(), text.clone());
    lock(&ctx.shared.writes).push((
        Write {
            id: n,
            path: path.to_owned(),
            text,
        },
        id.clone(),
    ));
    None
}

fn command(ctx: &Ctx, id: &Value, params: &Value) -> Option<Result<Value, RpcError>> {
    let name = params["command"].as_str().unwrap_or_default().to_owned();
    let args: Vec<&str> = params["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let shown = std::iter::once(name.as_str())
        .chain(args)
        .collect::<Vec<_>>()
        .join(" ");
    let first = name.rsplit('/').next().unwrap_or_default().to_owned();
    // Allowed by what was said a moment before, or for the session: run it.
    let credited = ctx
        .shared
        .credit
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |c| c.checked_sub(1))
        .is_ok();
    if credited || lock(&ctx.shared.always).contains(&first) {
        // `create_terminal` answers by itself.
        let _ = create_terminal(ctx, id, params);
        return None;
    }
    let mut state = lock(&ctx.shared.state);
    let cwd = params["cwd"]
        .as_str()
        .map_or_else(|| ctx.options.cwd.display().to_string(), str::to_owned);
    let ask = Ask {
        id: state.new_ask_id(),
        rpc_id: id.clone(),
        kind: AskKind::Command {
            command: shown.clone(),
            cwd,
        },
        title: format!("The agent wants to run {shown}"),
        // The request is kept as it came, to start the command from once it is allowed.
        detail: params.to_string(),
        files: Vec::new(),
        whole_only: false,
    };
    state.asks.push(ask);
    state.turn = Turn::NeedsYou;
    state.touch();
    None
}

/// Starts a command and answers `terminal/create` with its id.
fn create_terminal(ctx: &Ctx, id: &Value, params: &Value) -> Result<(), RpcError> {
    let result = (|| {
        let command = params["command"]
            .as_str()
            .ok_or_else(|| RpcError::new(RpcError::INVALID_PARAMS, "no command"))?;
        let args: Vec<String> = params["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str().map(str::to_owned))
            .collect();
        let env: Vec<(String, String)> = params["env"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                Some((
                    e["name"].as_str()?.to_owned(),
                    e["value"].as_str()?.to_owned(),
                ))
            })
            .collect();
        let cwd = match params["cwd"].as_str() {
            Some(cwd) => inside(ctx, cwd)?,
            None => ctx.options.cwd.clone(),
        };
        let limit = params["outputByteLimit"].as_u64().map(|l| l as usize);
        let terminal = match &ctx.options.remote {
            Some(remote) => {
                let script = in_folder(&cwd.display().to_string(), command, &args, &env);
                let argv = remote.argv(false, true, &["-o", "ControlMaster=no"], &script);
                // shortcut: killing the local ssh ends a command on the remote only when it
                // stops at the closed connection; kill by its remote pid if one outlives it.
                Terminal::start(&argv[0], &argv[1..], &[], &std::env::temp_dir(), limit)
            }
            None => Terminal::start(command, &args, &env, &cwd, limit),
        }
        .map_err(|e| RpcError::new(-32000, format!("cannot run {command}: {e}")))?;
        let terminal_id = lock(&ctx.shared.terminals).add(terminal);
        Ok(json!({"terminalId": terminal_id}))
    })();
    ctx.rpc.respond(id, result)
}

fn terminal_call(
    ctx: &Ctx,
    id: &Value,
    method: &str,
    params: &Value,
) -> Option<Result<Value, RpcError>> {
    let tid = params["terminalId"].as_str().unwrap_or_default();
    let Some(terminal) = lock(&ctx.shared.terminals).get(tid) else {
        return Some(Err(RpcError::new(
            RpcError::INVALID_PARAMS,
            "there is no such terminal",
        )));
    };
    let exit_json = |exit: Option<Option<i32>>| match exit {
        Some(Some(code)) => json!({"exitCode": code}),
        Some(None) => json!({"exitCode": null, "signal": "killed"}),
        None => Value::Null,
    };
    match method {
        "terminal/output" => {
            let (output, truncated, exit) = terminal.output();
            let mut answer = json!({"output": output, "truncated": truncated});
            if exit.is_some() {
                answer["exitStatus"] = exit_json(exit);
            }
            Some(Ok(answer))
        }
        "terminal/wait_for_exit" => {
            // The answer waits on a thread of its own, so as not to hold up the rest.
            let (rpc, id) = (Arc::clone(&ctx.rpc), id.clone());
            thread::spawn(move || {
                let exit = terminal.wait(Duration::from_secs(3600));
                let _ = rpc.respond(&id, Ok(exit_json(exit)));
            });
            None
        }
        "terminal/kill" => {
            terminal.kill();
            Some(Ok(Value::Null))
        }
        _ => {
            lock(&ctx.shared.terminals).release(tid);
            Some(Ok(Value::Null))
        }
    }
}

impl Agent {
    /// How many prompts have been sent: the number a turn's edits are grouped by.
    pub fn prompts(&self) -> u64 {
        self.shared.prompts.load(Ordering::Relaxed)
    }

    /// Writes an accepted file to the disk itself, for a buffer that is not open, and tells
    /// the agent. Only inside the project.
    pub fn write_to_disk(&self, id: u64) -> Result<(), String> {
        let write = lock(&self.shared.writes)
            .iter()
            .find(|(w, _)| w.id == id)
            .map(|(w, _)| w.clone());
        let Some(write) = write else {
            return Err("That write is gone".to_owned());
        };
        let ctx = self.ctx();
        let done = inside(&ctx, &write.path).and_then(|path| {
            self.options
                .write(&path, &write.text)
                .map_err(|e| RpcError::new(-32000, e.to_string()))
        });
        let said = done.map(|_| ()).map_err(|e| e.to_string());
        self.wrote(id, said.clone());
        said
    }
}
