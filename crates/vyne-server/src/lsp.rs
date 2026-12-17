//! Language servers: one process for each declaration and project root. All that is
//! known of them is the core thread's, which waits for none: a thread writes to each,
//! another reads it, and what is read comes back as [`Heard`].

mod ask;
mod bridge;
mod completion;
mod edit;
mod features;
mod glob;
mod hints;
mod lens;
mod operating;
mod progress;
mod pull;
mod saving;
mod signature;
mod symbols;
mod text;
mod tokens;
mod typing;
mod watch;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{
    Answer, Applied, BufferId, Diagnostic, DocumentJob, Event, LanguageServer, Location,
    ProjectSymbol, Query, RequestId, SessionId, Severity, Text, Unopened, Version, markdown,
};

use crate::pool::Pool;

/// Messages kept for a server that is not reading. One with more is taken to be hung.
const QUEUE: usize = 4096;
/// The longest line of a message's heading, and the longest message, that are read.
const HEADING: u64 = 1024;
const BODY: usize = 64 << 20;
/// How long a server that takes only whole documents waits for typing to pause.
const QUIET: Duration = Duration::from_millis(150);
/// How long after a server stops it is started again, each time in turn.
const DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(16),
];
/// A server that ran this long is one that had not been stopping.
const STEADY: Duration = Duration::from_secs(60);
/// How long a server with no documents is kept.
const IDLE: Duration = Duration::from_secs(10);
/// How long a server told to leave has to do it.
const PATIENCE: Duration = Duration::from_secs(1);
/// How long a document's symbols are waited for, as the user's typing waits too.
const LISTING: Duration = Duration::from_secs(3);
/// The most of what a server says is wrong in a document that is kept to ask it
/// about.
const WRONG: usize = 1000;
/// How long the same words of one server are not said again.
const AGAIN: Duration = Duration::from_secs(60);
/// The most of what a server said that are remembered for that.
const HEARD: usize = 16;
/// The most files with no buffer whose diagnostics a server's are kept for.
const UNOPENED: usize = 500;
/// The most of the other places a diagnostic is about that are written out.
const RELATED: usize = 5;
/// The tag of a diagnostic of what nothing uses.
const UNNECESSARY: u64 = 1;
/// The tag of a diagnostic of what is not to be used any more.
const DEPRECATED: u64 = 2;
/// What is announced of the diagnostics taken, sent or asked for.
fn diagnostics_taken() -> Value {
    json!({
        "relatedInformation": true,
        "tagSupport": { "valueSet": [UNNECESSARY, DEPRECATED] },
        "markupMessageSupport": true,
    })
}
/// Texts a server was sent that are remembered, for what it says of an earlier one.
const REMEMBERED: usize = 8;
/// The numbers of the first and last requests of every server; those between are
/// numbered after them.
const INITIALIZE: u64 = 0;
const SHUTDOWN: u64 = 1;
/// The most requests remembered as unanswered.
const WAITING: usize = 256;
/// What a request nothing answers is answered with.
const NOT_FOUND: i64 = -32601;

/// Runs a language server's process.
pub trait Spawn: Send + Sync {
    fn spawn(&self, command: &[String], directory: &Path) -> io::Result<Process>;

    /// As `spawn`, in a process group of its own that is ended with it, for a program
    /// such as a debug adapter that starts others.
    fn spawn_group(&self, command: &[String], directory: &Path) -> io::Result<Process> {
        self.spawn(command, directory)
    }
}

/// A server that is running.
pub struct Process {
    /// What it reads.
    pub input: Box<dyn Write + Send>,
    /// What it writes.
    pub output: Box<dyn Read + Send>,
    /// Waits as long as given for it to end by itself, ends it if it has not, and
    /// sees to what is left of it.
    pub end: Box<dyn FnOnce(Duration) + Send>,
}

/// The program to run for a name. On macOS `lldb-dap` is found only under Xcode, so
/// when it is not on the path it is asked of `xcrun`, once.
fn resolved(
    program: &str,
    path: &std::ffi::OsStr,
    find: impl FnOnce() -> Option<String>,
) -> String {
    let there = std::env::split_paths(path).any(|place| place.join(program).is_file());
    match (cfg!(target_os = "macos"), program, there) {
        (true, "lldb-dap", false) => find().unwrap_or_else(|| program.to_owned()),
        _ => program.to_owned(),
    }
}

/// Runs the programs of this machine.
pub struct LocalSpawn;

impl Spawn for LocalSpawn {
    fn spawn_group(&self, command: &[String], directory: &Path) -> io::Result<Process> {
        use std::os::unix::process::CommandExt;
        let none = || io::Error::other("it has no command");
        let (program, arguments) = command.split_first().ok_or_else(none)?;
        let path = std::env::var_os("PATH").unwrap_or_default();
        let program = resolved(program, &path, vyne_script::health::xcrun_lldb_dap);
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(directory)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // shortcut: what an adapter writes to its standard error is lost, as a
            // language server's is; keep it in a log when one is needed.
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or_else(none)?;
        let output = child.stdout.take().ok_or_else(none)?;
        let group = rustix::process::Pid::from_child(&child);
        Ok(Process {
            input: Box::new(input),
            output: Box::new(output),
            end: Box::new(move |patience| {
                let until = Instant::now() + patience;
                while Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
                    thread::sleep(Duration::from_millis(10));
                }
                // What it started goes with it.
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
                let _ = child.kill();
                let _ = child.wait();
            }),
        })
    }

    fn spawn(&self, command: &[String], directory: &Path) -> io::Result<Process> {
        let none = || io::Error::other("it has no command");
        let (program, arguments) = command.split_first().ok_or_else(none)?;
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // shortcut: what a server writes to its standard error is lost; keep it
            // in a log when one is needed to find a fault.
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or_else(none)?;
        let output = child.stdout.take().ok_or_else(none)?;
        let pid = child.id();
        let root = directory.display();
        vyne_script::monitor::track(vyne_script::monitor::Tracked {
            pid,
            name: program.clone(),
            kind: "language server".to_owned(),
            started_by: "the server, for the files of a language".to_owned(),
            why: format!("answers about the code under {root}"),
            group: false,
            stop: vyne_script::monitor::Stop::Allowed(format!(
                "Completion, diagnostics, hover, go to definition and formatting from {program} \
                 stop in the buffers under {root} until it is started again."
            )),
        });
        Ok(Process {
            input: Box::new(input),
            output: Box::new(output),
            end: Box::new(move |patience| {
                let until = Instant::now() + patience;
                while Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
                    thread::sleep(Duration::from_millis(10));
                }
                let _ = child.kill();
                let _ = child.wait();
                vyne_script::monitor::forget(pid);
            }),
        })
    }
}

/// What a server's threads, and the one that finds roots, tell the core thread.
pub(crate) enum Heard {
    Rooted {
        buffer: BufferId,
        ticket: u64,
        roots: Vec<PathBuf>,
    },
    Message {
        link: u64,
        message: Value,
    },
    Ended {
        link: u64,
    },
    /// Files of the project that changed, by their paths within it.
    Watched {
        link: u64,
        changes: Vec<(PathBuf, u8)>,
    },
    /// Where the places an answer named are.
    Located {
        request: RequestId,
        places: Vec<Location>,
    },
    /// Where the places are that a code lens names, or a server asks to have shown.
    Shown {
        session: SessionId,
        places: Vec<Location>,
    },
    /// What a search of a project found.
    Searched {
        request: RequestId,
        symbols: Vec<ProjectSymbol>,
    },
}

/// What is to be done about what was heard.
pub(crate) enum Out {
    /// For the editor.
    Event(Event),
    /// For every user to read.
    Say(String),
    /// The same, of what a server is to go without, which the log of servers keeps.
    Refused(String),
}

type Hear = Arc<dyn Fn(Heard) + Send + Sync>;

struct Document {
    path: PathBuf,
    text: Text,
    version: Version,
    /// The servers it is for, each with what it calls the language.
    servers: Vec<(Arc<LanguageServer>, String)>,
    /// Tells this opening of the buffer from any other.
    ticket: u64,
}

/// What a client has been told of a document.
#[derive(Default)]
struct Told {
    language: String,
    /// The number of the text last sent, which goes up with each.
    number: i64,
    /// The latest texts sent, each with its number and the buffer's version. Empty
    /// until it is opened.
    texts: VecDeque<(i64, Version, Text)>,
    /// When the whole text is due, to a server that takes only that.
    due: Option<Instant>,
    lenses: lens::Lenses,
    /// What it last sent as wrong, as it said it, which code actions are asked
    /// with, as are those it answered with.
    wrong: Vec<Value>,
    pull: pull::Pull,
    /// The numbers it last gave of what the parts of the text are, with the name it
    /// gave them, which its changes to them are asked for by.
    colors: Option<(String, Vec<u32>)>,
    tokens: tokens::Due,
    hints: tokens::Due,
}

impl Told {
    fn remember(&mut self, version: Version, text: Text) {
        self.texts.push_back((self.number, version, text));
        if self.texts.len() > REMEMBERED {
            self.texts.pop_front();
        }
    }
}

/// How a server wants to be told of changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Syncing {
    None,
    Whole,
    Changes,
}

/// What a server said it does, as it started.
#[derive(Clone, Copy)]
struct Abilities {
    /// Positions count UTF-8 bytes, and otherwise UTF-16 units.
    utf8: bool,
    /// It is told of documents opened and closed.
    opening: bool,
    changes: Syncing,
    /// It is told of saving, and perhaps given the text then.
    saving: Option<bool>,
    /// It is told before a document is saved, and is asked then for changes.
    before_saving: bool,
    changes_before_saving: bool,
    /// The questions it answers: see [`ask::offers`].
    questions: u32,
    /// It offers code lenses, and perhaps resolves them.
    lenses: Option<bool>,
    /// It renames, and perhaps says first whether it can.
    renames: Option<bool>,
    /// It lays out a whole document, and a part of one.
    formats: bool,
    formats_ranges: bool,
    /// It offers code actions, and perhaps says the rest of one chosen.
    actions: Option<bool>,
    /// It searches the symbols of its project.
    searches: bool,
    /// It is asked for diagnostics, and says whether a change to one file may
    /// change those of another.
    pulls: Option<bool>,
    /// It gives the diagnostics of its whole project when asked.
    workspace_pulls: bool,
}

impl Abilities {
    fn of(capabilities: &Value) -> Self {
        let sync = &capabilities["textDocumentSync"];
        // A number alone says how changes are sent.
        let changes = sync.as_u64().or_else(|| sync["change"].as_u64());
        let saving = match &sync["save"] {
            // As other editors take a number: saving is told of, without the text.
            _ if sync.as_u64().is_some_and(|kind| kind != 0) => Some(false),
            Value::Bool(true) => Some(false),
            Value::Object(save) => Some(save.get("includeText") == Some(&Value::Bool(true))),
            _ => None,
        };
        Self {
            utf8: capabilities["positionEncoding"] == "utf-8",
            opening: sync
                .as_u64()
                .map_or(sync["openClose"] == true, |kind| kind != 0),
            changes: match changes {
                Some(1) => Syncing::Whole,
                Some(2) => Syncing::Changes,
                _ => Syncing::None,
            },
            saving,
            before_saving: sync["willSave"] == true,
            changes_before_saving: sync["willSaveWaitUntil"] == true,
            questions: ask::offered(capabilities),
            lenses: capabilities["codeLensProvider"]
                .as_object()
                .map(|lens| lens.get("resolveProvider") == Some(&Value::Bool(true))),
            renames: provides(capabilities, "renameProvider")
                .then(|| capabilities["renameProvider"]["prepareProvider"] == true),
            formats: provides(capabilities, "documentFormattingProvider"),
            formats_ranges: provides(capabilities, "documentRangeFormattingProvider"),
            actions: provides(capabilities, "codeActionProvider")
                .then(|| capabilities["codeActionProvider"]["resolveProvider"] == true),
            searches: provides(capabilities, "workspaceSymbolProvider"),
            pulls: capabilities["diagnosticProvider"]
                .as_object()
                .map(|one| one.get("interFileDependencies") == Some(&Value::Bool(true))),
            workspace_pulls: capabilities["diagnosticProvider"]["workspaceDiagnostics"] == true,
        }
    }
}

/// Whether a server's capabilities name something it does.
fn provides(capabilities: &Value, name: &str) -> bool {
    let provider = &capabilities[name];
    provider.is_object() || *provider == true
}

/// A server's process while there is one.
struct Link {
    id: u64,
    outgoing: SyncSender<Vec<u8>>,
    end: Option<Box<dyn FnOnce(Duration) + Send>>,
    started: Instant,
    /// The requests it has yet to answer, each with the part of the protocol it is.
    waiting: BTreeMap<u64, &'static str>,
    /// The part of the last notification it could do without, until it is next
    /// heard from.
    told: Option<&'static str>,
}

impl Link {
    fn send(&mut self, message: &Value) {
        let method = message["method"].as_str();
        if let Some(id) = message["id"].as_u64() {
            if let Some(part) = method.and_then(features::of) {
                if self.waiting.len() >= WAITING {
                    self.waiting.pop_first();
                }
                self.waiting.insert(id, part);
            }
        } else if let Some(part) = method.and_then(features::telling) {
            self.told = Some(part);
        }
        let body = message.to_string();
        let framed = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        if let Err(TrySendError::Full(_)) = self.outgoing.try_send(framed.into_bytes()) {
            // Its reader then says that it has ended.
            self.kill(Duration::ZERO);
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Ends the process, without waiting for that here.
    fn kill(&mut self, patience: Duration) -> Option<JoinHandle<()>> {
        let end = self.end.take()?;
        let ending = thread::Builder::new().name("vyne-lsp-end".to_owned());
        ending.spawn(move || end(patience)).ok()
    }

    /// Asks the server to leave, and sees that it does.
    // shortcut: its answer to `shutdown` is not waited for before `exit`; wait for
    // it if a server is found to lose something so.
    fn leave(mut self) -> Option<JoinHandle<()>> {
        self.send(&json!({ "jsonrpc": "2.0", "id": SHUTDOWN, "method": "shutdown" }));
        self.send(&json!({ "jsonrpc": "2.0", "method": "exit" }));
        self.kill(PATIENCE)
    }
}

struct Client {
    server: Arc<LanguageServer>,
    root: PathBuf,
    link: Option<Link>,
    /// None until it has answered `initialize`.
    abilities: Option<Abilities>,
    documents: BTreeMap<BufferId, Told>,
    /// What the server says of files no buffer is open for, as it said it.
    unopened: BTreeMap<PathBuf, Vec<Value>>,
    /// What it has said of its own accord lately, and when.
    heard: Vec<(String, Instant)>,
    /// How often it has stopped in a row.
    failures: usize,
    /// When to start it again.
    retry: Option<Instant>,
    /// When to end it, for want of documents.
    leave: Option<Instant>,
    /// The questions it has yet to answer, by the number each was sent with.
    /// Each with the text and the place it was put about.
    asked: BTreeMap<u64, Asked>,
    /// What it is asked, and asks, about changes.
    edits: edit::Edits,
    /// The requests about code lenses it has yet to answer, the same way.
    lensing: BTreeMap<u64, lens::Pending>,
    /// The requests for diagnostics it has yet to answer, each with the document
    /// and the number of the text.
    pulling: BTreeMap<u64, (BufferId, i64)>,
    /// The requests for the diagnostics of the whole project it has yet to answer.
    workspacing: BTreeSet<u64>,
    /// The requests for what the parts of a document are, in the same way, each with
    /// the answer it asked for changes to.
    coloring: BTreeMap<u64, (BufferId, i64, Option<String>)>,
    /// Requests for hints, the same way.
    hinting: BTreeMap<u64, (BufferId, i64)>,
    /// The commands it says it runs.
    executable: Vec<String>,
    /// When to ask it for signatures, if it gives them.
    triggers: Option<signature::Triggers>,
    /// The requests for signatures it has yet to answer.
    signing: BTreeMap<u64, RequestId>,
    /// After which characters it asks to be asked what completes, if it says that.
    completes: Option<Vec<char>>,
    /// After which characters it lays text out.
    formats_after: Vec<char>,
    /// Requests to do that which it has yet to answer.
    typing: BTreeMap<u64, typing::Pending>,
    /// The requests for completions it has yet to answer.
    completing: BTreeMap<u64, completion::Pending>,
    /// Whether it may say more of a candidate when asked, the candidates it can be
    /// asked about, and the questions about them it has yet to answer.
    explains: bool,
    candidates: BTreeMap<u64, (Value, Text)>,
    explaining: BTreeMap<u64, (RequestId, Text)>,
    /// The searches of its project it has yet to answer.
    searching: BTreeMap<u64, RequestId>,
    progress: progress::Progress,
    /// The capabilities last announced to it.
    announced: Value,
    /// What it last said it does.
    offers: Value,
    /// The parts of the protocol it is gone without, having refused them or stopped
    /// over them.
    refused: BTreeSet<&'static str>,
    /// The part it was last asked of as it stopped.
    suspect: Option<&'static str>,
    /// What it registered while running, and the following of files for it.
    registrations: watch::Registrations,
}

/// A question a server has been asked.
struct Asked {
    request: RequestId,
    query: Query,
    /// The place asked about: a buffer's text of a version, and an offset into it.
    buffer: BufferId,
    version: Version,
    about: Text,
    offset: usize,
    /// Whether this asks more about what a first answer named.
    further: bool,
}

fn answered(request: RequestId, answer: Answer) -> Out {
    Out::Event(Event::ServerAnswered { request, answer })
}

impl Client {
    fn start(&mut self, id: u64, spawn: &dyn Spawn, hear: &Hear) -> Option<Out> {
        self.forget();
        self.retry = None;
        let (mut params, problem) = match initialize(&self.server, &self.root) {
            Ok(made) => made,
            Err(why) => {
                let name = &self.server.name;
                let why = format!("cannot start the language server {name}: {why}");
                return Some(Out::Say(why));
            }
        };
        features::unannounced(&mut params, |part| self.spared(part));
        self.announced = params["capabilities"].clone();
        match connect(spawn, &self.server.command, &self.root, id, hear) {
            Ok(mut link) => {
                link.send(&json!({
                    "jsonrpc": "2.0", "id": INITIALIZE, "method": "initialize", "params": params,
                }));
                self.link = Some(link);
                problem.map(Out::Say)
            }
            Err(error) => {
                let name = &self.server.name;
                let program = self.server.command.first().map_or("", String::as_str);
                let why = match error.kind() {
                    io::ErrorKind::NotFound if self.root.is_dir() => {
                        format!("{program} is not on the PATH")
                    }
                    _ => error.to_string(),
                };
                Some(Out::Say(format!(
                    "cannot start the language server {name}: {why}"
                )))
            }
        }
    }

    /// Whether it goes without a part of the protocol.
    fn spared(&self, part: &str) -> bool {
        self.refused.contains(part) || self.server.disabled.iter().any(|one| one == part)
    }

    /// Takes what it says it does, without what it is spared.
    fn settle(&mut self) {
        let mut capabilities = self.offers.clone();
        features::unoffered(&mut capabilities, |part| self.spared(part));
        self.abilities = Some(Abilities::of(&capabilities));
        let commands = capabilities["executeCommandProvider"]["commands"].as_array();
        let commands = commands.into_iter().flatten().filter_map(Value::as_str);
        self.executable = commands.map(str::to_owned).collect();
        self.triggers = signature::Triggers::of(&capabilities);
        self.completes = completion::triggers(&capabilities);
        self.formats_after = typing::triggers(&capabilities);
        self.explains = capabilities["completionProvider"]["resolveProvider"] == true;
    }

    /// Takes note that a request was answered. One it says it has no answer for at
    /// all is not asked of it again.
    fn heard_of(&mut self, id: u64, message: &Value) -> Option<Out> {
        let part = self.link.as_mut()?.waiting.remove(&id)?;
        let unknown = message["error"]["code"].as_i64() == Some(NOT_FOUND);
        (unknown && self.refused.insert(part)).then(|| {
            self.settle();
            let name = &self.server.name;
            Out::Refused(format!(
                "the language server {name} refused {part}, and is not asked for it again"
            ))
        })
    }

    /// Forgets all that the process was told.
    fn forget(&mut self) {
        self.abilities = None;
        self.registrations = watch::Registrations::default();
        for told in self.documents.values_mut() {
            told.texts.clear();
            told.due = None;
            told.lenses = lens::Lenses::default();
            told.pull = pull::Pull::default();
            told.tokens = tokens::Due::default();
            told.colors = None;
            told.hints = tokens::Due::default();
        }
        self.lensing.clear();
        self.pulling.clear();
        self.workspacing.clear();
        self.coloring.clear();
        self.hinting.clear();
        self.typing.clear();
    }

    /// Opens a document, and gives its buffer what the server had said of its file
    /// while no buffer was open for it.
    fn open(&mut self, buffer: BufferId, document: &Document) -> Vec<Out> {
        let (Some(link), Some(abilities)) = (&mut self.link, self.abilities) else {
            return Vec::new();
        };
        let Some(told) = self.documents.get_mut(&buffer) else {
            return Vec::new();
        };
        told.number += 1;
        if abilities.opening {
            let item = json!({
                "uri": text::uri(&document.path),
                "languageId": told.language,
                "version": told.number,
                "text": text::whole(&document.text),
            });
            link.notify("textDocument/didOpen", json!({ "textDocument": item }));
        }
        told.remember(document.version, document.text.clone());
        told.lenses.soon();
        told.pull.soon();
        told.tokens.soon();
        told.hints.soon();
        let Some(said) = self.unopened.remove(&document.path) else {
            return Vec::new();
        };
        // What no longer fits the text is left out.
        let diagnostics = said
            .iter()
            .filter_map(|one| diagnostic(one, &document.text, abilities.utf8))
            .collect();
        told.wrong = said;
        let found = Event::Diagnostics {
            buffer,
            server: self.server.name.clone(),
            version: document.version,
            diagnostics,
        };
        vec![Out::Event(found), self.unopened_says(document.path.clone())]
    }

    /// Keeps what the server says of a file no buffer is open for, or forgets it
    /// once it says that nothing is wrong there.
    fn keep(&mut self, path: PathBuf, said: &[Value]) -> Option<Out> {
        if said.is_empty() {
            self.unopened.remove(&path)?;
        } else if self.unopened.len() < UNOPENED || self.unopened.contains_key(&path) {
            let said = said.iter().take(WRONG).cloned().collect();
            self.unopened.insert(path.clone(), said);
        } else {
            return None;
        }
        Some(self.unopened_says(path))
    }

    /// All that is now kept of a file with no buffer, for the list of diagnostics.
    fn unopened_says(&self, path: PathBuf) -> Out {
        let said = self.unopened.get(&path).into_iter().flatten();
        let found = said
            .filter_map(|one| {
                let at = &one["range"]["start"];
                let number = |name: &str| usize::try_from(at[name].as_u64()?).ok();
                let (line, column) = (number("line")?, number("character")?);
                let one = said_of(one, 0..0);
                Some(Unopened {
                    line,
                    // shortcut: the server counts characters, in UTF-16 units unless
                    // it agreed on bytes, and without the text they stand for bytes.
                    // Read the file when a column of this list has to be exact.
                    column,
                    severity: one.severity,
                    message: one.message,
                    source: one.source,
                })
            })
            .collect();
        Out::Event(Event::UnopenedDiagnostics {
            server: self.server.name.clone(),
            path,
            found,
        })
    }

    /// Forgets all that was kept of files with no buffer, as the server that would
    /// say when it stops being so no longer runs.
    fn forget_unopened(&mut self) -> Vec<Out> {
        let paths = std::mem::take(&mut self.unopened).into_keys();
        paths.map(|path| self.unopened_says(path)).collect()
    }

    /// Sends the new text of a document to a server that has the one before, as
    /// `contentChanges` make it from that.
    fn send_change(&mut self, buffer: BufferId, document: &Document, changes: Vec<Value>) {
        let (Some(link), Some(told)) = (&mut self.link, self.documents.get_mut(&buffer)) else {
            return;
        };
        told.number += 1;
        told.due = None;
        let named = json!({ "uri": text::uri(&document.path), "version": told.number });
        let params = json!({ "textDocument": named, "contentChanges": changes });
        link.notify("textDocument/didChange", params);
        told.remember(document.version, document.text.clone());
        told.lenses.soon();
        told.pull.soon();
        told.tokens.soon();
        told.hints.soon();
        // What another file is said to be wrong with may have changed with it.
        if self.abilities.is_some_and(|all| all.pulls == Some(true)) {
            self.documents
                .values_mut()
                .for_each(|told| told.pull.soon());
        }
    }

    fn change(&mut self, buffer: BufferId, before: &Text, applied: &Applied, document: &Document) {
        let Some(abilities) = self.abilities else {
            return;
        };
        let Some(told) = self.documents.get_mut(&buffer) else {
            return;
        };
        if told.texts.is_empty() {
            return;
        }
        match abilities.changes {
            Syncing::Changes => {
                let changes = text::content_changes(before, &applied.changes, abilities.utf8);
                self.send_change(buffer, document, changes);
            }
            Syncing::Whole => told.due = Some(Instant::now() + QUIET),
            Syncing::None => {}
        }
    }

    /// Sends a whole text that is due.
    fn flush(&mut self, buffer: BufferId, document: &Document) {
        let due = self
            .documents
            .get(&buffer)
            .is_some_and(|told| told.due.is_some());
        if due {
            let whole = json!({ "text": text::whole(&document.text) });
            self.send_change(buffer, document, vec![whole]);
        }
    }

    fn close(&mut self, buffer: BufferId, path: &Path) {
        let Some(told) = self.documents.remove(&buffer) else {
            return;
        };
        let opening = self.abilities.is_some_and(|abilities| abilities.opening);
        if let Some(link) = &mut self.link
            && opening
            && !told.texts.is_empty()
        {
            let named = json!({ "uri": text::uri(path) });
            link.notify("textDocument/didClose", json!({ "textDocument": named }));
        }
        if self.documents.is_empty() {
            self.leave = Some(Instant::now() + IDLE);
        }
    }

    /// Gives up on what its process has yet to answer.
    fn abandon(&mut self) -> impl Iterator<Item = Out> + use<> {
        let why = format!("the language server {} stopped", self.server.name);
        let edits = self.abandon_edits(&why);
        let asked = std::mem::take(&mut self.asked).into_values();
        let asked = asked.map(move |one| answered(one.request, Answer::Failed(why.clone())));
        let signing = std::mem::take(&mut self.signing).into_values();
        let signing = signing.map(|request| signature::answered(request, None));
        let completing = std::mem::take(&mut self.completing).into_values();
        let completing = completing.map(|one| completion::answered(one.request, None));
        let searching = std::mem::take(&mut self.searching).into_values();
        let searching = searching.map(|request| {
            let symbols = Vec::new();
            Out::Event(Event::ProjectSymbols { request, symbols })
        });
        let answers = asked.chain(signing).chain(completing).chain(searching);
        let explaining = std::mem::take(&mut self.explaining).into_values();
        let explaining =
            explaining.map(|(request, _)| completion::explained(request, &Value::Null, Vec::new()));
        self.candidates.clear();
        let ended = self.progress_ended();
        answers.chain(explaining).chain(edits).chain(ended)
    }

    fn folders(&self) -> Value {
        folders(&self.root)
    }

    /// Answers what a server asks, and gives anything it wants a user to read.
    fn asked(&mut self, id: Value, method: &str, params: &Value) -> Option<Out> {
        let mut said = None;
        let result = match method {
            "workspace/configuration" => {
                // What is wrong with the settings was said as the server started.
                let settings = self.settings().unwrap_or_default();
                let wanted = params["items"].as_array().into_iter().flatten();
                let found = wanted.map(|item| section(&settings, item["section"].as_str()));
                Ok(Value::Array(found.collect()))
            }
            "workspace/workspaceFolders" => Ok(self.folders()),
            "workspace/diagnostic/refresh" => {
                let all = self.documents.values_mut();
                all.for_each(|told| told.pull.soon());
                Ok(Value::Null)
            }
            "workspace/semanticTokens/refresh" => {
                let all = self.documents.values_mut();
                all.for_each(|told| told.tokens.soon());
                Ok(Value::Null)
            }
            "workspace/inlayHint/refresh" => {
                let all = self.documents.values_mut();
                all.for_each(|told| told.hints.soon());
                Ok(Value::Null)
            }
            "workspace/codeLens/refresh" => {
                let all = self.documents.values_mut();
                all.for_each(|told| told.lenses.soon());
                Ok(Value::Null)
            }
            "window/workDoneProgress/create" => Ok(Value::Null),
            // Nobody is there to be asked: it is read, and nothing it offers chosen.
            "window/showMessageRequest" => {
                said = Some(self.says(params));
                Ok(Value::Null)
            }
            _ => Err(json!({ "code": -32601, "message": format!("{method} is not supported") })),
        };
        let mut answer = json!({ "jsonrpc": "2.0", "id": id });
        match result {
            Ok(result) => answer["result"] = result,
            Err(error) => answer["error"] = error,
        }
        if let Some(link) = &mut self.link {
            link.send(&answer);
        }
        said
    }

    /// What a user has set for the server, null if nothing.
    fn settings(&self) -> Result<Value, String> {
        let read = |written: &str, what: &str| match written {
            "" => Ok(None),
            written => serde_json::from_str(written).map(Some).map_err(|error| {
                let name = &self.server.name;
                format!("the {what} of {name} are not JSON: {error}")
            }),
        };
        let mut settings = read(&self.server.settings, "settings")?.unwrap_or_default();
        if let Some(over) = read(&self.server.overrides, "settings set over its own")? {
            merge(&mut settings, over);
        }
        Ok(settings)
    }

    /// Puts the whole of a server's message in the log of them.
    fn logs(&self, params: &Value) -> Out {
        let message = params["message"].as_str().unwrap_or_default();
        let name = &self.server.name;
        let text = format!("{name}: {}", message.trim_end());
        Out::Event(Event::ServerLog { text })
    }

    /// Puts what a server reports of its working in the log of its messages.
    fn traced(&self, params: &Value) -> Out {
        let part = |name: &str| params[name].as_str().unwrap_or_default();
        let message = format!("{}\n{}", part("message"), part("verbose"));
        self.logs(&json!({ "message": message }))
    }

    fn says(&mut self, params: &Value) -> Out {
        let message = params["message"].as_str().unwrap_or_default();
        let first = message.lines().next().unwrap_or_default();
        self.aloud(format!("{}: {first}", self.server.name))
    }

    /// Says what a server says of its own accord, unless it said the same lately: then
    /// it is only logged, so that one that repeats itself does not hold the message area.
    // shortcut: only the same text is held back; a server that numbers or times its
    // messages still fills the area, and would need a rate limit.
    fn aloud(&mut self, text: String) -> Out {
        self.heard.retain(|(_, at)| at.elapsed() < AGAIN);
        if self.heard.iter().any(|(said, _)| *said == text) {
            return Out::Event(Event::ServerLog { text });
        }
        if self.heard.len() == HEARD {
            self.heard.remove(0);
        }
        self.heard.push((text.clone(), Instant::now()));
        Out::Say(text)
    }

    /// What a server's `publishDiagnostics` says of one of its documents.
    fn published(
        &mut self,
        params: &Value,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Option<Out> {
        self.diagnosed(params, documents, false)
    }

    /// Takes in what a server says is wrong with a document, whether it sent that
    /// or `asked` for it was.
    fn diagnosed(
        &mut self,
        params: &Value,
        documents: &BTreeMap<BufferId, Document>,
        asked: bool,
    ) -> Option<Out> {
        if self.spared("diagnostics") {
            return None;
        }
        let utf8 = self.abilities?.utf8;
        let path = text::path(params["uri"].as_str()?)?;
        let found = self.documents.iter().find(|(buffer, _)| {
            let document = documents.get(buffer);
            document.is_some_and(|document| document.path == path)
        });
        let Some((&buffer, told)) = found else {
            let said = params["diagnostics"].as_array()?;
            return (!asked).then(|| self.keep(path, said)).flatten();
        };
        // Positions are in the text it names, or in the last it was sent.
        let (_, version, text) = match params["version"].as_i64() {
            Some(number) => told.texts.iter().find(|(sent, ..)| *sent == number)?,
            None => told.texts.back()?,
        };
        let said = params["diagnostics"].as_array()?;
        let diagnostics = said.iter().filter_map(|one| diagnostic(one, text, utf8));
        let (version, diagnostics) = (*version, diagnostics.collect());
        let wrong = said.iter().take(WRONG).cloned().collect();
        let told = self.documents.get_mut(&buffer)?;
        let server = match asked {
            true => {
                told.pull.wrong = wrong;
                pull::slot(&self.server.name)
            }
            false => {
                told.wrong = wrong;
                self.server.name.clone()
            }
        };
        Some(Out::Event(Event::Diagnostics {
            buffer,
            server,
            version,
            diagnostics,
        }))
    }
}

fn diagnostic(said: &Value, text: &Text, utf8: bool) -> Option<Diagnostic> {
    let start = text::offset(text, &said["range"]["start"], utf8)?;
    let end = text::offset(text, &said["range"]["end"], utf8)?;
    Some(said_of(said, start..end.max(start)))
}

/// What a diagnostic says, of a range of a text.
fn said_of(said: &Value, range: Range<usize>) -> Diagnostic {
    let word = |value: &Value| match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    };
    // A message may come as Markdown, of which what it says is taken.
    let message = &said["message"];
    let mut message = match message["value"].as_str() {
        Some(marked) if message["kind"] == "markdown" => markdown::render(marked).text,
        Some(plain) => plain.to_owned(),
        None => word(message),
    };
    // The other places it is about, each on a line of its own.
    let related = said["relatedInformation"].as_array();
    for one in related.into_iter().flatten().take(RELATED) {
        let at = &one["location"];
        let file = at["uri"].as_str().and_then(text::path);
        let name = file.as_deref().and_then(Path::file_name);
        let line = at["range"]["start"]["line"].as_u64();
        if let (Some(name), Some(line), Some(says)) = (name, line, one["message"].as_str()) {
            let name = name.to_string_lossy();
            let says: Vec<_> = says.split_whitespace().collect();
            message += &format!("\n{name}:{}: {}", line.saturating_add(1), says.join(" "));
        }
    }
    let tags = said["tags"].as_array();
    let tagged = |one: u64| tags.is_some_and(|tags| tags.iter().any(|tag| *tag == one));
    Diagnostic {
        range,
        unused: tagged(UNNECESSARY),
        deprecated: tagged(DEPRECATED),
        severity: match said["severity"].as_u64() {
            Some(2) => Severity::Warning,
            Some(3) => Severity::Information,
            Some(4) => Severity::Hint,
            _ => Severity::Error,
        },
        message,
        source: word(&said["source"]),
        code: word(&said["code"]),
    }
}

/// Puts what is set over other settings into them, going into the objects both have.
fn merge(settings: &mut Value, over: Value) {
    match (settings, over) {
        (Value::Object(settings), Value::Object(over)) => {
            for (name, value) in over {
                merge(settings.entry(name).or_insert(Value::Null), value);
            }
        }
        (settings, over) => *settings = over,
    }
}

fn folders(root: &Path) -> Value {
    let name = root.file_name().unwrap_or(root.as_os_str());
    json!([{ "uri": text::uri(root), "name": name.to_string_lossy() }])
}

/// The settings a server asks for by a section's name, whose dots go into them, or
/// all of them without one. Null where nothing is set.
fn section(settings: &Value, name: Option<&str>) -> Value {
    let Some(name) = name.filter(|name| !name.is_empty()) else {
        return settings.clone();
    };
    let found = settings.get(name).or_else(|| {
        let mut parts = name.split('.');
        parts.try_fold(settings, |within, part| within.get(part))
    });
    found.cloned().unwrap_or_default()
}

/// The parameters of `initialize`, and what is wrong with the server's options, or
/// why it cannot be started with them.
fn initialize(server: &LanguageServer, root: &Path) -> Result<(Value, Option<String>), String> {
    let mut problem = None;
    let written = bridge::resolved(&server.options)?;
    let options = match written.as_str() {
        "" => Value::Null,
        written => serde_json::from_str(written).unwrap_or_else(|error| {
            let name = &server.name;
            problem = Some(format!("the options of {name} are not JSON: {error}"));
            Value::Null
        }),
    };
    // Only what is done is announced.
    let mut documents = json!({
        "synchronization": {
            "didSave": true,
            "willSave": true,
            "willSaveWaitUntil": true,
        },
        "publishDiagnostics": diagnostics_taken(),
    });
    ask::announce(&mut documents);
    documents["diagnostic"] = diagnostics_taken();
    documents["publishDiagnostics"]["versionSupport"] = true.into();
    documents["codeLens"] = json!({});
    documents["semanticTokens"] = tokens::announce();
    documents["inlayHint"] = json!({});
    documents["signatureHelp"] = signature::announce();
    documents["completion"] = completion::announce();
    documents["rename"] = json!({ "prepareSupport": true, "honorsChangeAnnotations": true });
    documents["formatting"] = json!({});
    documents["rangeFormatting"] = json!({});
    documents["onTypeFormatting"] = json!({});
    documents["codeAction"] = json!({
        "codeActionLiteralSupport": { "codeActionKind": { "valueSet": [
            "", "quickfix", "refactor", "refactor.extract", "refactor.inline",
            "refactor.rewrite", "source", "source.organizeImports",
        ] } },
        "isPreferredSupport": true,
        "disabledSupport": true,
        "dataSupport": true,
        "resolveSupport": { "properties": ["edit"] },
        "honorsChangeAnnotations": true,
    });
    let mut workspace = json!({
        "configuration": true,
        "workspaceFolders": true,
        "codeLens": { "refreshSupport": true },
        "diagnostics": { "refreshSupport": true },
        "semanticTokens": { "refreshSupport": true },
        "inlayHint": { "refreshSupport": true },
        "executeCommand": {},
    });
    edit::announce(&mut workspace);
    workspace["symbol"] = symbols::announce_search();
    watch::announce(&mut documents, &mut workspace);
    let mut params = json!({
        "processId": std::process::id(),
        "clientInfo": { "name": "Vyne", "version": env!("CARGO_PKG_VERSION") },
        "rootUri": text::uri(root),
        "rootPath": root.to_str(),
        "workspaceFolders": folders(root),
        "initializationOptions": options,
        "capabilities": {
            "general": { "positionEncodings": ["utf-8", "utf-16"] },
            "window": { "workDoneProgress": true, "showDocument": { "support": true } },
            "textDocument": documents,
            "workspace": workspace,
        },
    });
    if !server.trace.is_empty() {
        params["trace"] = server.trace.as_str().into();
    }
    // What is outside the protocol is only for the server known to read it: Dart's
    // takes this one to be wrong.
    let program = server.command.first().map(Path::new);
    let analyzer = "rust-analyzer";
    if server.name == analyzer || program.and_then(Path::file_name) == Some(analyzer.as_ref()) {
        params["capabilities"]["experimental"] = lens::announce();
    }
    Ok((params, problem))
}

/// Starts a server's process, and the threads that write to it and read it.
fn connect(
    spawn: &dyn Spawn,
    command: &[String],
    root: &Path,
    id: u64,
    hear: &Hear,
) -> io::Result<Link> {
    let mut process = spawn.spawn(command, root)?;
    let (outgoing, queued) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
    let mut input = process.input;
    thread::Builder::new()
        .name("vyne-lsp-write".to_owned())
        .spawn(move || {
            for message in queued {
                if input
                    .write_all(&message)
                    .and_then(|()| input.flush())
                    .is_err()
                {
                    break;
                }
            }
        })?;
    let hear = Arc::clone(hear);
    thread::Builder::new()
        .name("vyne-lsp-read".to_owned())
        .spawn(move || {
            let mut output = BufReader::new(&mut process.output);
            // shortcut: nothing holds back a server that says more than the editor
            // takes in; bound what is waiting if one is found to.
            while let Ok(Some(message)) = read(&mut output) {
                hear(Heard::Message { link: id, message });
            }
            hear(Heard::Ended { link: id });
        })?;
    Ok(Link {
        id,
        outgoing,
        end: Some(process.end),
        started: Instant::now(),
        waiting: BTreeMap::new(),
        told: None,
    })
}

/// The next message, or none at the end.
pub(crate) fn read(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    let mut headed = false;
    // What the heading held, for saying what was wrong with it.
    let mut seen = String::new();
    loop {
        let mut line = Vec::new();
        if input.by_ref().take(HEADING).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        // What a program prints before a message's heading, as Flutter's notice of a
        // new version, is passed over, even when the heading follows it on its line.
        if line.is_empty() {
            if headed {
                break;
            }
            continue;
        }
        if seen.len() < 200 {
            seen.extend(line.chars().take(200).chain(['\n']));
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.to_ascii_lowercase();
            if name.ends_with("content-length") {
                length = value.trim().parse::<usize>().ok();
            }
            headed |= name.ends_with("content-length") || name.ends_with("content-type");
        }
    }
    let wrong = || {
        let seen = seen.trim_end().escape_debug();
        io::Error::other(format!(
            "a message of no length that can be read; it began {seen}"
        ))
    };
    let length = length.filter(|&length| length <= BODY).ok_or_else(wrong)?;
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(io::Error::other)
}

/// The language servers there are.
pub(crate) struct Servers {
    spawn: Arc<dyn Spawn>,
    hear: Hear,
    /// Looks for projects' roots, and says where places are in their files, which
    /// takes reading from disk.
    reader: Pool,
    clients: Vec<Client>,
    documents: BTreeMap<BufferId, Document>,
    /// The buffers whose hints are wanted.
    hinted: BTreeSet<BufferId>,
    /// The last number given to an opening or a link.
    last: u64,
    /// The questions for symbols not to be waited for beyond a time.
    listing: Vec<(RequestId, Instant)>,
    /// The searches of a project that are waited for, and until when.
    searches: Vec<(RequestId, Instant)>,
    /// What is on its way from one server to another.
    bridge: bridge::Bridge,
    /// The completions asked of several servers at once.
    gathering: Vec<completion::Gathering>,
    saves: saving::Saves,
    operations: operating::Operations,
}

impl Servers {
    pub(crate) fn new(spawn: Arc<dyn Spawn>, hear: Hear) -> io::Result<Self> {
        Ok(Self {
            spawn,
            hear,
            reader: Pool::new("lsp-reader", 1)?,
            clients: Vec::new(),
            documents: BTreeMap::new(),
            hinted: BTreeSet::new(),
            last: 0,
            listing: Vec::new(),
            searches: Vec::new(),
            bridge: bridge::Bridge::default(),
            gathering: Vec::new(),
            saves: saving::Saves::default(),
            operations: operating::Operations::default(),
        })
    }

    pub(crate) fn job(&mut self, job: DocumentJob) -> Vec<Out> {
        let out = self.work(job);
        self.pass_on();
        self.gathered(out)
    }

    fn work(&mut self, job: DocumentJob) -> Vec<Out> {
        match job {
            DocumentJob::Open {
                buffer,
                path,
                snapshot,
                servers,
            } => {
                self.last += 1;
                let ticket = self.last;
                let markers: Vec<_> = servers
                    .iter()
                    .map(|(server, _)| server.roots.clone())
                    .collect();
                let (named, hear) = (path.clone(), Arc::clone(&self.hear));
                self.reader.submit(move || {
                    let roots = markers
                        .iter()
                        .map(|markers| vyne_core::project::server_root(&named, markers));
                    hear(Heard::Rooted {
                        buffer,
                        ticket,
                        roots: roots.collect(),
                    });
                });
                let document = Document {
                    path,
                    text: snapshot.text,
                    version: snapshot.version,
                    servers,
                    ticket,
                };
                self.documents.insert(buffer, document);
                Vec::new()
            }
            DocumentJob::Saving {
                request,
                buffer,
                version,
            } => self.will_save(request, buffer, version),
            DocumentJob::TypedFormat {
                session,
                buffer,
                version,
                offset,
                typed,
                tab_size,
                spaces,
            } => {
                self.format_typed(typing::Typed {
                    session,
                    buffer,
                    version,
                    offset,
                    typed,
                    tab_size,
                    spaces,
                });
                Vec::new()
            }
            DocumentJob::Hints { buffer, wanted } => {
                match wanted {
                    true => self.hinted.insert(buffer),
                    false => self.hinted.remove(&buffer),
                };
                for client in &mut self.clients {
                    if let Some(told) = client.documents.get_mut(&buffer) {
                        told.hints.soon();
                    }
                }
                Vec::new()
            }
            DocumentJob::Saved { buffer } => {
                self.saved(buffer);
                Vec::new()
            }
            DocumentJob::Close { buffer } => self.closed(buffer),
            DocumentJob::Ask {
                request,
                buffer,
                version,
                offset,
                query,
            } => match self.ask(0, request, buffer, version, offset, query) {
                Ok(Some(answer)) => vec![answered(request, answer)],
                Ok(None) => {
                    if query == Query::Symbols {
                        self.listing.push((request, Instant::now() + LISTING));
                    }
                    Vec::new()
                }
                Err(why) => vec![answered(request, Answer::Failed(why.to_owned()))],
            },
            DocumentJob::Signature {
                request,
                buffer,
                version,
                offset,
                typed,
                again,
                manual,
                replaces,
            } => {
                // A server that still had the last question had reason to be asked.
                let again = replaces.is_some_and(|old| self.forget(old)) || again;
                let wanted = signature::Wanted {
                    request,
                    offset,
                    typed,
                    again,
                    manual,
                };
                match self.signature(wanted, buffer, version) {
                    true => Vec::new(),
                    false => vec![signature::answered(request, None)],
                }
            }
            DocumentJob::Complete {
                request,
                buffer,
                version,
                offset,
                typed,
                word,
                more,
                replaces,
            } => {
                if let Some(old) = replaces {
                    self.forget(old);
                }
                let wanted = completion::Wanted {
                    request,
                    offset,
                    typed,
                    word,
                    more,
                };
                match self.complete(wanted, buffer, version) {
                    true => Vec::new(),
                    false => vec![completion::answered(request, None)],
                }
            }
            DocumentJob::Rewrite {
                session,
                command,
                buffer,
                version,
                ask,
            } => {
                let again = edit::Again {
                    session,
                    command,
                    buffer,
                    version,
                    ask,
                };
                match self.rewrite(0, &again) {
                    Ok(()) => Vec::new(),
                    Err(why) => {
                        self.last += 1;
                        let token = SHUTDOWN + self.last;
                        vec![edit::refused(session, again.command, token, why.to_owned())]
                    }
                }
            }
            DocumentJob::Waiting { session } => {
                let mut clients = self.clients.iter();
                let waiting = clients.find_map(|client| client.waiting_question(session));
                // One offering nothing says there is none.
                vec![waiting.unwrap_or(Out::Event(Event::ServerQuestion {
                    session,
                    token: 0,
                    text: String::new(),
                    titles: Vec::new(),
                }))]
            }
            DocumentJob::Chosen { token, title } => {
                for client in &mut self.clients {
                    client.chose(token, title.as_deref());
                }
                Vec::new()
            }
            DocumentJob::Edited { token, failed } => {
                if let Some(out) = self.operation_edited(token, failed.as_deref()) {
                    return out;
                }
                self.last += 1;
                let id = SHUTDOWN + self.last;
                for client in &mut self.clients {
                    client.edited(token, failed.as_deref(), &self.documents, id);
                }
                Vec::new()
            }
            DocumentJob::RunAction {
                session,
                buffer,
                key,
            } => {
                let (documents, last) = (&self.documents, &mut self.last);
                let mut clients = self.clients.iter_mut();
                let run = clients
                    .find_map(|client| client.run_action(session, buffer, key, documents, last));
                run.unwrap_or_else(|| Some(Out::Say("That is no longer offered".to_owned())))
                    .into_iter()
                    .collect()
            }
            DocumentJob::RunLens {
                session,
                buffer,
                key,
            } => {
                self.last += 1;
                let id = SHUTDOWN + self.last;
                let documents = &self.documents;
                let mut clients = self.clients.iter_mut();
                let run =
                    clients.find_map(|client| client.run_lens(session, buffer, key, documents, id));
                match run {
                    Some(lens::Ran::Done(out)) => out.into_iter().collect(),
                    // The editor runs the command once the session is free.
                    Some(lens::Ran::Run(told)) => vec![Out::Event(Event::TaskFinished {
                        session,
                        command: "run-code-lens".to_owned(),
                        name: "code lens".to_owned(),
                        result: Ok(told),
                    })],
                    Some(lens::Ran::Debug(told)) => vec![Out::Event(Event::TaskFinished {
                        session,
                        command: "run-code-lens".to_owned(),
                        name: "code lens".to_owned(),
                        result: Ok(told),
                    })],
                    Some(lens::Ran::Show(found, utf8)) => {
                        self.place(found, utf8, move |places| Heard::Shown { session, places });
                        Vec::new()
                    }
                    None => vec![Out::Say("that code lens is no longer offered".to_owned())],
                }
            }
            DocumentJob::Search {
                request,
                buffer,
                query,
            } => self.search(request, buffer, &query),
            DocumentJob::Explain { request, key } => {
                self.last += 1;
                let id = SHUTDOWN + self.last;
                let mut clients = self.clients.iter_mut();
                match clients.any(|client| client.ask_explanation(request, key, id)) {
                    true => Vec::new(),
                    false => vec![completion::explained(request, &Value::Null, Vec::new())],
                }
            }
            DocumentJob::Forget { request } => {
                self.forget(request);
                Vec::new()
            }
            DocumentJob::FilesChanged(changes) => {
                for client in &mut self.clients {
                    client.files_changed(&changes);
                }
                Vec::new()
            }
            DocumentJob::FilesWillChange {
                session,
                changes,
                command,
                data,
            } => self.files_will_change(session, &changes, command, data),
            DocumentJob::WorkspaceDiagnostics { buffer } => {
                let mut out = Vec::new();
                for client in &mut self.clients {
                    if client.documents.contains_key(&buffer) {
                        self.last += 1;
                        out.push(client.ask_workspace_diagnostics(SHUTDOWN + self.last));
                    }
                }
                if out.is_empty() {
                    out.push(Out::Say("No language server serves this buffer".to_owned()));
                }
                out
            }
            DocumentJob::Restart { buffer } => {
                let mut out = Vec::new();
                for client in &mut self.clients {
                    if !client.documents.contains_key(&buffer) {
                        continue;
                    }
                    if let Some(mut link) = client.link.take() {
                        link.kill(Duration::ZERO);
                    }
                    client.failures = 0;
                    // Everything is tried again when asked for.
                    client.refused.clear();
                    client.suspect = None;
                    out.extend(client.abandon());
                    out.extend(client.forget_unopened());
                    self.last += 1;
                    out.extend(client.start(self.last, &*self.spawn, &self.hear));
                }
                out
            }
        }
    }

    /// Puts a question to the first server of a document that answers it, from the
    /// one at a place among them on.
    fn ask(
        &mut self,
        from: usize,
        request: RequestId,
        buffer: BufferId,
        version: Version,
        offset: usize,
        query: Query,
    ) -> Result<Option<Answer>, &'static str> {
        let document = self.documents.get(&buffer);
        let document = document.filter(|document| document.version == version);
        let document = document.ok_or("the language server has not got this text")?;
        // Until the root is found there is no server to ask.
        let (mut any, mut starting) = (false, false);
        for client in self.clients.iter_mut().skip(from) {
            if !client.documents.contains_key(&buffer) {
                continue;
            }
            any = true;
            let Some(abilities) = client.abilities else {
                starting |= client.link.is_some();
                continue;
            };
            if client.link.is_none() || !ask::offers(abilities.questions, query) {
                continue;
            }
            // A server that cannot say whether it can rename is taken to be able.
            if query == Query::PrepareRename && abilities.renames != Some(true) {
                let name = ask::word_at(&document.text, offset);
                return Ok(Some(Answer::Told(name)));
            }
            client.flush(buffer, document);
            let position = text::position(&document.text, offset, abilities.utf8);
            self.last += 1;
            let id = SHUTDOWN + self.last;
            let message = match query {
                Query::CodeActions => {
                    let asked = client.actions_at(buffer, offset, &self.documents, id);
                    asked.ok_or("the language server has not got this text")?
                }
                _ => ask::request(id, query, &document.path, position),
            };
            let asked = Asked {
                request,
                query,
                buffer,
                version,
                about: document.text.clone(),
                offset,
                further: false,
            };
            client.asked.insert(id, asked);
            if let Some(link) = &mut client.link {
                link.send(&message);
            }
            return Ok(None);
        }
        Err(match starting || !any {
            true => "the language server is still starting",
            false => "no language server here can answer that",
        })
    }

    /// Asks the first server of a document that can, past the first `from`, for
    /// changes to it.
    fn rewrite(&mut self, from: usize, again: &edit::Again) -> Result<(), &'static str> {
        let buffer = again.buffer;
        let document = self.documents.get(&buffer);
        if document.is_none_or(|document| document.version != again.version) {
            return Err("the language server has not got this text");
        }
        let (mut any, mut starting) = (false, false);
        for client in self.clients.iter_mut().skip(from) {
            if !client.documents.contains_key(&buffer) {
                continue;
            }
            any = true;
            starting |= client.abilities.is_none() && client.link.is_some();
            self.last += 1;
            let id = SHUTDOWN + self.last;
            if client.ask_rewrite(again, &self.documents, id) {
                return Ok(());
            }
        }
        Err(match starting || !any {
            true => "the language server is still starting",
            false => "no language server here can do that",
        })
    }

    /// Asks the first server of a document that has reason to be asked for a
    /// signature.
    fn signature(&mut self, wanted: signature::Wanted, buffer: BufferId, version: Version) -> bool {
        let document = self.documents.get(&buffer);
        let Some(document) = document.filter(|document| document.version == version) else {
            return false;
        };
        for client in &mut self.clients {
            if client.documents.contains_key(&buffer) {
                self.last += 1;
                let id = SHUTDOWN + self.last;
                if client.ask_signature(wanted, buffer, document, id) {
                    return true;
                }
            }
        }
        false
    }

    /// Asks the first server of a document that lays text out after the character
    /// typed to do so.
    fn format_typed(&mut self, wanted: typing::Typed) {
        let document = self.documents.get(&wanted.buffer);
        let Some(document) = document.filter(|document| document.version == wanted.version) else {
            return;
        };
        for client in &mut self.clients {
            if client.documents.contains_key(&wanted.buffer) {
                self.last += 1;
                let id = SHUTDOWN + self.last;
                if client.ask_typed(wanted, document, id) {
                    return;
                }
            }
        }
    }

    /// Asks the first server of a document that has reason to be asked what
    /// completes a word.
    fn complete(&mut self, wanted: completion::Wanted, buffer: BufferId, version: Version) -> bool {
        let document = self.documents.get(&buffer);
        let Some(document) = document.filter(|document| document.version == version) else {
            return false;
        };
        let mut asked = 0;
        for client in &mut self.clients {
            if client.documents.contains_key(&buffer) {
                self.last += 1;
                let id = SHUTDOWN + self.last;
                asked += usize::from(client.ask_completion(wanted, buffer, document, id));
            }
        }
        if asked > 1 {
            let gathering = completion::Gathering::new(wanted.request, asked);
            self.gathering.push(gathering);
        }
        asked > 0
    }

    /// Tells a server that an answer is no longer wanted. Says whether one had still
    /// to give it.
    fn forget(&mut self, forgotten: RequestId) -> bool {
        self.gathering.retain(|one| one.request != forgotten);
        self.searches.retain(|&(request, _)| request != forgotten);
        let mut waited = false;
        for client in &mut self.clients {
            let mut asked = client.asked.iter();
            let found = asked.find(|(_, one)| one.request == forgotten);
            let mut signing = client.signing.iter();
            let signed = signing.find(|(_, request)| **request == forgotten);
            let mut completing = client.completing.iter();
            let completed = completing.find(|(_, one)| one.request == forgotten);
            let mut searching = client.searching.iter();
            let searched = searching.find(|(_, request)| **request == forgotten);
            let found = found.map(|(&id, _)| id);
            let found = found.or(signed.map(|(&id, _)| id));
            let found = found.or(searched.map(|(&id, _)| id));
            let mut explaining = client.explaining.iter();
            let explained = explaining.find(|(_, (request, _))| *request == forgotten);
            let found = found.or(explained.map(|(&id, _)| id));
            if let Some(id) = found.or(completed.map(|(&id, _)| id)) {
                client.searching.remove(&id);
                client.asked.remove(&id);
                client.signing.remove(&id);
                client.completing.remove(&id);
                client.explaining.remove(&id);
                waited = true;
                if let Some(link) = &mut client.link {
                    link.notify("$/cancelRequest", json!({ "id": id }));
                }
            }
        }
        waited
    }

    /// Takes a server's answer to a question. Where places are is found on another
    /// thread, which has it heard again.
    fn reply(&mut self, link: u64, id: u64, message: &Value) -> Vec<Out> {
        if self.answered_between(id, message) {
            return Vec::new();
        }
        let of = |client: &Client| client.link.as_ref().is_some_and(|l| l.id == link);
        let Some(index) = self.clients.iter().position(of) else {
            return Vec::new();
        };
        if let Some(asked) = self.clients[index].asked.get(&id)
            && ask::goes_on(asked.query, message)
        {
            let &Asked {
                request,
                query,
                buffer,
                version,
                offset,
                ..
            } = asked;
            // The next that can may know what this one does not.
            if let Ok(None) = self.ask(index + 1, request, buffer, version, offset, query) {
                self.clients[index].asked.remove(&id);
                return Vec::new();
            }
        }
        if let Some(out) = self.would_operate(index, id, message) {
            return out;
        }
        if let Some(out) = self.would_save(index, id, message) {
            return vec![out];
        }
        if self.searched(index, id, message) {
            return Vec::new();
        }
        if let Some(again) = self.clients[index].left_to_others(id, message)
            && self.rewrite(index + 1, &again).is_ok()
        {
            self.clients[index].leave(id);
            return Vec::new();
        }
        let client = &mut self.clients[index];
        if let Some(pending) = client.completing.remove(&id) {
            return vec![client.completed(&pending, message, &mut self.last)];
        }
        if let Some((request, text)) = client.explaining.remove(&id) {
            let said = &message["result"];
            let utf8 = client.abilities.is_some_and(|all| all.utf8);
            let also = completion::further(said, &text, utf8).unwrap_or_default();
            return vec![completion::explained(request, said, also)];
        }
        if let Some(request) = client.signing.remove(&id) {
            // One the server could not give is none.
            let help = signature::read(&message["result"]);
            return vec![signature::answered(request, help)];
        }
        if let Some(pending) = client.typing.remove(&id) {
            let said = client.typed(pending, message, &self.documents);
            return said.into_iter().collect();
        }
        if let Some((buffer, number)) = client.hinting.remove(&id) {
            let said = client.hinted(buffer, number, message);
            return said.into_iter().collect();
        }
        if let Some((buffer, number, previous)) = client.coloring.remove(&id) {
            let said = client.colored(buffer, number, previous, message, &self.documents);
            return said.into_iter().collect();
        }
        if client.workspacing.remove(&id) {
            return client.workspace_pulled(message, &self.documents);
        }
        if let Some((buffer, number)) = client.pulling.remove(&id) {
            let said = client.pulled(buffer, number, message, &self.documents);
            return said.into_iter().collect();
        }
        if let Some(pending) = client.lensing.remove(&id) {
            let out = client.lensed(pending, message, &mut self.last);
            return out.into_iter().collect();
        }
        if let Some(out) = client.rewritten(id, message, &self.documents) {
            return vec![out];
        }
        if let Some(out) = client.resolved(id, message, &self.documents, &mut self.last) {
            return out.into_iter().collect();
        }
        let Some(asked) = client.asked.remove(&id) else {
            return Vec::new();
        };
        let Asked {
            request,
            query,
            buffer,
            version,
            about,
            offset,
            further,
        } = asked;
        if let Some(error) = message.get("error") {
            let why = error["message"].as_str().unwrap_or("no reason given");
            let why = format!("{}: {why}", client.server.name);
            return vec![answered(request, Answer::Failed(why))];
        }
        let result = &message["result"];
        if query == Query::Hover {
            return vec![answered(request, Answer::Told(ask::told(result)))];
        }
        let utf8 = client.abilities.is_some_and(|abilities| abilities.utf8);
        if query == Query::PrepareRename {
            let name = ask::renaming(result, &about, offset, utf8);
            return vec![answered(request, name)];
        }
        if query == Query::CodeActions {
            let offered = client.offer(id, result, &mut self.last);
            return vec![answered(request, Answer::Offered(offered))];
        }
        let ranged = match query {
            Query::Highlights => Some(ask::ranges as fn(&Value, &Text, bool) -> _),
            Query::Folds => Some(ask::folds as _),
            Query::Selections => Some(ask::selections as _),
            Query::LinkedRanges => Some(ask::linked as _),
            _ => None,
        };
        if let Some(read) = ranged {
            let ranges = read(result, &about, utf8);
            return vec![answered(request, Answer::Ranges(ranges))];
        }
        if query == Query::Symbols {
            let symbols = symbols::read(result, &about, utf8);
            return vec![answered(request, Answer::Symbols(symbols))];
        }
        if query == Query::Moniker {
            return vec![answered(request, Answer::Told(ask::moniker(result)))];
        }
        // What is to be asked next, of a hierarchy or of a link that has yet to
        // say where it goes.
        let next = match ask::further(query) {
            // shortcut: the first of what is there is asked about; choose among
            // them if a server is found to name several.
            Some(method) if !further => result.get(0).map(|item| (method, json!({ "item": item }))),
            _ => None,
        };
        let next = if query == Query::Link {
            let link = match further {
                true => Some(result),
                false => ask::link_at(result, &about, offset, utf8),
            };
            let Some(link) = link else {
                let why = "No link at the cursor".to_owned();
                return vec![answered(request, Answer::Failed(why))];
            };
            let resolves = client.offers["documentLinkProvider"]["resolveProvider"] == true;
            if link["target"].is_null() && !further && resolves {
                Some(("documentLink/resolve", link.clone()))
            } else {
                match ask::target(link) {
                    Ok(found) => self.place(vec![found], utf8, move |places| Heard::Located {
                        request,
                        places,
                    }),
                    Err(why) => return vec![answered(request, Answer::Failed(why))],
                }
                return Vec::new();
            }
        } else {
            next
        };
        if let (Some((method, params)), Some(link)) = (next, &mut client.link) {
            self.last += 1;
            let id = SHUTDOWN + self.last;
            let asked = Asked {
                request,
                query,
                buffer,
                version,
                about,
                offset,
                further: true,
            };
            client.asked.insert(id, asked);
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            return Vec::new();
        }
        let found = match ask::further(query) {
            Some(_) if further => ask::related(query, result),
            // Nothing was there to ask about.
            Some(_) => Vec::new(),
            None => ask::found(result),
        };
        self.place(found, utf8, move |places| Heard::Located {
            request,
            places,
        });
        Vec::new()
    }

    /// Finds on another thread where in their files places are, and has what `heard`
    /// makes of them heard.
    fn place(
        &mut self,
        found: Vec<ask::Found>,
        utf8: bool,
        heard: impl FnOnce(Vec<Location>) -> Heard + Send + 'static,
    ) {
        // The text of a document is what is on screen, whatever its file holds.
        let open: BTreeMap<_, _> = self
            .documents
            .values()
            .filter(|document| found.iter().any(|place| place.path == document.path))
            .map(|document| (document.path.clone(), document.text.clone()))
            .collect();
        let hear = Arc::clone(&self.hear);
        self.reader
            .submit(move || hear(heard(ask::locate(found, open, utf8))));
    }

    /// Follows a change to a buffer. One that does not follow on from the copy kept
    /// closes the document, and false is returned: it is to be opened again.
    pub(crate) fn changed(&mut self, buffer: BufferId, applied: &Applied) -> bool {
        let Some(document) = self.documents.get_mut(&buffer) else {
            return true;
        };
        // A change made before the text the document was opened with is in it.
        let (version, next) = (document.version.number(), applied.version.number());
        if next <= version {
            return true;
        }
        let before = document.text.clone();
        if next != version + 1 || applied.changes.apply(&mut document.text).is_err() {
            // It is opened again at once, and given back what this keeps.
            let _ = self.closed(buffer);
            return false;
        }
        document.version = applied.version;
        for client in &mut self.clients {
            client.change(buffer, &before, applied, document);
        }
        true
    }

    fn saved(&mut self, buffer: BufferId) {
        let Some(document) = self.documents.get(&buffer) else {
            return;
        };
        for client in &mut self.clients {
            client.flush(buffer, document);
            let Some(with_text) = client.abilities.and_then(|abilities| abilities.saving) else {
                continue;
            };
            if client.spared("did-save") {
                continue;
            }
            let (Some(link), true) = (&mut client.link, client.documents.contains_key(&buffer))
            else {
                continue;
            };
            let mut params = json!({ "textDocument": { "uri": text::uri(&document.path) } });
            if with_text {
                params["text"] = text::whole(&document.text).into();
            }
            link.notify("textDocument/didSave", params);
        }
    }

    /// Whether a server is still laying a text out.
    pub(crate) fn formatting(&self) -> bool {
        self.clients.iter().any(Client::formatting)
    }

    /// Closes the documents of a buffer. What was wrong in its file stays so until
    /// a server says otherwise, and is kept as that of a file with no buffer.
    pub(crate) fn closed(&mut self, buffer: BufferId) -> Vec<Out> {
        self.hinted.remove(&buffer);
        let mut out = Vec::new();
        if let Some(document) = self.documents.remove(&buffer) {
            for client in &mut self.clients {
                let told = client.documents.get(&buffer);
                let wrong = told.map(|told| told.wrong.clone()).unwrap_or_default();
                client.close(buffer, &document.path);
                out.extend(client.keep(document.path.clone(), &wrong));
            }
        }
        out
    }

    pub(crate) fn heard(&mut self, heard: Heard) -> Vec<Out> {
        let out = self.take_in(heard);
        self.pass_on();
        self.gathered(out)
    }

    fn take_in(&mut self, heard: Heard) -> Vec<Out> {
        match heard {
            Heard::Rooted {
                buffer,
                ticket,
                roots,
            } => self.rooted(buffer, ticket, roots),
            Heard::Message { link, message } => {
                // A server that speaks has not stopped over what it was last told.
                let mut links = self.clients.iter_mut().filter_map(|one| one.link.as_mut());
                if let Some(spoke) = links.find(|one| one.id == link) {
                    spoke.told = None;
                }
                let method = message["method"].as_str();
                if let (Some(method), None) = (method, message.get("id"))
                    && self.forwarded(link, method, &message["params"])
                {
                    return Vec::new();
                }
                let of = |client: &&mut Client| client.link.as_ref().is_some_and(|l| l.id == link);
                let Some(client) = self.clients.iter_mut().find(of) else {
                    return Vec::new();
                };
                let params = &message["params"];
                let out = match (message["method"].as_str(), message.get("id")) {
                    (Some("workspace/applyEdit"), Some(id)) => {
                        self.last += 1;
                        let token = SHUTDOWN + self.last;
                        client.apply_asked(id.clone(), params, &self.documents, token)
                    }
                    (Some("window/showDocument"), Some(id)) => {
                        if let Some((session, place, utf8)) = client.show_asked(id.clone(), params)
                        {
                            let heard = move |places| Heard::Shown { session, places };
                            self.place(vec![place], utf8, heard);
                        }
                        None
                    }
                    (Some(method @ "window/showMessageRequest"), Some(id)) => {
                        self.last += 1;
                        let token = SHUTDOWN + self.last;
                        let put = client.question_asked(id, params, token);
                        put.or_else(|| client.asked(id.clone(), method, params))
                    }
                    (
                        Some(
                            method @ ("client/registerCapability" | "client/unregisterCapability"),
                        ),
                        Some(id),
                    ) => client.registration(id, method, params, &self.hear),
                    (Some(method), Some(id)) => client.asked(id.clone(), method, params),
                    (Some("textDocument/publishDiagnostics"), None) => {
                        client.published(params, &self.documents)
                    }
                    (Some("$/progress"), None) => client.progressed(link, params),
                    // Errors and warnings are read out; the rest is only logged.
                    (Some("window/showMessage"), None) => {
                        let loud = params["type"].as_u64().is_some_and(|kind| kind <= 2);
                        Some(match loud {
                            true => client.says(params),
                            false => client.logs(params),
                        })
                    }
                    (Some("window/logMessage"), None) => Some(client.logs(params)),
                    (Some("$/logTrace"), None) => Some(client.traced(params)),
                    (None, Some(id)) if id == INITIALIZE && client.abilities.is_none() => {
                        return self.initialized(link, &message);
                    }
                    (None, Some(id)) => {
                        let Some(id) = id.as_u64() else {
                            return Vec::new();
                        };
                        let refused = client.heard_of(id, &message);
                        let reply = self.reply(link, id, &message);
                        return refused.into_iter().chain(reply).collect();
                    }
                    _ => None,
                };
                out.into_iter().collect()
            }
            Heard::Ended { link } => self.ended(link),
            Heard::Watched { link, changes } => {
                let of = |client: &&mut Client| client.link.as_ref().is_some_and(|l| l.id == link);
                if let Some(client) = self.clients.iter_mut().find(of) {
                    client.watched(&changes);
                }
                Vec::new()
            }
            Heard::Located { request, places } => {
                vec![answered(request, Answer::Places(places))]
            }
            Heard::Shown { session, places } => {
                vec![Out::Event(Event::ServerPlaces { session, places })]
            }
            Heard::Searched { request, symbols } => {
                vec![Out::Event(Event::ProjectSymbols { request, symbols })]
            }
        }
    }

    fn rooted(&mut self, buffer: BufferId, ticket: u64, roots: Vec<PathBuf>) -> Vec<Out> {
        let document = self.documents.get(&buffer);
        let Some(document) = document.filter(|document| document.ticket == ticket) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for ((server, language), root) in document.servers.iter().zip(roots) {
            let found = self
                .clients
                .iter()
                .position(|client| Arc::ptr_eq(&client.server, server) && client.root == root);
            let index = found.unwrap_or_else(|| {
                let mut client = Client {
                    server: Arc::clone(server),
                    root,
                    link: None,
                    abilities: None,
                    documents: BTreeMap::new(),
                    unopened: BTreeMap::new(),
                    heard: Vec::new(),
                    failures: 0,
                    retry: None,
                    leave: None,
                    asked: BTreeMap::new(),
                    edits: edit::Edits::default(),
                    lensing: BTreeMap::new(),
                    pulling: BTreeMap::new(),
                    workspacing: BTreeSet::new(),
                    coloring: BTreeMap::new(),
                    hinting: BTreeMap::new(),
                    executable: Vec::new(),
                    triggers: None,
                    signing: BTreeMap::new(),
                    completes: None,
                    formats_after: Vec::new(),
                    typing: BTreeMap::new(),
                    completing: BTreeMap::new(),
                    explains: false,
                    candidates: BTreeMap::new(),
                    explaining: BTreeMap::new(),
                    searching: BTreeMap::new(),
                    progress: progress::Progress::default(),
                    announced: Value::Null,
                    offers: Value::Null,
                    refused: BTreeSet::new(),
                    suspect: None,
                    registrations: watch::Registrations::default(),
                };
                self.last += 1;
                out.extend(client.start(self.last, &*self.spawn, &self.hear));
                self.clients.push(client);
                self.clients.len() - 1
            });
            let client = &mut self.clients[index];
            client.leave = None;
            let told = Told {
                language: language.clone(),
                ..Told::default()
            };
            client.documents.insert(buffer, told);
            out.extend(client.open(buffer, document));
        }
        out
    }

    fn initialized(&mut self, link: u64, answer: &Value) -> Vec<Out> {
        let of = |client: &&mut Client| client.link.as_ref().is_some_and(|l| l.id == link);
        let Some(client) = self.clients.iter_mut().find(of) else {
            return Vec::new();
        };
        if let Some(error) = answer.get("error") {
            if let Some(mut link) = client.link.take() {
                link.kill(Duration::ZERO);
            }
            let name = &client.server.name;
            let why = error["message"].as_str().unwrap_or("no reason given");
            let mut said = format!("the language server {name} would not start: {why}");
            let without = features::next(why, &client.announced);
            let said = if without.is_empty() {
                Out::Say(said)
            } else {
                said = format!("{said}; starting it without {}", without.join(", "));
                client.refused.extend(without);
                client.retry = Some(Instant::now());
                Out::Refused(said)
            };
            return client.progress_ended().into_iter().chain([said]).collect();
        }
        client.offers = answer["result"]["capabilities"].clone();
        client.settle();
        let mut said = Vec::new();
        let settings = client.settings().unwrap_or_else(|why| {
            said.push(Out::Say(why));
            Value::Null
        });
        let told = !client.spared("configuration");
        if let Some(link) = &mut client.link {
            link.notify("initialized", json!({}));
            // For a server that is told rather than asks.
            if told && !settings.is_null() {
                let params = json!({ "settings": settings });
                link.notify("workspace/didChangeConfiguration", params);
            }
        }
        let waiting: Vec<_> = client.documents.keys().copied().collect();
        for buffer in waiting {
            if let Some(document) = self.documents.get(&buffer) {
                said.extend(client.open(buffer, document));
            }
        }
        said
    }

    fn ended(&mut self, link: u64) -> Vec<Out> {
        let of = |client: &&mut Client| client.link.as_ref().is_some_and(|l| l.id == link);
        let Some(client) = self.clients.iter_mut().find(of) else {
            return Vec::new();
        };
        let Some(mut gone) = client.link.take() else {
            return Vec::new();
        };
        gone.kill(Duration::ZERO);
        let starting = client.abilities.is_none();
        if gone.started.elapsed() >= STEADY {
            client.failures = 0;
            client.suspect = None;
        }
        // One that stops before it has started, or twice over the same request or
        // notification, is started again without what it may have stopped over.
        let without = if starting {
            features::crashed(client.failures, &client.announced)
        } else {
            // Having said nothing since it was told, that is likelier than any
            // question still waiting.
            let oldest = gone.waiting.values().next().copied();
            let blamed = gone.told.or(oldest);
            let again = blamed.filter(|_| client.suspect == blamed);
            client.suspect = blamed;
            again.into_iter().collect()
        };
        client.refused.extend(&without);
        client.forget();
        // What it said is no longer so.
        let mut out = client.forget_unopened();
        for &buffer in client.documents.keys() {
            let Some(version) = self.documents.get(&buffer).map(|one| one.version) else {
                continue;
            };
            let name = &client.server.name;
            for server in [name.clone(), pull::slot(name)] {
                out.push(Out::Event(Event::Diagnostics {
                    buffer,
                    server,
                    version,
                    diagnostics: Vec::new(),
                }));
            }
            out.push(client.offered(buffer, version, Vec::new()));
            out.push(Out::Event(Event::SemanticTokens {
                buffer,
                server: client.server.name.clone(),
                version,
                tokens: Vec::new(),
            }));
        }
        out.extend(client.abandon());
        let name = &client.server.name;
        let said = match DELAYS.get(client.failures) {
            Some(&delay) => {
                client.retry = Some(Instant::now() + delay);
                client.failures += 1;
                let mut said =
                    format!("the language server {name} stopped, and is being started again");
                if !without.is_empty() {
                    said = format!("{said} without {}", without.join(", "));
                }
                said
            }
            None => {
                format!("the language server {name} stopped, and is left so: lsp-restart starts it")
            }
        };
        out.push(match without.is_empty() {
            true => Out::Say(said),
            false => Out::Refused(said),
        });
        out
    }

    /// When [`Servers::tick`] next has something to do.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        let each = self.clients.iter().flat_map(|client| {
            let due = client.documents.values();
            let due = due.flat_map(|told| {
                let colored = [told.tokens.0, told.hints.0];
                [told.due, told.lenses.due, told.pull.due]
                    .into_iter()
                    .chain(colored)
            });
            [client.retry, client.leave].into_iter().chain(due)
        });
        let listing = self.listing.iter().chain(&self.searches);
        let listing = listing.map(|&(_, until)| until);
        let gathering = self
            .gathering
            .iter()
            .filter_map(completion::Gathering::until);
        let all = each.flatten().chain(listing).chain(gathering);
        let all = all.chain(self.saves.until());
        all.chain(self.operations.until()).min()
    }

    pub(crate) fn tick(&mut self, now: Instant) -> Vec<Out> {
        let reached = |at: Option<Instant>| at.is_some_and(|at| at <= now);
        let mut out = Vec::new();
        let (late, waiting) = std::mem::take(&mut self.listing)
            .into_iter()
            .partition(|&(_, until)| until <= now);
        self.listing = waiting;
        let late: Vec<(RequestId, Instant)> = late;
        for (request, _) in late {
            // Nothing is said of one that has been answered.
            if self.forget(request) {
                let why = "the language server took too long to answer".to_owned();
                out.push(answered(request, Answer::Failed(why)));
            }
        }
        out.extend(self.overdue_searches(now));
        out.extend(self.overdue_saves(now));
        out.extend(self.overdue_operations(now));
        for client in &mut self.clients {
            if reached(client.retry) {
                self.last += 1;
                out.extend(client.start(self.last, &*self.spawn, &self.hear));
            }
            let due: Vec<_> = client
                .documents
                .iter()
                .filter(|(_, told)| reached(told.due))
                .map(|(&buffer, _)| buffer)
                .collect();
            for buffer in due {
                if let Some(document) = self.documents.get(&buffer) {
                    client.flush(buffer, document);
                }
            }
            let documents = &self.documents;
            let path = |buffer| documents.get(&buffer).map(|one| one.path.clone());
            client.ask_lenses(now, &mut self.last, path);
            client.ask_diagnostics(now, &mut self.last, path);
            client.ask_tokens(now, &mut self.last, path);
            client.ask_hints(now, &mut self.last, &self.hinted, path);
        }
        self.clients.retain_mut(|client| {
            let leaving = reached(client.leave) && client.documents.is_empty();
            if leaving {
                out.extend(client.progress_ended());
                out.extend(client.forget_unopened());
                if let Some(link) = client.link.take() {
                    link.leave();
                }
            }
            !leaving
        });
        self.pass_on();
        out.extend(self.overdue(now));
        out
    }

    /// Ends every server, and waits for that.
    pub(crate) fn shutdown(&mut self) {
        let leaving: Vec<_> = self
            .clients
            .drain(..)
            .filter_map(|client| client.link?.leave())
            .collect();
        for ending in leaving {
            let _ = ending.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_printed_before_a_message_is_passed_over() {
        // As Flutter's debug adapter wrote when a new version was out.
        let said = "\n┌──┐\n│ A new version of Flutter is available! │\n\n└──┘\n\
                    Content-Length: 2\r\nContent-Type: x\r\n\r\n{}";
        let mut input = io::Cursor::new(said.as_bytes());
        assert_eq!(read(&mut input).unwrap(), Some(serde_json::json!({})));
        assert_eq!(read(&mut input).unwrap(), None);
        // Even when the heading follows it on its line, or it is not UTF-8.
        let said = b"Waiting\xff...Content-Length: 2\r\nContent-Type: x\r\n\r\n{}";
        let mut input = io::Cursor::new(said.as_slice());
        assert_eq!(read(&mut input).unwrap(), Some(serde_json::json!({})));
        // A heading without a length is still wrong, and says what it held.
        let mut input = io::Cursor::new(b"Content-Type: x\r\n\r\n{}".as_slice());
        let wrong = read(&mut input).unwrap_err().to_string();
        assert!(wrong.ends_with("it began Content-Type: x"), "{wrong}");
    }

    #[test]
    fn lldb_dap_is_asked_of_xcrun_on_macos_only_when_the_path_lacks_it() {
        let found = || Some("/x/lldb-dap".to_owned());
        let nothing = std::ffi::OsStr::new("/nonexistent");
        let expected = if cfg!(target_os = "macos") {
            "/x/lldb-dap"
        } else {
            "lldb-dap"
        };
        assert_eq!(resolved("lldb-dap", nothing, found), expected);
        assert_eq!(resolved("other", nothing, found), "other");
        // Where xcrun knows nothing, the name is left to fail as it would.
        assert_eq!(resolved("lldb-dap", nothing, || None), "lldb-dap");
        let there = std::env::temp_dir().join("vyne-resolved");
        std::fs::create_dir_all(&there).unwrap();
        std::fs::write(there.join("lldb-dap"), "").unwrap();
        assert_eq!(resolved("lldb-dap", there.as_os_str(), found), "lldb-dap");
        let _ = std::fs::remove_dir_all(&there);
    }

    #[test]
    fn a_diagnostic_says_where_else_it_is_about_and_what_is_unused() {
        let place = json!({ "line": 0, "character": 0 });
        let range = json!({ "start": place, "end": place });
        let said = json!({
            "range": range,
            "severity": 4,
            "message": { "kind": "markdown", "value": "`one` is **unused**" },
            "tags": [1],
            "relatedInformation": [{
                "location": { "uri": "file:///p/b.rs", "range": range },
                "message": "declared\n here",
            }],
        });
        let read = diagnostic(&said, &Text::from("one"), false).unwrap();
        assert_eq!(read.message, "one is unused\nb.rs:1: declared here");
        assert!(read.unused);
    }
}
