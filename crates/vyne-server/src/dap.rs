//! Talks to debug adapters over the Debug Adapter Protocol: reaches each, launched
//! or over TCP, frames and numbers what is sent, matches answers to requests, carries
//! out the start-up the protocol asks for and answers what adapters ask. The core keeps
//! which sessions there are; see `docs/m16-debugging-plan.md`.

use std::collections::BTreeMap;
use std::io::{self, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use vyne_core::{Breakpoint, DebugHeard, DebugJob, Reach};

use crate::lsp::{Process, Spawn, read};

/// The most messages waiting to be written to one adapter.
const QUEUE: usize = 4096;
/// How long an adapter has to end by itself once asked to.
const PATIENCE: Duration = Duration::from_secs(1);
/// How long reaching an adapter over TCP may take.
const CONNECTING: Duration = Duration::from_secs(5);

type End = Box<dyn FnOnce(Duration) + Send>;

/// What an adapter's threads tell the core thread.
pub(crate) enum Heard {
    Message { debug: u64, message: Value },
    Ended { debug: u64, why: String },
}

type Hear = Arc<dyn Fn(Heard) + Send + Sync>;

/// What an answer is to go to.
enum Asked {
    Initialize,
    /// `launch` or `attach`, and `configurationDone`, whose failures are printed.
    Quiet,
    /// A script's request.
    Token(u64),
}

struct Link {
    outgoing: SyncSender<Vec<u8>>,
    /// The last `seq` given.
    seq: i64,
    asked: BTreeMap<i64, (Asked, String)>,
    request: String,
    arguments: Value,
    breakpoints: BTreeMap<PathBuf, Vec<Breakpoint>>,
    exceptions: Vec<String>,
    /// What the adapter said it can do.
    capabilities: Value,
    /// Whether it has been told everything it needs to run.
    configured: bool,
    end: Arc<Mutex<Option<End>>>,
    stopping: bool,
}

impl Link {
    fn send(&mut self, command: &str, arguments: Value, asked: Asked) {
        self.seq += 1;
        let message = json!({
            "seq": self.seq,
            "type": "request",
            "command": command,
            "arguments": arguments,
        });
        self.asked.insert(self.seq, (asked, command.to_owned()));
        self.write(&message);
    }

    fn write(&mut self, message: &Value) {
        let body = message.to_string();
        let framed = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        if let Err(TrySendError::Full(_)) = self.outgoing.try_send(framed.into_bytes()) {
            // It is not reading what it is sent: its reader then says it has ended.
            self.kill(Duration::ZERO);
        }
    }

    fn kill(&self, patience: Duration) {
        let end = Arc::clone(&self.end);
        let ending = thread::Builder::new().name("vyne-dap-end".to_owned());
        let _ = ending.spawn(move || {
            thread::sleep(patience);
            let taken = end.lock().ok().and_then(|mut end| end.take());
            if let Some(end) = taken {
                end(Duration::ZERO);
            }
        });
    }

    fn set_breakpoints(&mut self, path: &PathBuf) {
        let points = self
            .breakpoints
            .get(path)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let breakpoints: Vec<Value> = points.iter().map(breakpoint).collect();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let arguments = json!({
            "source": { "path": path, "name": name },
            "breakpoints": breakpoints,
            "lines": points.iter().map(|one| one.line + 1).collect::<Vec<_>>(),
        });
        self.send("setBreakpoints", arguments, Asked::Quiet);
    }

    fn set_exceptions(&mut self) {
        let arguments = json!({ "filters": self.exceptions });
        self.send("setExceptionBreakpoints", arguments, Asked::Quiet);
    }

    /// Asks it to end what it debugs and itself, and sees that it does.
    fn stop(&mut self) {
        if self.stopping {
            return;
        }
        self.stopping = true;
        let arguments = json!({ "terminateDebuggee": true });
        self.send("disconnect", arguments, Asked::Quiet);
        self.kill(PATIENCE);
    }
}

fn breakpoint(one: &Breakpoint) -> Value {
    let mut said = json!({ "line": one.line + 1 });
    let given = [
        ("condition", &one.condition),
        ("hitCondition", &one.hits),
        ("logMessage", &one.log),
    ];
    for (name, value) in given {
        if !value.is_empty() {
            said[name] = json!(value);
        }
    }
    said
}

/// The debug adapters there are.
pub(crate) struct Adapters {
    spawn: Arc<dyn Spawn>,
    hear: Hear,
    links: BTreeMap<u64, Link>,
}

impl Adapters {
    pub(crate) fn new(spawn: Arc<dyn Spawn>, hear: Hear) -> Self {
        Self {
            spawn,
            hear,
            links: BTreeMap::new(),
        }
    }

    /// Carries out a job, and says what came of it at once, if anything did.
    pub(crate) fn job(&mut self, job: DebugJob) -> Vec<(u64, DebugHeard)> {
        match job {
            DebugJob::Start {
                debug,
                adapter,
                reach,
                request,
                arguments,
                breakpoints,
                exceptions,
            } => {
                let arguments = match serde_json::from_str::<Value>(&arguments) {
                    Ok(Value::Object(object)) => Value::Object(object),
                    Ok(Value::Null) | Err(_) if arguments.trim().is_empty() => json!({}),
                    _ => {
                        let why = "its arguments are not a JSON object".to_owned();
                        return vec![(debug, DebugHeard::Ended { why })];
                    }
                };
                let (outgoing, queued) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
                let end = Arc::new(Mutex::new(None));
                self.reach(debug, reach, queued, Arc::clone(&end));
                let mut link = Link {
                    outgoing,
                    seq: 0,
                    asked: BTreeMap::new(),
                    request,
                    arguments,
                    breakpoints: breakpoints.into_iter().collect(),
                    exceptions,
                    capabilities: Value::Null,
                    configured: false,
                    end,
                    stopping: false,
                };
                let initialize = json!({
                    "clientID": "vyne",
                    "clientName": "Vyne",
                    "adapterID": adapter,
                    "pathFormat": "path",
                    "linesStartAt1": true,
                    "columnsStartAt1": true,
                    "supportsVariableType": true,
                    "supportsRunInTerminalRequest": false,
                    "supportsStartDebuggingRequest": false,
                });
                link.send("initialize", initialize, Asked::Initialize);
                self.links.insert(debug, link);
            }
            DebugJob::Request {
                debug,
                token,
                command,
                arguments,
            } => {
                let Some(link) = self.links.get_mut(&debug) else {
                    return answered(debug, token, &command, false, "it has ended");
                };
                let arguments = match arguments.trim() {
                    "" => json!({}),
                    given => match serde_json::from_str(given) {
                        Ok(arguments) => arguments,
                        Err(error) => {
                            let why = format!("its arguments are not JSON: {error}");
                            return answered(debug, token, &command, false, &why);
                        }
                    },
                };
                link.send(&command, arguments, Asked::Token(token));
            }
            DebugJob::Breakpoints {
                debug,
                path,
                breakpoints,
            } => {
                if let Some(link) = self.links.get_mut(&debug) {
                    link.breakpoints.insert(path.clone(), breakpoints);
                    if link.configured {
                        link.set_breakpoints(&path);
                    }
                }
            }
            DebugJob::Exceptions { debug, filters } => {
                if let Some(link) = self.links.get_mut(&debug) {
                    link.exceptions = filters;
                    if link.configured {
                        link.set_exceptions();
                    }
                }
            }
            DebugJob::Stop { debug } => {
                if let Some(link) = self.links.get_mut(&debug) {
                    link.stop();
                }
            }
        }
        Vec::new()
    }

    /// Opens the way to an adapter on a thread of its own, then reads it there.
    fn reach(
        &self,
        debug: u64,
        reach: Reach,
        queued: mpsc::Receiver<Vec<u8>>,
        end: Arc<Mutex<Option<End>>>,
    ) {
        let spawn = Arc::clone(&self.spawn);
        let hear = Arc::clone(&self.hear);
        let reading = thread::Builder::new().name("vyne-dap-read".to_owned());
        let started = reading.spawn(move || {
            let process = match open(&*spawn, &reach) {
                Ok(process) => process,
                Err(error) => {
                    let why = match &reach {
                        Reach::Connect { host, port } => {
                            format!("nothing could be reached at {host}:{port}: {error}")
                        }
                        Reach::Launch { .. } => format!("it could not be reached: {error}"),
                    };
                    hear(Heard::Ended { debug, why });
                    return;
                }
            };
            let Process {
                mut input,
                mut output,
                end: ended,
            } = process;
            if let Ok(mut end) = end.lock() {
                *end = Some(ended);
            }
            let writing = thread::Builder::new().name("vyne-dap-write".to_owned());
            let _ = writing.spawn(move || {
                for message in queued {
                    if input
                        .write_all(&message)
                        .and_then(|()| input.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            });
            let mut output = BufReader::new(&mut output);
            // shortcut: nothing holds back an adapter that says more than the core
            // takes in; bound what is waiting if one is found to.
            let why = loop {
                match read(&mut output) {
                    Ok(Some(message)) => hear(Heard::Message { debug, message }),
                    Ok(None) => break "it ended".to_owned(),
                    Err(error) => break format!("what it said could not be read: {error}"),
                }
            };
            let taken = end.lock().ok().and_then(|mut end| end.take());
            if let Some(end) = taken {
                end(Duration::ZERO);
            }
            hear(Heard::Ended { debug, why });
        });
        if let Err(error) = started {
            let why = format!("no thread could read it: {error}");
            (self.hear)(Heard::Ended { debug, why });
        }
    }

    /// Takes what an adapter's threads said.
    pub(crate) fn heard(&mut self, heard: Heard) -> Vec<(u64, DebugHeard)> {
        match heard {
            Heard::Ended { debug, why } => {
                self.links.remove(&debug);
                vec![(debug, DebugHeard::Ended { why })]
            }
            Heard::Message { debug, message } => {
                let Some(link) = self.links.get_mut(&debug) else {
                    return Vec::new();
                };
                let said = take(link, &message);
                said.into_iter().map(|heard| (debug, heard)).collect()
            }
        }
    }
}

/// Reaches an adapter.
fn open(spawn: &dyn Spawn, reach: &Reach) -> io::Result<Process> {
    match reach {
        Reach::Launch { command, directory } => spawn.spawn_group(command, directory),
        Reach::Connect { host, port } => {
            let mut addresses = (host.as_str(), *port).to_socket_addrs()?;
            let none = || io::Error::other("the host has no address");
            let address = addresses.next().ok_or_else(none)?;
            let stream = TcpStream::connect_timeout(&address, CONNECTING)?;
            let output = stream.try_clone()?;
            let closing = stream.try_clone()?;
            Ok(Process {
                input: Box::new(stream),
                output: Box::new(output),
                end: Box::new(move |_| {
                    let _ = closing.shutdown(std::net::Shutdown::Both);
                }),
            })
        }
    }
}

fn answered(
    debug: u64,
    token: u64,
    command: &str,
    success: bool,
    body: &str,
) -> Vec<(u64, DebugHeard)> {
    let heard = DebugHeard::Answer {
        token,
        command: command.to_owned(),
        success,
        body: body.to_owned(),
    };
    vec![(debug, heard)]
}

/// What a message comes to, sending what the protocol asks in return.
fn take(link: &mut Link, message: &Value) -> Vec<DebugHeard> {
    match message["type"].as_str() {
        Some("response") => answer(link, message),
        Some("event") => event(link, message),
        Some("request") => {
            // Every request is answered, or the adapter waits for ever.
            let reply = json!({
                "seq": 0,
                "type": "response",
                "request_seq": message["seq"],
                "success": false,
                "command": message["command"],
                "message": "Vyne does not do this yet",
            });
            link.write(&reply);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn answer(link: &mut Link, message: &Value) -> Vec<DebugHeard> {
    let Some((asked, command)) = message["request_seq"]
        .as_i64()
        .and_then(|seq| link.asked.remove(&seq))
    else {
        return Vec::new();
    };
    let success = message["success"].as_bool().unwrap_or(false);
    let failure = || {
        let said = message["message"].as_str().unwrap_or("it failed");
        let detail = message["body"]["error"]["format"].as_str();
        detail.map_or_else(|| said.to_owned(), |detail| format!("{said}: {detail}"))
    };
    match asked {
        Asked::Initialize => {
            if !success {
                link.stop();
                let text = format!("The adapter would not start: {}\n", failure());
                return vec![output("stderr", text)];
            }
            link.capabilities = message["body"].clone();
            let (request, arguments) = (link.request.clone(), link.arguments.clone());
            // Its answer comes once it is configured, so it is not waited for.
            link.send(&request, arguments, Asked::Quiet);
            Vec::new()
        }
        Asked::Quiet if success => Vec::new(),
        Asked::Quiet => vec![output(
            "stderr",
            format!("{command} failed: {}\n", failure()),
        )],
        Asked::Token(token) => {
            let body = match success {
                true => message
                    .get("body")
                    .cloned()
                    .unwrap_or(json!({}))
                    .to_string(),
                false => failure(),
            };
            vec![DebugHeard::Answer {
                token,
                command,
                success,
                body,
            }]
        }
    }
}

fn event(link: &mut Link, message: &Value) -> Vec<DebugHeard> {
    let name = message["event"].as_str().unwrap_or_default().to_owned();
    let body = &message["body"];
    match name.as_str() {
        "output" => {
            let category = body["category"].as_str().unwrap_or("console");
            let text = body["output"].as_str().unwrap_or_default();
            return vec![output(category, text.to_owned())];
        }
        "initialized" => {
            let paths: Vec<PathBuf> = link.breakpoints.keys().cloned().collect();
            for path in &paths {
                link.set_breakpoints(path);
            }
            if !link.exceptions.is_empty() {
                link.set_exceptions();
            }
            if link.capabilities["supportsConfigurationDoneRequest"].as_bool() == Some(true) {
                link.send("configurationDone", json!({}), Asked::Quiet);
            }
            link.configured = true;
        }
        "terminated" => link.stop(),
        _ => {}
    }
    vec![DebugHeard::Event {
        name,
        body: body.to_string(),
        thread: body["threadId"].as_i64(),
        reason: body["reason"].as_str().unwrap_or_default().to_owned(),
    }]
}

fn output(category: &str, text: String) -> DebugHeard {
    DebugHeard::Output {
        category: category.to_owned(),
        text,
    }
}
