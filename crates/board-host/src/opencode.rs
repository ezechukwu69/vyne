//! What an OpenCode run needs that Claude Code gets from its command line: the board's tools
//! beside the user's own configuration, and its live state.
//!
//! OpenCode runs no hooks but those of a plugin, and a plugin makes its first start in a folder
//! wait for an install from the network. Its terminal UI serves an HTTP API instead when it is
//! given a `--port`, with a stream of its events. So the host, which starts the agent on
//! whatever machine it runs, gives it a free port on 127.0.0.1 and a password made for this run,
//! reads that stream, and runs `vyne hook` for what it says, as Claude Code does itself.
//!
//! The password is in the memory of the host and the environment of the agent, and nowhere
//! else: not in `run.json`, an argument, a log or an event. What the server answers is not
//! trusted: every read has a limit and a time, only ids, states and a tool's command or file
//! leave here, and a server that hangs holds up nothing but the thread that asks it.
//!
//! A version this was not written for, or a server that does not answer, leaves the agent
//! running without live state, with the reason in [`NOTE`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

use crate::Run;

/// Why an agent's live state is not known, as text for the user; gone once it is.
pub const NOTE: &str = "agent.note";
/// The variable OpenCode takes configuration from, over the user's files.
pub const CONFIG: &str = "OPENCODE_CONFIG_CONTENT";

const USER: &str = "opencode";
/// The most of one answer, and of one line of the stream, that is read. A longer line (a tool's
/// output can be long) is passed over.
const ANSWER: u64 = 1 << 20;
const LINE: usize = 4 << 20;
const CONNECT: Duration = Duration::from_secs(2);
/// The stream has a heartbeat every 10 seconds: one this quiet hangs.
const SILENCE: Duration = Duration::from_secs(30);
/// How long a server may take to answer before the user is told that it does not.
const PATIENCE: Duration = Duration::from_secs(60);

pub fn is_opencode(program: &str) -> bool {
    Path::new(program)
        .file_name()
        .is_some_and(|name| name == "opencode")
}

/// `over` laid on `under`: objects are merged key by key, and anything else of `over` wins.
pub fn merged(under: Value, over: Value) -> Value {
    match (under, over) {
        (Value::Object(mut under), Value::Object(over)) => {
            for (key, value) in over {
                let was = under.remove(&key).unwrap_or(Value::Null);
                under.insert(key, merged(was, value));
            }
            Value::Object(under)
        }
        (_, over) => over,
    }
}

/// The configuration that gives OpenCode the board's tools, which `command` (a program and its
/// arguments) serves, as [`CONFIG`] takes it.
pub fn tools(command: &[&str]) -> Value {
    // It gives a tool 5 seconds unless told otherwise, and `wait_events` takes up to 60.
    json!({"mcp": {"vyne-board": {
        "type": "local", "enabled": true, "timeout": 120_000, "command": command,
    }}})
}

/// The server an agent was told to open.
pub(crate) struct Server {
    address: SocketAddr,
    authorization: String,
    /// How long it may say nothing.
    silence: Duration,
    /// A first prompt to send it: the session to send it to, and the body.
    prompt: Option<(String, Value)>,
}

/// What is special about starting a run: variables for the agent alone, which are written
/// nowhere, the server it will have, and why it has none.
#[derive(Default)]
pub(crate) struct Prepared {
    pub env: Vec<(String, String)>,
    pub server: Option<Server>,
    pub note: Option<String>,
}

/// Readies `run` to start, if it is OpenCode. `inherited` is the [`CONFIG`] the host has itself.
pub(crate) fn prepare(run: &mut Run, inherited: Option<&str>) -> Prepared {
    let mut ready = Prepared::default();
    if !is_opencode(&run.program) {
        return ready;
    }
    if let (Some(own), Some(users)) = (run.env.get(CONFIG), inherited) {
        match (serde_json::from_str(users), serde_json::from_str(own)) {
            (Ok(users @ Value::Object(_)), Ok(own)) => {
                let both = merged(users, own).to_string();
                ready.env.push((CONFIG.to_owned(), both));
            }
            _ => {
                ready.note = Some(format!(
                    "your {CONFIG} is not plain JSON, so this run goes without it"
                ));
            }
        }
    }
    // Only a run the board gave hooks tells it anything.
    if run.hook.is_empty() {
        return ready;
    }
    match serve_flags(run) {
        Ok((server, env)) => {
            ready.server = Some(server);
            ready.env.extend(env);
        }
        Err(why) => {
            ready.note = Some(
                ready
                    .note
                    .map_or(why.clone(), |note| format!("{note}; {why}")),
            );
            // A prompt is dropped by a session gone on with, and there is no server to take it:
            // a new session is told it.
            if run.args.iter().any(|arg| arg == "--prompt") {
                take(&mut run.args, "--session");
            }
        }
    }
    ready
}

/// Adds the flags of a server to `run`'s arguments, or says why it can have none.
fn serve_flags(run: &mut Run) -> Result<(Server, Vec<(String, String)>), String> {
    if run.args.iter().any(|arg| arg.starts_with("--port")) {
        return Err("it was given a port of its own".to_owned());
    }
    let version = version(run).ok_or("OpenCode did not say its version")?;
    if !serves(&version) {
        return Err(format!(
            "OpenCode {version} is not a version Vyne can ask (1.19 or a later 1.x)"
        ));
    }
    let failed = |error: io::Error| format!("no port or password for it: {error}");
    // shortcut: another program may take the port before OpenCode does, and then OpenCode ends
    // and is started again as any lost agent; hand it the open socket if it ever takes one.
    let address = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|free| free.local_addr())
        .map_err(failed)?;
    let mut random = [0u8; 16];
    fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut random))
        .map_err(failed)?;
    let password: String = random.iter().map(|byte| format!("{byte:02x}")).collect();

    let session = after(&run.args, "--session");
    // It drops a prompt given with a session to go on with, so that one is sent.
    let prompt = session
        .filter(|session| is_id(session))
        .and_then(|session| {
            let model = after(&run.args, "--model");
            let agent = after(&run.args, "--agent");
            let text = take(&mut run.args, "--prompt")?;
            let mut body = json!({"parts": [{"type": "text", "text": text}]});
            if let Some((provider, model)) = model.as_deref().and_then(|m| m.split_once('/')) {
                body["model"] = json!({"providerID": provider, "modelID": model});
            }
            if let Some(agent) = agent {
                body["agent"] = json!(agent);
            }
            Some((session, body))
        });
    run.args.splice(
        0..0,
        [
            "--port".to_owned(),
            address.port().to_string(),
            "--hostname".to_owned(),
            Ipv4Addr::LOCALHOST.to_string(),
        ],
    );
    let server = Server {
        address,
        authorization: format!("Basic {}", STANDARD.encode(format!("{USER}:{password}"))),
        silence: SILENCE,
        prompt,
    };
    let env = vec![
        ("OPENCODE_SERVER_USERNAME".to_owned(), USER.to_owned()),
        ("OPENCODE_SERVER_PASSWORD".to_owned(), password),
    ];
    Ok((server, env))
}

/// The word after `flag`.
fn after(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).cloned()
}

/// Takes `flag` and the word after it out, and gives that word.
fn take(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.drain(at..(at + 2).min(args.len())).nth(1)
}

/// Whether `id` is one of OpenCode's, and so safe in a path and to keep.
fn is_id(id: &str) -> bool {
    id.len() <= 128
        && id
            .split_once('_')
            .is_some_and(|(kind, rest)| !kind.is_empty() && !rest.is_empty())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether a version's terminal UI opens a server as this expects (seen in 1.19.6).
fn serves(version: &str) -> bool {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut next = || parts.next().and_then(|part| part.parse::<u32>().ok());
    next() == Some(1) && next().is_some_and(|minor| minor >= 19)
}

/// What `opencode --version` prints, if it does so soon.
fn version(run: &Run) -> Option<String> {
    let mut child = Command::new(&run.program)
        .arg("--version")
        .current_dir(&run.cwd)
        .envs(&run.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let mut said = String::new();
    child
        .stdout
        .take()?
        .take(1024)
        .read_to_string(&mut said)
        .ok()?;
    let version: String = said.lines().next_back()?.trim().chars().take(40).collect();
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-+".contains(c);
    (!version.is_empty() && version.chars().all(plain)).then_some(version)
}

/// Follows the agent's server until `gone`, and tells the board what it says with `vyne hook`.
pub(crate) fn follow(server: Server, run: &Run, dir: &Path, gone: &dyn Fn() -> bool) {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let (words, env) = (run.hook.clone(), run.env.clone());
    let send = move |(event, payload): &Hook| run_hook(&program, &words, &env, event, payload);
    follow_with(server, run, dir, gone, PATIENCE, send);
}

fn follow_with(
    mut server: Server,
    run: &Run,
    dir: &Path,
    gone: &dyn Fn() -> bool,
    patience: Duration,
    send: impl Fn(&Hook) -> bool + Send + 'static,
) {
    let (hooks, waiting) = mpsc::channel();
    thread::spawn(move || tell(&waiting, Duration::from_secs(10), &send));
    let cwd = run.cwd.to_string_lossy().into_owned();
    let mut watch = Watch::default();
    let mut heard = Instant::now();
    let mut noted = false;
    while !gone() {
        let mut up = || {
            heard = Instant::now();
            if std::mem::take(&mut noted) {
                let _ = fs::remove_file(dir.join(NOTE));
            }
        };
        let _ = listen(&mut server, &mut watch, &cwd, &hooks, dir, &mut up);
        if !noted && heard.elapsed() > patience && !gone() {
            noted = true;
            let _ = fs::write(dir.join(NOTE), "its server does not answer");
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// One hook: its event and its payload.
type Hook = (&'static str, Value);

/// Sends hooks in their order. The board may be closed: then of all that gather only the last
/// is kept, which says how the agent is, and it is tried again until it is heard.
fn tell(waiting: &Receiver<Hook>, pause: Duration, send: &dyn Fn(&Hook) -> bool) {
    let mut late: Option<Hook> = None;
    loop {
        let hook = match waiting.recv_timeout(if late.is_some() {
            pause
        } else {
            Duration::from_secs(3600)
        }) {
            Ok(hook) => hook,
            Err(RecvTimeoutError::Timeout) => match late.take() {
                Some(hook) => hook,
                None => continue,
            },
            Err(RecvTimeoutError::Disconnected) => return,
        };
        late = (!send(&hook)).then(|| waiting.try_iter().last().unwrap_or(hook));
    }
}

/// Runs `vyne hook`, which says on its error output why it could not tell the board.
fn run_hook(
    vyne: &Path,
    words: &[String],
    env: &BTreeMap<String, String>,
    event: &str,
    payload: &Value,
) -> bool {
    let told = || -> io::Result<bool> {
        let mut child = Command::new(vyne)
            .args(["hook", event, "opencode"])
            .args(words)
            .envs(env)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut input) = child.stdin.take() {
            input.write_all(payload.to_string().as_bytes())?;
        }
        let out = child.wait_with_output()?;
        Ok(out.status.success() && out.stderr.is_empty())
    };
    told().unwrap_or(false)
}

/// Sends one request and gives the answer's status and the rest of it to read. HTTP/1.0, so
/// that the answer comes as it is, not in chunks, and ends with the connection.
fn ask(
    server: &Server,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> io::Result<(u16, BufReader<TcpStream>)> {
    let mut stream = TcpStream::connect_timeout(&server.address, CONNECT)?;
    stream.set_read_timeout(Some(server.silence))?;
    stream.set_write_timeout(Some(CONNECT))?;
    let body = body.map(Value::to_string).unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: {}\r\nAuthorization: {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        server.address,
        server.authorization,
        body.len()
    )?;
    let mut answer = BufReader::new(stream);
    let mut head = Vec::new();
    let mut status = None;
    // The status and the headers, of which nothing but the status is wanted.
    for _ in 0..100 {
        if !line(&mut answer, &mut head)? {
            break;
        }
        if status.is_none() {
            let first = String::from_utf8_lossy(&head);
            status = first
                .split(' ')
                .nth(1)
                .and_then(|code| code.parse::<u16>().ok());
        } else if head.is_empty() {
            return Ok((status.unwrap_or(0), answer));
        }
    }
    Err(io::Error::other("no answer of HTTP"))
}

/// The JSON at `path`.
fn get(server: &Server, path: &str) -> io::Result<Value> {
    let (status, answer) = ask(server, "GET", path, None)?;
    if status != 200 {
        return Err(io::Error::other(format!("{path}: {status}")));
    }
    let mut body = Vec::new();
    answer.take(ANSWER).read_to_end(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

/// Reads one line without its end into `into`; one longer than [`LINE`] is read past and given
/// as empty. `false` at the end.
fn line(from: &mut impl BufRead, into: &mut Vec<u8>) -> io::Result<bool> {
    into.clear();
    let mut long = false;
    let mut any = false;
    loop {
        let part = from.fill_buf()?;
        if part.is_empty() {
            return Ok(any);
        }
        any = true;
        let end = part.iter().position(|byte| *byte == b'\n');
        let upto = end.unwrap_or(part.len());
        long |= into.len() + upto > LINE;
        if long {
            into.clear();
        } else {
            into.extend_from_slice(&part[..upto]);
        }
        let used = end.map_or(upto, |end| end + 1);
        from.consume(used);
        if end.is_some() {
            if into.last() == Some(&b'\r') {
                into.pop();
            }
            return Ok(true);
        }
    }
}

/// Reads the stream until it ends. The stream is opened first and what waits already is asked
/// for after, so that nothing falls between.
fn listen(
    server: &mut Server,
    watch: &mut Watch,
    cwd: &str,
    hooks: &Sender<Hook>,
    dir: &Path,
    up: &mut dyn FnMut(),
) -> io::Result<()> {
    let (status, mut stream) = ask(server, "GET", "/event", None)?;
    if status != 200 {
        return Err(io::Error::other(format!("/event: {status}")));
    }
    let waits = [get(server, "/permission")?, get(server, "/question")?];
    let busy = get(server, "/session/status")?;
    up();
    let send = |found: Vec<Hook>| {
        for (event, mut payload) in found {
            payload["cwd"] = json!(cwd);
            payload["hook_event_name"] = json!(event);
            let _ = hooks.send((event, payload));
        }
    };
    let mut bytes = Vec::new();
    {
        let parent = |id: &str| parent(server, id);
        send(watch.begin(&waits, &busy, &parent));
    }
    if let Some((session, body)) = &server.prompt {
        let path = format!("/session/{session}/prompt_async");
        let (status, _) = ask(server, "POST", &path, Some(body))?;
        if !(200..300).contains(&status) {
            // Not sent again and again: a message to the agent goes on with it.
            let _ = fs::write(
                dir.join(NOTE),
                format!("its session did not take the first prompt ({status})"),
            );
        }
        server.prompt = None;
    }
    while line(&mut stream, &mut bytes)? {
        up();
        if let Some(event) = bytes.strip_prefix(b"data:")
            && let Ok(event) = serde_json::from_slice::<Value>(event)
        {
            let parent = |id: &str| parent(server, id);
            send(watch.event(&event, &parent));
        }
    }
    Ok(())
}

/// The session that a session was begun by, if it is a subagent's.
fn parent(server: &Server, id: &str) -> Option<String> {
    let about = get(server, &format!("/session/{id}")).ok()?;
    about["parentID"].as_str().map(str::to_owned)
}

/// What the agent is doing, from its events.
#[derive(Default)]
struct Watch {
    /// The session each session seen belongs to: itself, or the one its subagent works for.
    roots: HashMap<String, String>,
    /// The permissions and questions that wait, and whose they are.
    pending: HashMap<String, String>,
    busy: HashSet<String>,
    /// The session that worked last.
    last: Option<String>,
    /// The tool calls told already: an event of one comes more than once.
    told: HashSet<String>,
}

type Parent<'a> = &'a dyn Fn(&str) -> Option<String>;

impl Watch {
    fn root(&mut self, id: &str, parent: Parent<'_>) -> Option<String> {
        if !is_id(id) {
            return None;
        }
        if let Some(root) = self.roots.get(id) {
            return Some(root.clone());
        }
        let mut root = id.to_owned();
        for _ in 0..8 {
            match parent(&root).filter(|up| is_id(up)) {
                Some(up) => root = up,
                None => break,
            }
        }
        self.roots.insert(id.to_owned(), root.clone());
        Some(root)
    }

    /// What waits and works when the stream begins, or begins again.
    fn begin(&mut self, waits: &[Value], busy: &Value, parent: Parent<'_>) -> Vec<Hook> {
        self.pending.clear();
        self.busy.clear();
        for ask in waits.iter().filter_map(Value::as_array).flatten() {
            if let (Some(id), Some(session)) = (ask["id"].as_str(), ask["sessionID"].as_str())
                && let Some(root) = self.root(session, parent)
            {
                self.pending.insert(id.to_owned(), root);
            }
        }
        for (id, status) in busy.as_object().into_iter().flatten() {
            if status["type"] != "idle"
                && let Some(root) = self.root(id, parent)
                && root == *id
            {
                self.last = Some(root.clone());
                self.busy.insert(root);
            }
        }
        match (self.pending.values().next(), self.busy.iter().next()) {
            (Some(root), _) => vec![about("PermissionRequest", root)],
            (None, Some(root)) => vec![about("PreToolUse", root)],
            (None, None) => match &self.last {
                Some(root) => vec![about("Stop", root)],
                None => Vec::new(),
            },
        }
    }

    fn event(&mut self, event: &Value, parent: Parent<'_>) -> Vec<Hook> {
        let about_it = &event["properties"];
        let session = about_it["sessionID"].as_str().unwrap_or_default();
        match event["type"].as_str().unwrap_or_default() {
            "permission.asked" | "question.asked" => {
                let Some(root) = self.root(session, parent) else {
                    return Vec::new();
                };
                let Some(id) = about_it["id"].as_str() else {
                    return Vec::new();
                };
                self.pending.insert(id.to_owned(), root.clone());
                vec![about("PermissionRequest", &root)]
            }
            "permission.replied" | "question.replied" | "question.rejected" => {
                let was = about_it["requestID"]
                    .as_str()
                    .and_then(|id| self.pending.remove(id));
                match was {
                    Some(root) if self.pending.is_empty() => vec![about("PreToolUse", &root)],
                    _ => Vec::new(),
                }
            }
            "session.status" => match about_it["status"]["type"].as_str() {
                Some("idle") => self.idle(session),
                Some(_) => match self.root(session, parent) {
                    Some(root) if root == session && self.busy.insert(root.clone()) => {
                        self.last = Some(root.clone());
                        if self.pending.is_empty() {
                            vec![about("UserPromptSubmit", &root)]
                        } else {
                            Vec::new()
                        }
                    }
                    _ => Vec::new(),
                },
                None => Vec::new(),
            },
            "session.idle" => self.idle(session),
            "message.part.updated" => self.used(&about_it["part"], parent),
            _ => Vec::new(),
        }
    }

    /// A session ended its turn. One stopped by the user has answered nothing it asked.
    fn idle(&mut self, session: &str) -> Vec<Hook> {
        if !self.busy.remove(session) {
            return Vec::new();
        }
        let waited = !self.pending.is_empty();
        self.pending.retain(|_, root| root != session);
        match self.busy.iter().next() {
            _ if !self.pending.is_empty() => Vec::new(),
            None => vec![about("Stop", session)],
            Some(other) if waited => vec![about("PreToolUse", other)],
            Some(_) => Vec::new(),
        }
    }

    /// A tool that ran, as Claude Code's hook says it: its name, and its command or file. What
    /// it printed stays.
    fn used(&mut self, part: &Value, parent: Parent<'_>) -> Vec<Hook> {
        let done = matches!(
            part["state"]["status"].as_str(),
            Some("completed" | "error")
        );
        let (Some(call), Some(tool)) = (part["callID"].as_str(), part["tool"].as_str()) else {
            return Vec::new();
        };
        if part["type"] != "tool" || !done || call.len() > 200 {
            return Vec::new();
        }
        if self.told.len() > 1000 {
            self.told.clear();
        }
        let Some(root) = part["sessionID"]
            .as_str()
            .and_then(|session| self.root(session, parent))
        else {
            return Vec::new();
        };
        if !self.told.insert(call.to_owned()) {
            return Vec::new();
        }
        let input = &part["state"]["input"];
        let (tool, from, to) = match tool {
            "bash" => ("Bash", "command", "command"),
            "edit" => ("Edit", "filePath", "file_path"),
            "write" => ("Write", "filePath", "file_path"),
            other => (other, "", ""),
        };
        let (event, mut payload) = about("PostToolUse", &root);
        payload["tool_name"] = json!(tool.chars().take(100).collect::<String>());
        if let Some(what) = input[from].as_str() {
            let mut given = Map::new();
            given.insert(
                to.to_owned(),
                json!(what.chars().take(500).collect::<String>()),
            );
            payload["tool_input"] = Value::Object(given);
        }
        let mut found = vec![(event, payload)];
        // Another may still wait: the last word is how it is.
        if let Some(root) = self.pending.values().next() {
            found.push(about("PermissionRequest", root));
        }
        found
    }
}

fn about(event: &'static str, session: &str) -> Hook {
    (event, json!({"session_id": session}))
}

#[cfg(test)]
mod tests;
