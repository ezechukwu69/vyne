//! The core thread, which alone holds the editor, and the connections to it.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use vyne_core::terminal::{KeyEvent, KeyPress};

use serde_json::json;
use vyne_core::outside::Scope;
use vyne_core::{
    Answered, BufferId, CompareJob, Editor, Effect, Event, Expect, FaceFont, FileFormat,
    FileOperation, Found, Key, Leave, Loaded, LoadedFile, ParseJob, ProjectJob, ProjectReport,
    RequestId, SearchJob, SearchReport, Session, SessionId, Setting, Snapshot, StoredWorkspace,
    WHOLE, WindowId, WorkspaceId, WriteError, decode, encode,
};
use vyne_protocol::{
    Attach, Call, Capabilities, ClientFrame, CloseReason, FLOAT, FontAdvances, FrameError, Outside,
    Request, SPLIT, ServerMessage, TAB_LINE, UiTarget, VERSION, Value, View, read_frame,
    write_frame,
};
use vyne_script::repository::{self, Stamp};
use vyne_script::{JobId, Packages, Runtime};

use crate::files::{Cancel, DirectoryStamp, FileStore, LocalFiles};
use crate::history;
use crate::lsp::{Heard, LocalSpawn, Out, Servers, Spawn};
use crate::outbox::Outbox;
use crate::outside;
use crate::pool::Pool;
use crate::processes::Processes;
use crate::recovery::{Copies, Recovery};
use crate::remote_files::Routed;
use crate::terminals::Terminals;
use crate::view::{Wanted, fit, style, view};
use crate::workspaces;

/// Whom every connection acts for. The socket lets in only the server's owner.
const OWNER: u64 = 1;
/// How many requests of one client may be waiting for the core before the server
/// stops reading from it.
const UNTAKEN: usize = 256;
/// How much a session can send while it waits for a command.
const HELD: usize = 10_000;
/// How many events the core takes before it sends views again.
const BATCH: usize = 64;
/// How much of what a client sent is repeated in saying what was wrong with it.
const ECHOED: usize = 80;
/// How long a client may take to accept a message before it is given up on.
const SENDING: Duration = Duration::from_secs(10);

/// How long a stopping server waits for copies of what is unsaved.
const LAST_COPIES: Duration = Duration::from_secs(10);
/// The shortest time between rounds of copies.
const SOONEST: Duration = Duration::from_millis(10);

/// How long nothing has to come from any client for it to be a pause.
const PAUSE: Duration = Duration::from_millis(500);
/// How long a hook that follows typing may run, and how often that is looked at.
const OVERRUN: Duration = Duration::from_secs(2);
const WATCH: Duration = Duration::from_millis(250);

/// How often watched directories are looked at.
// shortcut: they are polled, which sees entries added, removed and renamed but not
// files written to; use the system's notices when that is wanted.
const LOOK: Duration = Duration::from_secs(1);

/// How often new answers are written to the history file, if they are saved.
const HISTORY: Duration = Duration::from_secs(5);

/// How a server is to run.
pub struct Options {
    pub files: Arc<dyn FileStore>,
    /// Threads that read files, and threads that write them, so that slow reads
    /// never hold up saving.
    pub readers: usize,
    pub writers: usize,
    /// Scheme to evaluate before any client is served. A server given code that
    /// fails does not start.
    pub scheme: Option<String>,
    /// The user's init file, evaluated before any client is served, if it exists.
    /// What goes wrong with it is told to each session, and the server starts all
    /// the same.
    pub init: Option<PathBuf>,
    /// The packages, loaded before the init file. Without it only those that come
    /// with Vyne are.
    pub packages: Option<Packages>,
    /// The user's home directory, which `~` stands for in a file prompt. Without it
    /// `~` is only itself.
    pub home: Option<PathBuf>,
    /// Where copies of unsaved text are kept. Without it none are.
    pub recovery: Option<Recovery>,
    /// The file that keeps prompts' answers between runs, if the setting
    /// `save-history` is on. Without it none are kept.
    pub history: Option<PathBuf>,
    /// The file that keeps the arguments saved as menus' defaults. Without it they
    /// last as long as the server.
    pub defaults: Option<PathBuf>,
    /// The file that keeps workspaces between runs, if the setting
    /// `save-workspaces` is on. Without it none are kept.
    pub workspaces: Option<PathBuf>,
    /// Runs the processes of language servers.
    pub spawn: Arc<dyn Spawn>,
    /// Stops the server when the last client with a session leaves, unless the
    /// setting `keep-server-running` is on at that moment.
    pub quit_when_alone: bool,
    /// Called as the server stops for that reason, before it finishes, so that it can
    /// stop being found.
    pub leaving: Option<Box<dyn FnOnce() + Send>>,
}

/// The setting that keeps a server running when its last client has left.
const KEEP_RUNNING: &str = "keep-server-running";

impl Default for Options {
    fn default() -> Self {
        Self {
            files: Arc::new(LocalFiles),
            readers: 4,
            writers: 2,
            scheme: None,
            init: None,
            packages: None,
            home: None,
            recovery: None,
            history: None,
            defaults: None,
            workspaces: None,
            spawn: Arc::new(LocalSpawn),
            quit_when_alone: false,
            leaving: None,
        }
    }
}

type ConnectionId = u64;

/// What the core thread is told.
enum Input {
    /// From the script runtime and the workers.
    Event(Event),
    /// From a language server, or about one.
    Language(Heard),
    /// From a debug adapter, or about one.
    Debug(crate::dap::Heard),
    /// About a program a script runs, and whom to tell that it has been dealt with.
    Process(Event, SyncSender<()>),
    Connected(ConnectionId, Box<Connection>),
    /// The watched directories as they are now.
    Looked(Vec<(PathBuf, Option<DirectoryStamp>)>),
    /// What Git said of a file, with the files of its repository that it depends on
    /// as they were.
    Git(Event, Vec<(PathBuf, Stamp)>),
    /// The repositories' files that are watched, as they are now.
    GitLooked(Vec<(PathBuf, Stamp)>),
    Request {
        connection: ConnectionId,
        /// Or why the frame could not be read, and its number if that could.
        frame: Result<ClientFrame, (Option<u64>, String)>,
    },
    /// What a connection sent cannot be followed any further.
    Broken(ConnectionId, String),
    /// Nothing more will come from a connection.
    Gone(ConnectionId),
    /// An agent the board starts for a card that waits, in a terminal of the editor.
    StartAgent {
        title: String,
        program: String,
        args: Vec<String>,
        directory: String,
        /// The host it runs on, "" for this machine.
        host: String,
    },
    /// A client's [`Request::AgentTerminal`] for a remote host, once the Board's tools
    /// there were set up (or could not be, as `warning` says).
    #[cfg(feature = "board")]
    RemoteAgent {
        id: ConnectionId,
        seq: u64,
        title: String,
        program: String,
        args: Vec<String>,
        directory: String,
        host: String,
        warning: String,
    },
    /// Text for an agent's terminal, from the Board's wake-up (`board.wake`).
    Wake {
        tab: String,
        text: String,
    },
    Stop,
}

/// A session's threads for searching, so that a slow search holds up no one else's,
/// and counting matches does not hold up finding them.
struct Searchers {
    finding: Pool,
    counting: Pool,
}

impl Searchers {
    fn new() -> io::Result<Self> {
        Ok(Self {
            finding: Pool::new("search", 1)?,
            counting: Pool::new("count", 1)?,
        })
    }
}

/// Holds a client's reading thread back while the core has enough of its requests.
#[derive(Default)]
struct Gate {
    /// Requests not yet taken, and whether the connection is over.
    state: Mutex<(usize, bool)>,
    changed: Condvar,
}

impl Gate {
    /// Waits for room for one more request. `false` once the connection is over.
    fn enter(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self
            .changed
            .wait_while(state, |(waiting, over)| *waiting >= UNTAKEN && !*over)
            .unwrap_or_else(PoisonError::into_inner);
        state.0 += 1;
        !state.1
    }

    fn leave(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.0 = state.0.saturating_sub(1);
        self.changed.notify_all();
    }

    fn close(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        self.changed.notify_all();
    }
}

/// A call of a program's whose command is under way.
struct Pending {
    seq: u64,
    session: SessionId,
    /// What to answer its prompts with, in turn.
    answers: VecDeque<String>,
}

/// What a call came to at once, or the session to wait for.
enum Step {
    Done(String),
    Wait(SessionId, VecDeque<String>),
}

/// Lists a connected client in the process monitor (M30).
fn list_client(pid: u32) {
    vyne_script::monitor::track(vyne_script::monitor::Tracked {
        pid,
        name: "vyne client".to_owned(),
        kind: "client".to_owned(),
        started_by: "the user".to_owned(),
        why: "shows a session's windows and takes its keys".to_owned(),
        group: false,
        stop: vyne_script::monitor::Stop::Never(
            "A client is closed from its own window or terminal, where nothing unsaved is lost"
                .to_owned(),
        ),
    });
}

/// Makes connections to a running server.
#[derive(Clone)]
pub struct Connector {
    inputs: Sender<Input>,
    next: Arc<AtomicU64>,
}

impl Connector {
    /// Has the editor start an agent in a terminal, without showing it; false once the
    /// server is gone.
    pub fn start_agent(
        &self,
        title: &str,
        program: &str,
        args: Vec<String>,
        directory: &str,
        host: &str,
    ) -> bool {
        let input = Input::StartAgent {
            title: title.to_owned(),
            program: program.to_owned(),
            args,
            directory: directory.to_owned(),
            host: host.to_owned(),
        };
        self.inputs.send(input).is_ok()
    }

    /// Has the editor type text into an agent's terminal; false once the server is gone.
    pub fn wake_agent(&self, tab: &str, text: &str) -> bool {
        let (tab, text) = (tab.to_owned(), text.to_owned());
        self.inputs.send(Input::Wake { tab, text }).is_ok()
    }

    /// Serves a client at the other end of a stream.
    pub fn connect(&self, stream: UnixStream) -> io::Result<()> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let outbox = Arc::<Outbox>::default();
        let gate = Arc::<Gate>::default();
        let mut writer = stream.try_clone()?;
        writer.set_write_timeout(Some(SENDING))?;
        let connection = Box::new(Connection::new(Arc::clone(&outbox), Arc::clone(&gate)));
        // Before anything it sends can arrive.
        if self.inputs.send(Input::Connected(id, connection)).is_err() {
            return Err(io::Error::other("the server has stopped"));
        }
        let sending = Arc::clone(&outbox);
        thread::Builder::new()
            .name("vyne-to-client".to_owned())
            .spawn(move || {
                while let Some(message) = sending.next() {
                    if write_frame(&mut writer, &message).is_err() {
                        sending.abandon();
                    }
                }
                // This also ends the reading thread.
                let _ = writer.shutdown(Shutdown::Both);
                sending.done();
            })?;
        let inputs = self.inputs.clone();
        let mut reader = stream;
        thread::Builder::new()
            .name("vyne-from-client".to_owned())
            .spawn(move || {
                receive(id, &mut reader, &gate, &inputs);
                let _ = inputs.send(Input::Gone(id));
            })?;
        Ok(())
    }
}

/// Passes a client's requests to the core until the connection ends.
fn receive(id: ConnectionId, reader: &mut UnixStream, gate: &Gate, inputs: &Sender<Input>) {
    /// The part of a frame that says which request could not be read.
    #[derive(serde::Deserialize)]
    struct Number {
        seq: u64,
    }
    loop {
        let frame = match read_frame(reader) {
            Ok(Some(bytes)) => vyne_protocol::decode::<ClientFrame>(&bytes).map_err(|error| {
                let seq = vyne_protocol::decode::<Number>(&bytes).ok();
                (seq.map(|number| number.seq), error.to_string())
            }),
            // What follows an over-long frame cannot be found.
            Err(error @ FrameError::TooLong(_)) => {
                let _ = inputs.send(Input::Broken(id, error.to_string()));
                return;
            }
            Ok(None) | Err(_) => return,
        };
        if !gate.enter() {
            return;
        }
        let request = Input::Request {
            connection: id,
            frame,
        };
        if inputs.send(request).is_err() {
            return;
        }
    }
}

struct Connection {
    outbox: Arc<Outbox>,
    gate: Arc<Gate>,
    /// `None` until greeted, and 0 for a control connection.
    session: Option<u64>,
    /// What the client declared in its greeting that it can draw.
    capabilities: Capabilities,
    seen: u64,
    /// The view last sent, as it was sent.
    shown: Option<View>,
    /// The surfaces the client has been sent.
    surfaces: crate::surfaces::Sent,
    /// The client's process, listed by the process monitor while it is connected.
    pid: Option<u32>,
}

impl Connection {
    fn new(outbox: Arc<Outbox>, gate: Arc<Gate>) -> Self {
        Self {
            outbox,
            gate,
            session: None,
            capabilities: Capabilities::default(),
            seen: 0,
            shown: None,
            surfaces: crate::surfaces::Sent::default(),
            pid: None,
        }
    }

    /// Sends what of a view the client can be sent, unless that is what it has.
    fn show(&mut self, mut now: View) {
        let Some(root) = fit(now.root, &self.capabilities) else {
            return;
        };
        now.root = root;
        if self.shown.as_ref() != Some(&now) {
            self.outbox.push(ServerMessage::View(Box::new(now.clone())));
            self.shown = Some(now);
        }
    }
}

/// A server that is running.
/// How long a client has to say what its clipboard holds.
const CLIPBOARD_PATIENCE: Duration = Duration::from_secs(1);

/// How long the init file may run before it is stopped, so that one that never ends
/// does not keep the server from serving.
const INIT_LIMIT: Duration = Duration::from_secs(10);
/// How long a stopped init file has to end.
const STOP_LIMIT: Duration = Duration::from_secs(2);

/// What went wrong, on one line.
fn one_line(why: &str) -> String {
    let why = why.lines().map(str::trim).filter(|line| !line.is_empty());
    why.collect::<Vec<_>>().join(" ")
}

/// Waits for code given to the runtime before any client is served, and stops it if
/// it takes too long.
fn finished(
    runtime: &Runtime,
    job: JobId,
    evaluated: &mpsc::Receiver<Result<(), String>>,
) -> Result<(), String> {
    evaluated.recv_timeout(INIT_LIMIT).unwrap_or_else(|_| {
        runtime.stop(job);
        // Code that cannot be stopped is not waited for either.
        let _ = evaluated.recv_timeout(STOP_LIMIT);
        Err("it took too long and was stopped".to_owned())
    })
}

/// Loads the packages the lockfile names, each after those it requires, and says what
/// went wrong, if anything. One that fails keeps back only those that require it.
pub(crate) fn load_packages(runtime: &mut Runtime, packages: &Packages) -> Option<String> {
    if packages.safe {
        return Some(
            "safe start: no packages and no init file were loaded. M-x package-disable turns \
             a package off for the next start"
                .to_owned(),
        );
    }
    let plan = vyne_script::plan(packages);
    let mut problems = plan.problems;
    let mut failed = BTreeSet::new();
    for load in plan.load {
        if let Some(needed) = load.requires.iter().find(|needed| failed.contains(*needed)) {
            problems.push(format!(
                "{} was not loaded: it needs {needed}, which failed",
                load.name
            ));
            failed.insert(load.name);
            continue;
        }
        let (done, evaluated) = mpsc::channel();
        let job = runtime.evaluate_package(&load.name, &load.entry, load.code, move |result| {
            let _ = done.send(result);
        });
        if let Err(why) = finished(runtime, job, &evaluated) {
            problems.push(format!(
                "{} failed to load: {} (M-x package-disable turns it off)",
                load.name,
                one_line(&why)
            ));
            failed.insert(load.name);
        }
    }
    if !plan.missing.is_empty() {
        problems.push(format!(
            "packages.lock names packages not installed here: {}. M-x package-sync fetches them",
            plan.missing.join(", ")
        ));
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// Evaluates the init file, if there is one, and says what went wrong, if anything.
pub(crate) fn load_init(runtime: &mut Runtime, path: &Path) -> Option<String> {
    let failed = |why: &str| {
        let why = one_line(why);
        // What went wrong first, since a long path may not all be in sight.
        Some(format!("init file failed: {why} ({})", path.display()))
    };
    let code = match fs::read_to_string(path) {
        Ok(code) => code,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => return failed(&error.to_string()),
    };
    let (done, evaluated) = mpsc::channel();
    let job = runtime.evaluate_file(path, code, move |result| {
        let _ = done.send(result);
    });
    let result = finished(runtime, job, &evaluated);
    result.err().and_then(|error| failed(&error))
}

pub struct Server {
    connector: Connector,
    core: Option<JoinHandle<()>>,
}

impl Server {
    /// Starts the editor, with its commands defined and ready to be connected to.
    pub fn start(mut options: Options) -> io::Result<Self> {
        vyne_core::remote::ask_through(vyne_script::ssh_askpass_variables);
        let (inputs, receiver) = mpsc::channel();
        let report = inputs.clone();
        let mut runtime = Runtime::spawn_with_packages(
            options.packages.clone(),
            |_| {},
            move |event| {
                let _ = report.send(Input::Event(event));
            },
        )?;
        if let Some(code) = options.scheme.take() {
            let (done, evaluated) = mpsc::channel();
            runtime.evaluate(code, move |result| {
                let _ = done.send(result);
            });
            evaluated
                .recv()
                .map_err(io::Error::other)?
                .map_err(io::Error::other)?;
        }
        if let Some(packages) = &options.packages
            && let Some(text) = load_packages(&mut runtime, packages)
        {
            eprintln!("vyne: {text}");
            let _ = inputs.send(Input::Event(Event::Notice { text }));
        }
        let safe = options
            .packages
            .as_ref()
            .is_some_and(|packages| packages.safe);
        if let Some(path) = options.init.take().filter(|_| !safe)
            && let Some(problem) = load_init(&mut runtime, &path)
        {
            eprintln!("vyne: {problem}");
            // Behind what the file declared before it failed.
            let _ = inputs.send(Input::Event(Event::Notice { text: problem }));
        }
        if let Some(path) = &options.defaults {
            let result = history::read(path).map_err(|error| error.to_string());
            let _ = inputs.send(Input::Event(Event::DefaultsLoaded { result }));
        }
        let mut kept = Vec::new();
        if let Some(path) = &options.workspaces {
            match workspaces::read(path) {
                Ok(stored) => {
                    kept.clone_from(&stored);
                    // Before any client, so that the first finds them.
                    let _ = inputs.send(Input::Event(Event::RestoreWorkspaces { stored }));
                }
                Err(error) => {
                    let text = format!(
                        "cannot read the workspaces in {}, which are left as they are: {error}",
                        path.display()
                    );
                    eprintln!("vyne: {text}");
                    let _ = inputs.send(Input::Event(Event::Notice { text }));
                    // So that what could not be read is not written over.
                    options.workspaces = None;
                }
            }
        }
        let mut core = Core::new(options, runtime, inputs.clone())?;
        core.kept = kept;
        let core = thread::Builder::new()
            .name("vyne-core".to_owned())
            .spawn(move || core.run(&receiver))?;
        Ok(Self {
            connector: Connector {
                inputs,
                next: Arc::new(AtomicU64::new(1)),
            },
            core: Some(core),
        })
    }

    pub fn connector(&self) -> Connector {
        self.connector.clone()
    }

    pub fn connect(&self, stream: UnixStream) -> io::Result<()> {
        self.connector.connect(stream)
    }

    /// Waits until a client stops the server, once files being written are written.
    pub fn wait(mut self) -> io::Result<()> {
        self.join()
    }

    /// Stops the server, whatever is unsaved.
    pub fn stop(mut self) -> io::Result<()> {
        let _ = self.connector.inputs.send(Input::Stop);
        self.join()
    }

    fn join(&mut self) -> io::Result<()> {
        match self.core.take().map(JoinHandle::join) {
            Some(Err(_)) => Err(io::Error::other("the core thread failed")),
            _ => Ok(()),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.core.is_some() {
            let _ = self.connector.inputs.send(Input::Stop);
            let _ = self.join();
        }
    }
}

struct Core {
    editor: Editor,
    runtime: Runtime,
    files: Arc<dyn FileStore>,
    readers: Pool,
    writers: Pool,
    /// For files on other machines, so that one that does not answer holds up no
    /// file here.
    remote_readers: Pool,
    remote_writers: Pool,
    copiers: Pool,
    parsers: Pool,
    /// For asking Git, and for comparing texts with what it says.
    askers: Pool,
    comparers: Pool,
    /// For asking Git what has changed in directories that prompts list.
    markers: Pool,
    /// The watched files of repositories as last seen.
    git_stamps: BTreeMap<PathBuf, Stamp>,
    /// When they are next to be looked at, if any are watched.
    git_look: Option<Instant>,
    /// Whether they are being looked at.
    git_looking: bool,
    languages: Servers,
    debuggers: crate::dap::Adapters,
    /// The programs whose output goes into buffers.
    processes: Processes,
    /// The programs on terminals, and their screens.
    pub(crate) terminals: Terminals,
    /// Where copies of unsaved text go, and how often.
    copies: Option<Arc<Copies>>,
    /// The file that keeps answers between runs.
    history: Option<PathBuf>,
    /// The file that keeps menus' defaults.
    defaults: Option<PathBuf>,
    /// The file that keeps workspaces.
    workspaces: Option<PathBuf>,
    /// What it holds.
    kept: Vec<StoredWorkspace>,
    every: Option<Duration>,
    /// The reads under way.
    reads: BTreeMap<RequestId, Cancel>,
    /// The threads of each session that has searched.
    searchers: BTreeMap<SessionId, Searchers>,
    /// The threads that search projects, once one is asked for.
    project_searchers: Option<Pool>,
    /// The searching under way.
    searches: BTreeMap<RequestId, Cancel>,
    connections: BTreeMap<ConnectionId, Connection>,
    /// The watched directories as last seen.
    stamps: BTreeMap<PathBuf, Option<DirectoryStamp>>,
    /// When they are next to be looked at, if any are watched.
    look: Option<Instant>,
    /// Whether they are being looked at, which one that hangs never stops being.
    looking: bool,
    /// For workers to report to.
    inputs: Sender<Input>,
    /// How many sessions there have been.
    sessions: u64,
    /// The calls of programs (M10) not yet answered, by their connection.
    pending: BTreeMap<ConnectionId, Pending>,
    /// How many more calls each caller may make now.
    rates: outside::Rates,
    /// See [`Options::quit_when_alone`].
    quit_when_alone: bool,
    leaving: Option<Box<dyn FnOnce() + Send>>,
    /// Whether a client with a session has left since this was last looked at.
    left: bool,
    /// The sessions that have asked to leave and not yet been let go.
    /// Each with when it asked, and whether it was told that it waits.
    departing: Vec<(SessionId, Leave, Instant, bool)>,
    /// Whether a client has said something since this was last looked at.
    heard: bool,
    stopping: bool,
}

impl Core {
    /// `inputs` is where workers report to. `Options::scheme` is the caller's to run.
    fn new(options: Options, runtime: Runtime, inputs: Sender<Input>) -> io::Result<Self> {
        let mut editor = Editor::new();
        if let Some(home) = &options.home {
            editor.set_home(home);
        }
        let report = inputs.clone();
        let hear = Arc::new(move |heard| {
            let _ = report.send(Input::Language(heard));
        });
        let report = inputs.clone();
        let heard = Arc::new(move |heard| {
            let _ = report.send(Input::Debug(heard));
        });
        let debuggers = crate::dap::Adapters::new(Arc::clone(&options.spawn), heard);
        let languages = Servers::new(options.spawn, hear)?;
        let report = inputs.clone();
        let processes = Processes::new(Arc::new(move |event, taken| {
            let _ = report.send(Input::Process(event, taken));
        }));
        let report = inputs.clone();
        let terminals = Terminals::new(Arc::new(move |event| {
            let _ = report.send(Input::Event(event));
        }));
        Ok(Self {
            editor,
            languages,
            debuggers,
            processes,
            terminals,
            runtime,
            files: Arc::new(Routed(options.files)),
            readers: Pool::new("read", options.readers)?,
            writers: Pool::new("write", options.writers)?,
            remote_readers: Pool::new("remote-read", 4)?,
            remote_writers: Pool::new("remote-write", 2)?,
            // One thread, so that what is done to a copy is done in order, and apart
            // from the writers, so that copying never holds up saving.
            copiers: Pool::new("copy", 1)?,
            // Two, so that one large text does not hold up every other.
            parsers: Pool::new("parse", 2)?,
            askers: Pool::new("git", 2)?,
            comparers: Pool::new("compare", 1)?,
            markers: Pool::new("mark", 2)?,
            git_stamps: BTreeMap::new(),
            git_look: None,
            git_looking: false,
            every: {
                let recovery = options.recovery.as_ref().map(|r| r.every);
                // The history is written as often, copies of text or not.
                let history = options.history.as_ref().map(|_| HISTORY);
                recovery.or(history).map(|every| every.max(SOONEST))
            },
            history: options.history,
            defaults: options.defaults,
            workspaces: options.workspaces,
            kept: Vec::new(),
            copies: options
                .recovery
                .map(|recovery| Arc::new(Copies::new(recovery.directory))),
            reads: BTreeMap::new(),
            searchers: BTreeMap::new(),
            project_searchers: None,
            searches: BTreeMap::new(),
            connections: BTreeMap::new(),
            stamps: BTreeMap::new(),
            look: None,
            looking: false,
            inputs,
            sessions: 0,
            pending: BTreeMap::new(),
            rates: outside::Rates::default(),
            quit_when_alone: options.quit_when_alone,
            leaving: options.leaving,
            left: false,
            departing: Vec::new(),
            heard: false,
            stopping: false,
        })
    }

    fn run(mut self, inputs: &Receiver<Input>) {
        let mut due = self.every.map(|every| Instant::now() + every);
        // When what the clients are doing will count as paused.
        let mut pause = None;
        while !self.stopping {
            let watch = self.runtime.hooks_running().then(|| Instant::now() + WATCH);
            let look = self.look.filter(|_| !self.looking);
            let told = self.languages.deadline();
            let git = self.git_look.filter(|_| !self.git_looking);
            let ticks = self.editor.surface_due();
            // When a client held for a formatter is let go whether it has answered or not.
            let held = self
                .departing
                .iter()
                .map(|&(_, _, asked, _)| asked + self.tool_time());
            let held = held.filter(|&at| at > Instant::now()).min();
            let wakes = [due, pause, watch, look, told, git, ticks, held];
            let first = match wakes.into_iter().flatten().min() {
                Some(wake) => inputs.recv_timeout(wake.saturating_duration_since(Instant::now())),
                None => inputs.recv().map_err(RecvTimeoutError::from),
            };
            match first {
                Ok(first) => {
                    self.take(first);
                    for _ in 1..BATCH {
                        if self.stopping {
                            break;
                        }
                        let Ok(next) = inputs.try_recv() else { break };
                        self.take(next);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            // Looked at after every batch, so that a stream of input cannot put it off.
            if let (Some(at), Some(every)) = (due, self.every)
                && Instant::now() >= at
                && !self.stopping
            {
                self.handle(Event::AutoSave);
                due = Some(Instant::now() + every);
            }
            if std::mem::take(&mut self.heard) {
                pause = Some(Instant::now() + PAUSE);
            }
            if pause.is_some_and(|at| Instant::now() >= at) && !self.stopping {
                pause = None;
                self.handle(Event::Paused);
                self.keep_workspaces(false);
            }
            let due_now = |at| Instant::now() >= at;
            if !self.looking && self.look.is_some_and(due_now) && !self.stopping {
                self.look_at_directories();
            }
            if !self.git_looking && self.git_look.is_some_and(due_now) && !self.stopping {
                self.look_at_git();
            }
            let now = Instant::now();
            if self.languages.deadline().is_some_and(|at| at <= now) && !self.stopping {
                let out = self.languages.tick(now);
                self.language_said(out);
            }
            if ticks.is_some_and(|at| at <= now) && !self.stopping {
                self.handle(Event::SurfaceTick);
            }
            self.runtime.stop_overdue(OVERRUN);
            if !self.stopping && vyne_core::remote::hosts::key_question() {
                self.ask_for_key();
            }
            // Before the look for a last client, which one let go here may be.
            if !self.stopping && !self.departing.is_empty() {
                // A formatter that has ended has sent its result already, so that is
                // taken before anyone is let go.
                let formatting = self.runtime.tasks_busy("format");
                while !formatting
                    && !self.stopping
                    && let Ok(next) = inputs.try_recv()
                {
                    self.take(next);
                }
                if !self.stopping {
                    self.let_go(formatting || self.languages.formatting());
                }
            }
            // After the whole batch, so that a client taking another's place counts.
            if self.left && !self.stopping {
                if self.may_quit(None) {
                    self.stopping = true;
                    if let Some(leaving) = self.leaving.take() {
                        leaving();
                    }
                }
                // A connection not yet greeted may be about to go, and its going is no
                // client leaving, so the question stays open until none is left.
                if !self.connections.values().any(|c| c.session.is_none()) {
                    self.left = false;
                }
            }
            if !self.stopping {
                self.outside_settle();
                self.show();
            }
        }
        self.finish(inputs);
    }

    fn take(&mut self, input: Input) {
        self.heard |= matches!(input, Input::Request { .. });
        match input {
            Input::Event(event) => {
                if let Event::FileRead { request, .. }
                | Event::FileFound { request, .. }
                | Event::DirectoryFound { request, .. }
                | Event::DirectoryListed { request, .. }
                | Event::DirectoryMarked { request, .. } = &event
                {
                    self.reads.remove(request);
                }
                if let Event::Searched { request, .. } = &event {
                    self.searches.remove(request);
                }
                self.handle(event);
            }
            Input::Process(event, taken) => {
                self.handle(event);
                // So that its next words come no faster than they are taken.
                let _ = taken.send(());
            }
            Input::Looked(found) => self.looked(found),
            Input::Git(event, stamps) => {
                if !stamps.is_empty() {
                    self.git_look.get_or_insert_with(|| Instant::now() + LOOK);
                }
                for (path, stamp) in stamps {
                    // An older one stays, so that no change goes unseen.
                    self.git_stamps.entry(path).or_insert(stamp);
                }
                self.handle(event);
            }
            Input::GitLooked(found) => self.git_looked(found),
            Input::Debug(heard) => {
                for (debug, heard) in self.debuggers.heard(heard) {
                    self.handle(Event::Debug { debug, heard });
                }
            }
            Input::Language(heard) => {
                let out = self.languages.heard(heard);
                self.language_said(out);
            }
            Input::Connected(id, connection) => {
                self.connections.insert(id, *connection);
            }
            Input::Request { connection, frame } => {
                let Some(found) = self.connections.get(&connection) else {
                    return;
                };
                found.gate.leave();
                match frame {
                    Ok(frame) => self.request(connection, frame),
                    Err((seq, text)) => self.refuse(connection, seq, text),
                }
            }
            Input::Broken(id, why) => self.close(id, Some(CloseReason::Refused(why))),
            Input::Gone(id) => self.close(id, None),
            Input::Wake { tab, text } => self.wake_agent(&tab, &text),
            Input::StartAgent {
                title,
                program,
                args,
                directory,
                host,
            } => self.start_agent(title, program, args, directory, host),
            #[cfg(feature = "board")]
            Input::RemoteAgent {
                id,
                seq,
                title,
                program,
                args,
                directory,
                host,
                warning,
            } => {
                if self.connections.contains_key(&id) {
                    self.agent_terminal(id, seq, title, program, args, directory, host, &warning);
                }
            }
            Input::Stop => self.stopping = true,
        }
    }

    /// Answers a request that cannot be carried out. One that comes in place of a
    /// greeting ends the connection.
    fn refuse(&mut self, id: ConnectionId, seq: Option<u64>, text: String) {
        let Some(connection) = self.connections.get_mut(&id) else {
            return;
        };
        if connection.session.is_none() {
            self.close(id, Some(CloseReason::Refused(text)));
            return;
        }
        connection.seen = connection.seen.max(seq.unwrap_or(0));
        connection.outbox.push(ServerMessage::Error { seq, text });
    }

    fn request(&mut self, id: ConnectionId, frame: ClientFrame) {
        let ClientFrame { seq, request } = frame;
        let Some(connection) = self.connections.get_mut(&id) else {
            return;
        };
        let Some(session) = connection.session else {
            match request {
                Request::Hello(hello) if hello.version == VERSION => {
                    connection.seen = seq;
                    connection.capabilities = hello.capabilities;
                    // One in the server's own process is the server's line, and a
                    // control connection is gone at once.
                    let listed = hello.attach != Attach::Control;
                    connection.pid = hello.pid.filter(|&pid| listed && pid != std::process::id());
                    if let Some(pid) = connection.pid {
                        list_client(pid);
                    }
                    self.greet(id, hello.attach);
                    let folder = hello.directory.map(PathBuf::from);
                    let folder = folder.filter(|folder| folder.is_absolute() && folder.is_dir());
                    let session = self.connections.get(&id).and_then(|found| found.session);
                    if let (Some(session @ 1..), Some(folder)) = (session, folder) {
                        self.handle(Event::ClientFolder {
                            session: SessionId(session),
                            folder,
                        });
                    }
                }
                Request::Hello(hello) => {
                    let why = format!("the server speaks version {VERSION}, not {}", hello.version);
                    self.close(id, Some(CloseReason::Refused(why)));
                }
                _ => {
                    let why = "the first request must be a greeting".to_owned();
                    self.close(id, Some(CloseReason::Refused(why)));
                }
            }
            return;
        };
        connection.seen = connection.seen.max(seq);
        // C-g calls off a leaving that still waits, for which the client is still here.
        if let Request::Key { key }
        | Request::TerminalKey {
            key, event: 1 | 2, ..
        } = &request
            && key == "C-g"
            && self.departing.iter().any(|one| one.0 == SessionId(session))
        {
            self.departing.retain(|one| one.0 != SessionId(session));
            self.tell(SessionId(session), "Not leaving");
            return;
        }
        match request {
            Request::Hello(_) => self.refuse(id, Some(seq), "already greeted".to_owned()),
            Request::Detach => self.close(id, Some(CloseReason::Detached)),
            Request::Shutdown { force } => self.shut_down(id, seq, force),
            Request::OpenWindow {
                path,
                session,
                kind,
            } => self.open_window(id, seq, path, session, kind),
            Request::JumpTerminal { tab } => self.jump_terminal(id, seq, &tab),
            Request::AgentTerminal {
                title,
                program,
                args,
                directory,
                host,
                board,
            } => {
                #[cfg(feature = "board")]
                if !host.is_empty() && !board.is_empty() {
                    // Uploading and tunnelling block: not on this thread.
                    let back = self.inputs.clone();
                    std::thread::spawn(move || {
                        let tooled =
                            crate::remote_board::with_tools(&host, &program, &board, args.clone());
                        let (args, warning) = match tooled {
                            Ok(tooled) => (tooled, String::new()),
                            Err(why) => (args, format!("; without the Board's tools: {why}")),
                        };
                        let _ = back.send(Input::RemoteAgent {
                            id,
                            seq,
                            title,
                            program,
                            args,
                            directory,
                            host,
                            warning,
                        });
                    });
                    return;
                }
                let _ = board;
                self.agent_terminal(id, seq, title, program, args, directory, host, "");
            }
            Request::MergeTool {
                base,
                local,
                remote,
                merged,
                done,
                context,
            } => self.merge_tool(id, seq, [base, local, remote, merged, done], context),
            Request::DiffEdit {
                left,
                right,
                done,
                context,
            } => self.diff_edit(id, seq, [left, right, done], context),
            Request::Askpass { prompt, ticket } => self.askpass(id, seq, &prompt, ticket),
            // Only on a control connection: a window's client types instead.
            Request::Outside(request) if session == 0 => self.outside(id, seq, &request),
            _ if session == 0 => {
                let text = "a control connection has no session".to_owned();
                self.refuse(id, Some(seq), text);
            }
            Request::End => {
                self.close(id, Some(CloseReason::Ended));
                self.handle(Event::SessionEnded {
                    session: SessionId(session),
                });
            }
            Request::Columns {
                window,
                columns,
                margin,
            } => self.handle(Event::Columns {
                session: SessionId(session),
                window: WindowId(window),
                columns: usize::try_from(columns).unwrap_or(usize::MAX),
                margin: usize::try_from(margin).unwrap_or(usize::MAX),
            }),
            Request::Width { columns } => self.handle(Event::Width {
                session: SessionId(session),
                columns: usize::try_from(columns).unwrap_or(usize::MAX),
            }),
            Request::Resize { rows } => self.handle(Event::Viewport {
                session: SessionId(session),
                rows: rows as usize,
            }),
            Request::Advances { fonts } => match advances(fonts) {
                Ok(fonts) => self.handle(Event::Advances {
                    session: SessionId(session),
                    fonts,
                }),
                Err(text) => self.refuse(id, Some(seq), text),
            },
            Request::Scroll {
                lines,
                offset,
                window,
            } => self.handle(Event::Scroll {
                session: SessionId(session),
                window: window.map(WindowId),
                lines,
                offset,
            }),
            Request::Clipboard { id, text } => self.handle(Event::ClipboardRead {
                session: SessionId(session),
                request: RequestId(id),
                text: text.ok_or_else(|| "The clipboard holds no text".to_owned()),
            }),
            input => match self.input(SessionId(session), input) {
                Ok(event) => self.handle(event),
                Err(text) => self.refuse(id, Some(seq), text),
            },
        }
    }

    /// The event for something a session's user did.
    fn input(&self, session: SessionId, request: Request) -> Result<Event, String> {
        let held = self
            .editor
            .session(session)
            .map_or(0, |state| state.waiting());
        // C-g is how to get out, so it always gets in.
        let quits = matches!(&request, Request::Key { key } if key == "C-g")
            || matches!(&request, Request::TerminalKey { key, event: 1 | 2, .. } if key == "C-g");
        if held >= HELD && !quits {
            return Err("too much is waiting for the command; C-g gives up on it".to_owned());
        }
        match request {
            Request::Key { key } => match Key::sequence(&key).as_deref() {
                Ok([key]) => Ok(Event::Key { session, key: *key }),
                _ => {
                    let shown = &key[..key.floor_char_boundary(ECHOED)];
                    Err(format!("not a key: {shown:?}"))
                }
            },
            Request::TerminalKey { key, shift, event } => match Key::sequence(&key).as_deref() {
                Ok([key]) => Ok(Event::TerminalKey {
                    session,
                    key: *key,
                    press: KeyPress {
                        shift,
                        event: match event {
                            2 => KeyEvent::Repeat,
                            3 => KeyEvent::Release,
                            _ => KeyEvent::Press,
                        },
                    },
                }),
                _ => Err("not a key".to_owned()),
            },
            Request::Text { text } => Ok(Event::Text { session, text }),
            Request::Image { bytes, extension } => {
                let home =
                    std::env::var_os("HOME").ok_or("no home folder to keep a pasted image in")?;
                let directory = std::path::Path::new(&home).join(".vyne").join("pasted");
                let path = keep_image(&directory, &bytes, &extension)?;
                Ok(Event::Image { session, path })
            }
            Request::Divide {
                window,
                share,
                fine,
            } => Ok(Event::Divide {
                session,
                window: WindowId(window),
                share: fine.unwrap_or(u16::from(share.min(100)) * (WHOLE / 100)),
            }),
            Request::Float {
                window,
                width,
                height,
            } => Ok(Event::Float {
                session,
                window: WindowId(window),
                width,
                height,
            }),
            Request::Focus { window } => Ok(Event::Focus {
                session,
                window: WindowId(window),
            }),
            Request::Lens { window, line } => Ok(Event::Lens {
                session,
                window: WindowId(window),
                line,
            }),
            Request::Click {
                window,
                line,
                column,
                add,
            } => Ok(Event::Click {
                session,
                window: WindowId(window),
                line,
                column,
                add,
            }),
            Request::Mouse {
                window,
                line,
                column,
                action,
            } => Ok(Event::TerminalMouse {
                session,
                window: WindowId(window),
                line,
                column,
                action: match action {
                    vyne_protocol::MouseAction::Drag => vyne_core::terminal::MouseMove::Drag,
                    vyne_protocol::MouseAction::Release => vyne_core::terminal::MouseMove::Release,
                    vyne_protocol::MouseAction::Motion => vyne_core::terminal::MouseMove::Motion,
                },
            }),
            Request::Ui {
                window,
                target: UiTarget::Element { surface, element },
                event,
                value,
            } => Ok(Event::Ui {
                session,
                window: WindowId(window),
                surface,
                element,
                event,
                key: match value {
                    Some(Value::Text(key)) => key,
                    _ => String::new(),
                },
            }),
            Request::Ui {
                target: UiTarget::Segment { name },
                ..
            } => Ok(Event::StatusItem { session, name }),
            Request::Tab {
                window,
                buffer,
                close,
            } => Ok(Event::Tab {
                session,
                window: WindowId(window),
                buffer: BufferId(buffer),
                close,
            }),
            Request::SwitchWorkspace { workspace } => Ok(Event::SwitchWorkspace {
                session,
                workspace: WorkspaceId(workspace),
            }),
            Request::Choose { number, text } => Ok(Event::Choose {
                session,
                number: usize::try_from(number).unwrap_or(usize::MAX),
                text,
            }),
            Request::Command { name } => Ok(Event::Invoke {
                session,
                command: name,
            }),
            Request::Open { path } => {
                let path = PathBuf::from(path);
                if !path.is_absolute() {
                    return Err("the path must be absolute".to_owned());
                }
                Ok(Event::OpenFile { session, path })
            }
            other => Err(format!("{other:?} is not input")),
        }
    }

    /// Does what a program outside the editor asks, if it may (M10). What takes the
    /// editor a while is answered once it is done: see [`Core::outside_settle`].
    fn outside(&mut self, id: ConnectionId, seq: u64, request: &Outside) {
        let caller = outside::caller(request.token.as_deref());
        let name = caller.as_ref().map_or("refused", |caller| &caller.name);
        let name = name.to_owned();
        let step = caller.and_then(|caller| {
            if !self.rates.allow(&caller.name, Instant::now()) {
                return Err("too many calls: wait a moment".to_owned());
            }
            let needed = outside::needs(&request.call);
            let all = caller.scopes.contains(&Scope::Eval);
            if !all && !caller.scopes.contains(&needed) {
                let needed = needed.name();
                return Err(format!("{} has no permission to {needed}", caller.name));
            }
            if self.pending.contains_key(&id) {
                return Err("the call before this one is not answered yet".to_owned());
            }
            self.outside_call(&caller, &request.call)
        });
        match step {
            Ok(Step::Done(text)) => {
                outside::record(&name, request, "done");
                self.outside_answer(id, seq, Ok(text));
            }
            Ok(Step::Wait(session, answers)) => {
                outside::record(&name, request, "started");
                let pending = Pending {
                    seq,
                    session,
                    answers,
                };
                self.pending.insert(id, pending);
            }
            Err(why) => {
                outside::record(&name, request, &why);
                self.outside_answer(id, seq, Err(why));
            }
        }
    }

    fn outside_answer(&mut self, id: ConnectionId, seq: u64, answered: Result<String, String>) {
        let (ok, text) = match answered {
            Ok(text) => (true, text),
            Err(why) => (false, why),
        };
        if let Some(connection) = self.connections.get_mut(&id) {
            connection
                .outbox
                .push(ServerMessage::Outside { seq, ok, text });
        }
    }

    /// Goes on with the calls whose sessions have nothing under way: answers what a
    /// command asks, or says what came of it and ends the session.
    fn outside_settle(&mut self) {
        let idle: Vec<ConnectionId> = self
            .pending
            .iter()
            .filter(|(_, call)| {
                let session = self.editor.session(call.session);
                let busy = session
                    .is_some_and(|state| state.running_command().is_some() || state.waiting() > 0);
                !busy && self.editor.opening(call.session).is_none()
            })
            .map(|(&id, _)| id)
            .collect();
        for id in idle {
            let Some(mut call) = self.pending.remove(&id) else {
                continue;
            };
            let session = call.session;
            let state = self.editor.session(session);
            let asks = state.and_then(|state| state.prompt());
            let asks = asks.map(|prompt| prompt.label().to_owned());
            let answered = match (asks, call.answers.pop_front()) {
                (Some(_), Some(text)) => {
                    self.pending.insert(id, call);
                    // A prompt may begin with an input of its own, which the answer
                    // replaces.
                    let state = self.editor.session(session);
                    let prompt = state.and_then(|state| state.prompt());
                    let there = prompt.map_or(0, |prompt| prompt.input().chars().count());
                    if there > 0 {
                        self.press(session, "C-e");
                        for _ in 0..there {
                            self.press(session, "DEL");
                        }
                    }
                    self.handle(Event::Text { session, text });
                    self.press(session, "RET");
                    continue;
                }
                (Some(label), None) => Err(format!("it asks more than was answered: {label}")),
                (None, _) => {
                    let echo = self.editor.session(session).and_then(Session::echo);
                    Ok(echo.unwrap_or_default().to_owned())
                }
            };
            // Ends whatever it still asks.
            self.handle(Event::SessionEnded { session });
            self.outside_answer(id, call.seq, answered);
        }
    }

    fn outside_call(&mut self, caller: &outside::Caller, call: &Call) -> Result<Step, String> {
        // Edits are told apart by this name.
        let agent = format!("outside:{}", caller.name);
        let all = caller.scopes.contains(&Scope::Eval);
        let guard = |path: &Path| {
            if !all && outside::guarded(path) {
                return Err("Vyne's own files need permission to eval".to_owned());
            }
            Ok(())
        };
        let buffer_path = |editor: &Editor, name: &str| {
            let found = editor.buffers().find(|(_, open)| open.name() == name);
            let (_, open) = found.ok_or_else(|| format!("no buffer is named {name}"))?;
            Ok::<_, String>(open.path().map(Path::to_owned))
        };
        match call {
            Call::Commands => {
                let commands = self.editor.registry().iter();
                let commands = commands.filter(|command| !command.name.starts_with('%'));
                let listed: Vec<_> = commands
                    .map(|command| {
                        json!({
                            "name": command.name,
                            "about": command.description,
                            "category": command.category,
                        })
                    })
                    .collect();
                outside::answer(&json!(listed)).map(Step::Done)
            }
            Call::Buffers => {
                let listed: Vec<_> = self
                    .editor
                    .buffers()
                    .map(|(_, open)| {
                        json!({
                            "name": open.name(),
                            "path": open.path(),
                            "modified": open.buffer().is_modified(),
                        })
                    })
                    .collect();
                outside::answer(&json!(listed)).map(Step::Done)
            }
            Call::Read { buffer } => {
                if let Some(path) = buffer_path(&self.editor, buffer)? {
                    guard(&path)?;
                }
                let found = self
                    .editor
                    .buffers()
                    .find(|(_, open)| open.name() == buffer);
                let (_, open) = found.ok_or("the buffer is gone")?;
                outside::sized(open.buffer().text().to_string()).map(Step::Done)
            }
            Call::Open { path } => {
                let path = PathBuf::from(path);
                if !path.is_absolute() {
                    return Err("the path must be absolute".to_owned());
                }
                guard(&path)?;
                let session = self.outside_session();
                self.handle(Event::OpenFile { session, path });
                Ok(Step::Wait(session, VecDeque::new()))
            }
            Call::Edit { buffer, old, new } => {
                if let Some(path) = buffer_path(&self.editor, buffer)? {
                    guard(&path)?;
                }
                for effect in self.editor.outside_edit(&agent, buffer, old, new)? {
                    self.carry_out(effect);
                }
                Ok(Step::Done("edited, not saved".to_owned()))
            }
            Call::Undo => Ok(self.outside_run("%outside-undo", vec![agent])),
            Call::Eval { code } => Ok(self.outside_run("%outside-eval", vec![code.clone()])),
            Call::Process { line } => {
                Ok(self.outside_invoke("compile", std::slice::from_ref(line)))
            }
            Call::Command { name, answers } => {
                if self.editor.registry().get(name).is_none() {
                    return Err(format!("no command is named {name}"));
                }
                Ok(self.outside_invoke(name, answers))
            }
        }
    }

    /// A session of one call's own, so that nothing moves in the user's windows.
    fn press(&mut self, session: SessionId, keys: &str) {
        for key in Key::sequence(keys).into_iter().flatten() {
            self.handle(Event::Key { session, key });
        }
    }

    fn outside_session(&mut self) -> SessionId {
        self.sessions += 1;
        let session = SessionId(self.sessions);
        self.handle(Event::SessionStarted {
            session,
            user: OWNER,
        });
        session
    }

    fn outside_run(&mut self, command: &str, data: Vec<String>) -> Step {
        let session = self.outside_session();
        for effect in self.editor.outside_command(session, command, data) {
            self.carry_out(effect);
        }
        Step::Wait(session, VecDeque::new())
    }

    /// Runs a command as a user would, to answer what it asks in turn.
    fn outside_invoke(&mut self, name: &str, answers: &[String]) -> Step {
        let session = self.outside_session();
        self.handle(Event::Invoke {
            session,
            command: name.to_owned(),
        });
        Step::Wait(session, answers.iter().cloned().collect())
    }

    fn greet(&mut self, id: ConnectionId, attach: Attach) {
        let session = match attach {
            Attach::Control => 0,
            Attach::New => {
                self.sessions += 1;
                self.handle(Event::SessionStarted {
                    session: SessionId(self.sessions),
                    user: OWNER,
                });
                self.sessions
            }
            Attach::Session(session) => {
                if self.editor.session(SessionId(session)).is_none() {
                    let why = format!("there is no session {session}");
                    self.close(id, Some(CloseReason::Refused(why)));
                    return;
                }
                if let Some(other) = self.connection_of(session) {
                    self.close(other, Some(CloseReason::Replaced));
                }
                session
            }
        };
        if session != 0 {
            let draws = self.connections.get(&id);
            let splits = draws.is_some_and(|found| found.capabilities.draws(SPLIT, 1));
            self.handle(Event::Drawing {
                session: SessionId(session),
                splits,
                floats: draws.is_some_and(|found| found.capabilities.draws(FLOAT, 1)),
                tabs: draws.is_some_and(|found| found.capabilities.draws(TAB_LINE, 1)),
                clipboard: draws.is_some_and(|found| found.capabilities.clipboard),
            });
            self.handle(Event::Scaled {
                session: SessionId(session),
                scaled: self
                    .connections
                    .get(&id)
                    .is_some_and(|found| found.capabilities.scaled_faces),
            });
        }
        let Some(connection) = self.connections.get_mut(&id) else {
            return;
        };
        connection.session = Some(session);
        connection.outbox.push(ServerMessage::Welcome {
            version: VERSION,
            session,
            // shortcut: no client reads this for `advances`; one sends it only on a
            // style that names a family, which an older server never sends.
            accepts: vec![
                "ui".into(),
                "open-window".into(),
                "advances".into(),
                "image".into(),
            ],
        });
        // A control connection draws nothing.
        if session != 0 && connection.capabilities.style {
            let style = Box::new(style(&self.editor));
            connection.outbox.push(ServerMessage::Style(style));
        }
    }

    fn connection_of(&self, session: u64) -> Option<ConnectionId> {
        self.connections
            .iter()
            .find(|(_, connection)| connection.session == Some(session))
            .map(|(&id, _)| id)
    }

    /// Has the editor show an agent's terminal in the window of the lowest session that
    /// has one, the one that has been open longest.
    fn jump_terminal(&mut self, id: ConnectionId, seq: u64, tab: &str) {
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        match target {
            Some(session) => {
                vyne_script::request_jump(tab);
                self.handle(Event::Invoke {
                    session: SessionId(session),
                    command: "agent-terminal-jump".to_owned(),
                });
                let text = "terminal requested".to_owned();
                self.reply(id, text);
            }
            None => self.refuse(id, Some(seq), "no editor window is open".to_owned()),
        }
    }

    /// Has the editor open its merge editor on the files of Git's merge tool, in the window
    /// of the lowest session that has one, as `jump_terminal` chooses.
    fn merge_tool(&mut self, id: ConnectionId, seq: u64, paths: [String; 5], context: Vec<String>) {
        if paths
            .iter()
            .any(|path| !std::path::Path::new(path).is_absolute())
        {
            return self.refuse(id, Some(seq), "the paths must be absolute".to_owned());
        }
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        match target {
            Some(session) => {
                vyne_script::request_mergetool(paths, context);
                self.handle(Event::Invoke {
                    session: SessionId(session),
                    command: "vc-mergetool-start".to_owned(),
                });
                let text = "merge editor requested".to_owned();
                self.reply(id, text);
            }
            None => self.refuse(id, Some(seq), "no editor window is open".to_owned()),
        }
    }

    /// A login refused for want of a key: the editor asks for the key file, in the window
    /// of the lowest session that has one (`remote-key-ask`).
    fn ask_for_key(&mut self) {
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        if let Some(session) = target {
            self.handle(Event::Invoke {
                session: SessionId(session),
                command: "remote-key-ask".to_owned(),
            });
        }
    }

    /// `vyne askpass`: a new question is queued and the editor told to ask it, in the window
    /// of the lowest session that has one; with a ticket, what became of it is said, and the
    /// secret handed over once if it is there. A question the user cancels is found by its
    /// prompt having gone, and one that waits for the prompt before it is asked again.
    fn askpass(&mut self, id: ConnectionId, seq: u64, prompt: &str, ticket: u64) {
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        let reply = if ticket == 0 {
            match target {
                // The first poll has the prompt opened, if none is open.
                Some(session) => Ok(format!(
                    "ticket {}",
                    vyne_script::askpass_request(prompt, session)
                )),
                None => Err("no editor window is open".to_owned()),
            }
        } else {
            let editor = &self.editor;
            let asking = |session: u64| {
                let state = editor.session(SessionId(session));
                state
                    .and_then(|state| state.prompt())
                    .map(|prompt| prompt.command() == "vc-askpass-answered")
            };
            match vyne_script::askpass_poll(ticket, &asking) {
                vyne_script::AskpassPoll::Pending => Ok("pending".to_owned()),
                vyne_script::AskpassPoll::Again(session) => {
                    self.handle(Event::Invoke {
                        session: SessionId(session),
                        command: "vc-askpass-start".to_owned(),
                    });
                    Ok("pending".to_owned())
                }
                vyne_script::AskpassPoll::Answer(secret) => Ok(format!("answer {secret}")),
                vyne_script::AskpassPoll::Cancelled => Err("cancelled".to_owned()),
            }
        };
        match reply {
            Ok(text) => self.reply(id, text),
            Err(why) => self.refuse(id, Some(seq), why),
        }
    }

    /// Has the editor open its diff editor on the two trees of Jujutsu's `split -i` or
    /// `squash -i`, in the window of the lowest session that has one.
    fn diff_edit(&mut self, id: ConnectionId, seq: u64, trees: [String; 3], context: Vec<String>) {
        if trees
            .iter()
            .any(|path| !std::path::Path::new(path).is_absolute())
        {
            return self.refuse(id, Some(seq), "the paths must be absolute".to_owned());
        }
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        match target {
            Some(session) => {
                let [left, right, done] = trees;
                vyne_script::request_diffedit(left, right, done, context);
                self.handle(Event::Invoke {
                    session: SessionId(session),
                    command: "vc-diffedit-start".to_owned(),
                });
                let text = "diff editor requested".to_owned();
                self.reply(id, text);
            }
            None => self.refuse(id, Some(seq), "no editor window is open".to_owned()),
        }
    }

    /// Starts an agent the board asked for in a terminal of the lowest editor session, left
    /// in the background; with no editor open there is nowhere to start it.
    fn start_agent(
        &mut self,
        title: String,
        program: String,
        args: Vec<String>,
        directory: String,
        host: String,
    ) {
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        let Some(session) = target else { return };
        let queued = if host.is_empty() {
            vyne_script::queue_agent_terminal(title, program, args, directory)
        } else {
            vyne_script::queue_agent_terminal_on(title, program, args, directory, host)
        };
        if queued.is_ok() {
            self.handle(Event::Invoke {
                session: SessionId(session),
                command: "agent-terminal-start-quietly".to_owned(),
            });
        }
    }

    /// Types text into an agent's terminal through the lowest editor session, as
    /// `jump_terminal` shows one; with no editor open there is nobody to type it.
    fn wake_agent(&mut self, tab: &str, text: &str) {
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        if let Some(session) = target {
            vyne_script::queue_wake(tab, text);
            self.handle(Event::Invoke {
                session: SessionId(session),
                command: "agent-terminal-wake".to_owned(),
            });
        }
    }

    /// Queues an agent's terminal and has the editor start and show it, as `jump_terminal`
    /// has it show one; on `host` over ssh when it is not "".
    #[allow(clippy::too_many_arguments)]
    fn agent_terminal(
        &mut self,
        id: ConnectionId,
        seq: u64,
        title: String,
        program: String,
        args: Vec<String>,
        directory: String,
        host: String,
        warning: &str,
    ) {
        let target = self
            .connections
            .values()
            .filter_map(|found| found.session)
            .filter(|&session| session > 0)
            .min();
        let Some(session) = target else {
            return self.refuse(id, Some(seq), "no editor window is open".to_owned());
        };
        let queued = if host.is_empty() {
            vyne_script::queue_agent_terminal(title, program, args, directory)
        } else {
            vyne_script::queue_agent_terminal_on(title, program, args, directory, host)
        };
        match queued {
            Ok(tab) => {
                self.handle(Event::Invoke {
                    session: SessionId(session),
                    command: "agent-terminal-start-queued".to_owned(),
                });
                let text = format!("started in {tab}{warning}");
                self.reply(id, text);
            }
            Err(why) => self.refuse(id, Some(seq), why),
        }
    }

    /// Passes a request for a window to a connected window process, which is the one
    /// that has been connected longest, and says so to whoever asked.
    fn open_window(
        &mut self,
        id: ConnectionId,
        seq: u64,
        path: Option<String>,
        session: Option<u64>,
        kind: vyne_protocol::WindowKind,
    ) {
        if path
            .as_deref()
            .is_some_and(|path| !std::path::Path::new(path).is_absolute())
        {
            return self.refuse(id, Some(seq), "the path must be absolute".to_owned());
        }
        // The board is buffers of the editor (M56): a link or `vyne board` shows them in a
        // session that has a window, or else in a new window, which runs the same command.
        if let vyne_protocol::WindowKind::Board { project, goal } = &kind {
            vyne_script::set_board_link(
                project.clone().unwrap_or_default(),
                goal.clone().unwrap_or_default(),
            );
            let shown = self
                .connections
                .iter()
                .filter(|(other, found)| **other != id && found.capabilities.scaled_faces)
                .filter_map(|(&other, found)| Some((other, found.session?)))
                .filter(|&(_, session)| session != 0)
                .max();
            if let Some((_, session)) = shown {
                self.handle(Event::Invoke {
                    session: SessionId(session),
                    command: "board-open-link".to_owned(),
                });
                return self.reply(id, "board shown".to_owned());
            }
            // A window just started has its own first window; the board is not for a second.
            if session == Some(0) {
                return self.refuse(id, Some(seq), "no window shows it yet".to_owned());
            }
        }
        let target = self
            .connections
            .iter()
            .filter(|(other, found)| **other != id && found.capabilities.open_windows)
            .map(|(&other, _)| other)
            .min();
        match target {
            Some(target) => {
                self.connections[&target]
                    .outbox
                    .push(ServerMessage::OpenWindow {
                        path,
                        session,
                        kind,
                    });
                let text = "window requested".to_owned();
                self.reply(id, text);
            }
            None => self.refuse(id, Some(seq), "no window process is connected".to_owned()),
        }
    }

    /// A command asked for the Board (`board-open!`): its goals, in the asking session (M56).
    fn open_board(&mut self, session: u64, project: Option<String>) {
        vyne_script::set_board_link(project.unwrap_or_default(), String::new());
        self.handle(Event::Invoke {
            session: SessionId(session),
            command: "board-open-link".to_owned(),
        });
    }

    /// How long a formatter may take, which is as long as leaving waits for one.
    fn tool_time(&self) -> Duration {
        // shortcut: the global setting, and any formatter anywhere holds every client that
        // leaves the asking way, though not one that forces it; ask per session and buffer
        // if that is felt.
        match self.editor.style().setting("tool-seconds") {
            Some(&Setting::Integer(seconds)) => Duration::from_secs(seconds.max(0) as u64),
            _ => Duration::ZERO,
        }
    }

    /// Lets go of the clients that asked to leave, once nothing they wait on is under
    /// way. One whose leaving would end the server with files unsaved is asked first.
    fn let_go(&mut self, formatting: bool) {
        for (session, leave, asked, mut told) in std::mem::take(&mut self.departing) {
            let held = formatting && asked.elapsed() < self.tool_time();
            if held || self.editor.is_saving(session) {
                if held && !told {
                    self.tell(
                        session,
                        "Waiting for a formatter before leaving; C-g to stay",
                    );
                    told = true;
                }
                self.departing.push((session, leave, asked, told));
                continue;
            }
            let Some(id) = self.connection_of(session.0) else {
                continue;
            };
            let unsaved: Vec<String> = self
                .editor
                .buffers()
                .filter(|(_, open)| open.path().is_some() && open.buffer().is_modified())
                .map(|(_, open)| open.name().to_owned())
                .collect();
            let kept = leave == Leave::Asking && !self.may_quit(Some(id));
            if unsaved.is_empty() || kept {
                self.close(id, Some(CloseReason::Detached));
            } else if leave == Leave::Saved {
                let text = format!("Not quitting: {} is not saved", unsaved.join(", "));
                self.tell(session, &text);
            } else {
                for effect in self
                    .editor
                    .outside_command(session, "%ask-to-leave", unsaved)
                {
                    self.carry_out(effect);
                }
            }
        }
    }

    fn shut_down(&mut self, id: ConnectionId, seq: u64, force: bool) {
        let unsaved: Vec<&str> = self
            .editor
            .buffers()
            .filter(|(_, open)| open.path().is_some() && open.buffer().is_modified())
            .map(|(_, open)| open.name())
            .collect();
        if unsaved.is_empty() || force {
            self.stopping = true;
        } else {
            let lost = if self.copies.is_some() {
                "and then only recovery copies keep them"
            } else {
                "which loses them"
            };
            let text = format!(
                "unsaved changes in {}; stopping must be forced, {lost}",
                unsaved.join(", ")
            );
            self.refuse(id, Some(seq), text);
        }
    }

    /// Whether the server would stop if no one but control connections were left,
    /// leaving `besides` out.
    fn may_quit(&self, besides: Option<ConnectionId>) -> bool {
        let alone = self
            .connections
            .iter()
            .all(|(&id, connection)| Some(id) == besides || connection.session == Some(0));
        let kept = self.editor.style().setting(KEEP_RUNNING) == Some(&Setting::Bool(true));
        // With nowhere to copy unsaved text to, stopping would lose it.
        let losing = self.copies.is_none()
            && self
                .editor
                .buffers()
                .any(|(_, open)| open.path().is_some() && open.buffer().is_modified());
        self.quit_when_alone && alone && !kept && !losing
    }

    /// Ends a connection, saying why if it can still be told. Its session remains.
    fn close(&mut self, id: ConnectionId, mut reason: Option<CloseReason>) {
        // A client told it was detached would think it can come back.
        if reason == Some(CloseReason::Detached) && self.may_quit(Some(id)) {
            reason = Some(CloseReason::Stopping);
        }
        if let Some(call) = self.pending.remove(&id) {
            self.handle(Event::SessionEnded {
                session: call.session,
            });
        }
        if let Some(connection) = self.connections.remove(&id) {
            if let Some(pid) = connection.pid {
                vyne_script::monitor::forget(pid);
            }
            self.left |= connection.session.is_some_and(|session| session != 0);
            connection.gate.close();
            match reason {
                Some(reason) => connection.outbox.close(reason),
                None => connection.outbox.finish(),
            }
        }
    }

    fn handle(&mut self, event: Event) {
        let ended = match event {
            Event::SessionEnded { session } => Some(session),
            _ => None,
        };
        for effect in self.editor.handle(event) {
            self.carry_out(effect);
        }
        // Its threads go once they have nothing left to do. They are not waited for.
        if let Some(session) = ended {
            self.searchers.remove(&session);
        }
    }

    fn language_said(&mut self, out: Vec<Out>) {
        for said in out {
            match said {
                Out::Event(event) => self.handle(event),
                Out::Say(text) => self.tell_all(text),
                Out::Refused(text) => {
                    self.handle(Event::ServerLog { text: text.clone() });
                    self.tell_all(text);
                }
            }
        }
    }

    /// Answers a request with text that the program that asked reads. An editor draws
    /// none of it, as a client draws what its view says, so what is for a person goes
    /// through [`Server::tell`].
    fn reply(&self, id: ConnectionId, text: String) {
        self.connections[&id]
            .outbox
            .push(ServerMessage::Message { text });
    }

    /// Says something in one session's message area, and keeps it in `*messages*`.
    fn tell(&mut self, session: SessionId, text: &str) {
        let (sessions, text) = (vec![session], text.to_owned());
        self.handle(Event::Told { sessions, text });
    }

    /// Says something to every editor there is, and keeps it once in `*messages*`,
    /// also when there is none.
    fn tell_all(&mut self, text: String) {
        eprintln!("vyne: {text}");
        let sessions = self
            .connections
            .values()
            .filter_map(|connection| connection.session.filter(|&session| session != 0))
            .map(SessionId)
            .collect();
        self.handle(Event::Told { sessions, text });
    }

    fn carry_out(&mut self, effect: Effect) {
        match effect {
            Effect::ReadFile { request, path } => self.read(request, path),
            Effect::ListDirectory { request, path } => self.list(request, path),
            Effect::MarkDirectory {
                request,
                path,
                deep,
            } => self.mark(request, path, deep),
            // At once, so that there is something to compare later changes with.
            Effect::Watch => self.look = Some(Instant::now()),
            Effect::FindFile { request, path } => self.find(request, path),
            Effect::Search(job) => self.search(*job),
            Effect::ProjectSearch(job) => self.search_project(*job),
            Effect::Parse(job) => self.parse(*job),
            Effect::ReadGit {
                request,
                buffer,
                path,
                dropped,
            } => self.read_git(request, buffer, path, dropped),
            Effect::Compare(job) => self.compare(*job),
            Effect::CancelSearch { request } => {
                if let Some(cancel) = self.searches.remove(&request) {
                    cancel.cancel();
                }
            }
            Effect::CancelRead { request } => {
                if let Some(cancel) = self.reads.remove(&request) {
                    cancel.cancel();
                }
            }
            Effect::WriteFile {
                request,
                path,
                snapshot,
                format,
                expect,
            } => self.write(request, path, snapshot, format, expect),
            Effect::OperateFiles {
                request,
                operations,
            } => self.operate(request, operations),
            Effect::AutoSave {
                request,
                path,
                contents,
            } => self.copy(request, path, contents),
            Effect::DiscardRecovery { path, every } => {
                if let Some(copies) = self.copies.clone() {
                    self.copiers.submit(move || {
                        let gone = match every {
                            true => copies.discard(&path),
                            false => copies.discard_newest(&path),
                        };
                        if let Err(error) = gone {
                            let path = path.display();
                            eprintln!("vyne: cannot discard the recovery copy of {path}: {error}");
                        }
                    });
                }
            }
            Effect::Message { session, text } => {
                if let Some(id) = self.connection_of(session.0) {
                    self.connections[&id]
                        .outbox
                        .push(ServerMessage::Message { text });
                }
            }
            Effect::KeepWorkspaces => self.keep_workspaces(true),
            Effect::Restyled => {
                let style = style(&self.editor);
                for connection in self.connections.values() {
                    let drawing = connection.session.is_some_and(|session| session != 0);
                    if drawing && connection.capabilities.style {
                        let style = Box::new(style.clone());
                        connection.outbox.push(ServerMessage::Style(style));
                    }
                }
            }
            Effect::Disconnect { session, leave } => match self.connection_of(session.0) {
                Some(id) if leave == Leave::Anyway => {
                    self.close(id, Some(CloseReason::Detached));
                }
                // Looked at once what was asked to be saved is written.
                Some(_) => self.departing.push((session, leave, Instant::now(), false)),
                None => {}
            },
            Effect::OpenBoard { session, project } => self.open_board(session.0, project),
            Effect::SetClipboard { session, text } => {
                if let Some(id) = self.connection_of(session.0) {
                    self.connections[&id]
                        .outbox
                        .push(ServerMessage::SetClipboard { text });
                }
            }
            Effect::ReadClipboard { session, request } => self.read_clipboard(session, request),
            Effect::RunScript(call) => self.runtime.run(*call),
            Effect::RunBeside(call) => self.runtime.run_beside(*call),
            Effect::MatchLines {
                request,
                name,
                lines,
            } => self.runtime.match_lines(request, name, lines),
            Effect::MatchStyle {
                request,
                name,
                query,
                candidates,
            } => self.runtime.match_style(request, name, query, candidates),
            Effect::InterruptScript { ticket } => self.runtime.interrupt(ticket),
            Effect::Complete {
                request,
                source,
                input,
            } => self.runtime.complete(request, source, input),
            Effect::CompleteWord {
                request,
                word,
                mode,
            } => self.runtime.complete_word(request, word, mode),
            Effect::EndSource { source, pending } => self.runtime.end_source(source, pending),
            Effect::LoadHistory => self.load_history(),
            Effect::KeepHistory { answers } => self.keep_history(answers),
            Effect::RestoreAnswers { answers } => self.runtime.restore_answers(answers),
            Effect::KeepDefaults { session, defaults } => self.keep_defaults(session, defaults),
            Effect::RestoreDefaults { defaults } => self.runtime.restore_defaults(defaults),
            Effect::Document(job) => {
                // Opening and restarting say only what went wrong.
                let out = self.languages.job(*job);
                self.language_said(out);
            }
            // Views are taken from the editor's state, and language servers are told
            // of the documents they have.
            Effect::Opened { .. } => {}
            Effect::Changed { buffer, applied } => {
                if !self.languages.changed(buffer, &applied) {
                    eprintln!(
                        "vyne: a language server's copy of buffer {} was lost",
                        buffer.0
                    );
                    // Said through the queue, since the editor is handling an event.
                    let event = Event::ReopenDocument { buffer };
                    let _ = self.inputs.send(Input::Event(event));
                }
            }
            Effect::Closed { buffer } => {
                let out = self.languages.closed(buffer);
                self.language_said(out);
                self.processes.closed(buffer);
                self.terminals.closed(buffer);
            }
            Effect::Terminal(job) => {
                if let Some(event) = self.terminals.job(job) {
                    self.handle(event);
                }
            }
            Effect::Process(job) => {
                if let Some(event) = self.processes.job(job) {
                    self.handle(event);
                }
            }
            Effect::Debug(job) => {
                for (debug, heard) in self.debuggers.job(job) {
                    self.handle(Event::Debug { debug, heard });
                }
            }
            Effect::EditRejected { buffer, error } => {
                eprintln!("vyne: an edit of buffer {} was refused: {error}", buffer.0);
            }
            Effect::NotDefined { error } => eprintln!("vyne: {error}"),
            Effect::NotBound { error } => eprintln!("vyne: {error}"),
        }
    }

    fn readers_of(&self, path: &std::path::Path) -> &Pool {
        let text = path.to_str().unwrap_or_default();
        // Listing `/` and a forge's owner run programs to complete names.
        let asks = text == "/" || text.starts_with("/github:") || text.starts_with("/gitlab:");
        match asks || vyne_core::remote::Name::of(path).is_some() {
            true => &self.remote_readers,
            false => &self.readers,
        }
    }

    fn read(&mut self, request: RequestId, path: PathBuf) {
        let wanted = path.clone();
        let cancel = Cancel::default();
        self.reads.insert(request, cancel.clone());
        let files = Arc::clone(&self.files);
        let copies = self.copies.clone();
        let inputs = self.inputs.clone();
        self.readers_of(&wanted).submit(move || {
            if cancel.is_cancelled() {
                return;
            }
            if let Some(path) = files.directory(&path) {
                let event = Event::DirectoryFound { request, path };
                let _ = inputs.send(Input::Event(event));
                return;
            }
            // Every read wanted is answered, even one that fails badly.
            let result = guarded(|| load(&*files, copies.as_deref(), &path, &cancel))
                .unwrap_or_else(|| Err("reading it failed unexpectedly".to_owned()));
            let _ = inputs.send(Input::Event(Event::FileRead { request, result }));
        });
    }

    /// Looks at the watched directories, off this thread.
    fn look_at_directories(&mut self) {
        let paths = self.editor.watched();
        if paths.is_empty() {
            self.stamps.clear();
            self.look = None;
            return;
        }
        self.look = None;
        self.looking = true;
        let files = Arc::clone(&self.files);
        let inputs = self.inputs.clone();
        self.readers.submit(move || {
            let found = guarded(|| {
                let stamps = paths.into_iter().map(|path| {
                    let stamp = files.directory_stamp(&path);
                    (path, stamp)
                });
                stamps.collect()
            });
            let _ = inputs.send(Input::Looked(found.unwrap_or_default()));
        });
    }

    /// Tells the editor of the directories that are not as they were.
    fn looked(&mut self, found: Vec<(PathBuf, Option<DirectoryStamp>)>) {
        self.looking = false;
        // One asked for while this one was under way is not put off.
        self.look.get_or_insert_with(|| Instant::now() + LOOK);
        let before = std::mem::replace(&mut self.stamps, found.into_iter().collect());
        let changed: Vec<PathBuf> = self
            .stamps
            .iter()
            .filter(|&(path, stamp)| before.get(path).is_some_and(|was| was != stamp))
            .map(|(path, _)| path.clone())
            .collect();
        for path in changed {
            self.handle(Event::DirectoryChanged { path });
        }
    }

    /// Says what is at a path that is to be written to.
    fn find(&mut self, request: RequestId, path: PathBuf) {
        let wanted = path.clone();
        let cancel = Cancel::default();
        self.reads.insert(request, cancel.clone());
        let files = Arc::clone(&self.files);
        let inputs = self.inputs.clone();
        self.readers_of(&wanted).submit(move || {
            if cancel.is_cancelled() {
                return;
            }
            let result = guarded(|| {
                let (path, contents) = files.read(&path, &cancel)?;
                let exists = contents.is_some();
                Ok(Found { path, exists })
            })
            .unwrap_or_else(|| Err("looking at it failed unexpectedly".to_owned()));
            let _ = inputs.send(Input::Event(Event::FileFound { request, result }));
        });
    }

    /// Asks a session's client for its clipboard, and says it did not answer if it
    /// has not in a while. A later answer is ignored by then.
    fn read_clipboard(&mut self, session: SessionId, request: RequestId) {
        let silent = move |why: &str| {
            Input::Event(Event::ClipboardRead {
                session,
                request,
                text: Err(why.to_owned()),
            })
        };
        let Some(id) = self.connection_of(session.0) else {
            let _ = self
                .inputs
                .send(silent("No client is there to read the clipboard"));
            return;
        };
        let ask = ServerMessage::ReadClipboard { id: request.0 };
        self.connections[&id].outbox.push(ask);
        let inputs = self.inputs.clone();
        let waiting = thread::Builder::new().name("vyne-clipboard".to_owned());
        let spawned = waiting.spawn(move || {
            thread::sleep(CLIPBOARD_PATIENCE);
            let _ = inputs.send(silent("The clipboard did not answer"));
        });
        if spawned.is_err() {
            let _ = self
                .inputs
                .send(silent("The clipboard cannot be waited for"));
        }
    }

    fn list(&mut self, request: RequestId, path: PathBuf) {
        let wanted = path.clone();
        let cancel = Cancel::default();
        self.reads.insert(request, cancel.clone());
        let files = Arc::clone(&self.files);
        let inputs = self.inputs.clone();
        self.readers_of(&wanted).submit(move || {
            if cancel.is_cancelled() {
                return;
            }
            let result = guarded(|| files.list(&path, &cancel))
                .unwrap_or_else(|| Err("listing it failed unexpectedly".to_owned()));
            let _ = inputs.send(Input::Event(Event::DirectoryListed { request, result }));
        });
    }

    /// Asks Git what has changed in a directory, on threads of its own, so that a
    /// slow answer holds up neither files nor the marks beside their lines.
    fn mark(&mut self, request: RequestId, path: PathBuf, deep: bool) {
        let cancel = Cancel::default();
        self.reads.insert(request, cancel.clone());
        let inputs = self.inputs.clone();
        self.markers.submit(move || {
            if cancel.is_cancelled() {
                return;
            }
            let wanted = || !cancel.is_cancelled();
            let changed = guarded(|| match deep {
                true => repository::changed_files(&path, STATUSES, &wanted),
                false => repository::statuses(&path, STATUSES, &wanted),
            });
            let changed = changed.unwrap_or_default().into_iter();
            let changed = changed.map(|(path, state)| (path, state.to_owned()));
            let changed = changed.collect();
            let _ = inputs.send(Input::Event(Event::DirectoryMarked { request, changed }));
        });
    }

    fn write(
        &mut self,
        request: RequestId,
        path: PathBuf,
        snapshot: Snapshot,
        format: FileFormat,
        expect: Expect,
    ) {
        let files = Arc::clone(&self.files);
        let inputs = self.inputs.clone();
        let writers = match vyne_core::remote::Name::of(&path) {
            Some(_) => &self.remote_writers,
            None => &self.writers,
        };
        writers.submit(move || {
            let result = guarded(|| {
                let mut bytes = Vec::with_capacity(snapshot.text.len());
                encode(&snapshot.text, format, &mut bytes)
                    .map_err(|error| WriteError::Failed(error.to_string()))?;
                files.write(&path, &bytes, expect)
            })
            .unwrap_or_else(|| {
                let why = "writing it failed unexpectedly".to_owned();
                Err(WriteError::Failed(why))
            });
            let _ = inputs.send(Input::Event(Event::FileWritten { request, result }));
        });
    }

    /// Creates, renames and deletes files in order, on the thread that writes them,
    /// until one cannot be.
    fn operate(&mut self, request: RequestId, operations: Vec<FileOperation>) {
        let files = Arc::clone(&self.files);
        let inputs = self.inputs.clone();
        let there = operations.iter().any(|operation| {
            let path = match operation {
                FileOperation::Create { path, .. } | FileOperation::Delete { path, .. } => path,
                FileOperation::Rename { from, .. } => from,
            };
            vyne_core::remote::Name::of(path).is_some()
        });
        let writers = match there {
            true => &self.remote_writers,
            false => &self.writers,
        };
        writers.submit(move || {
            let mut done = Vec::new();
            let failed = operations.iter().find_map(|operation| {
                let came = guarded(|| files.operate(operation));
                let came = came.unwrap_or_else(|| Err("it failed unexpectedly".to_owned()));
                came.map(|came| done.push(came)).err()
            });
            let _ = inputs.send(Input::Event(Event::FilesOperated {
                request,
                done,
                failed,
            }));
        });
    }

    /// Gives a search's job to its session's thread for it.
    fn search(&mut self, job: SearchJob) {
        let (session, request) = (job.session, job.request);
        let searchers = match self.searchers.entry(session) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(vacant) => match Searchers::new() {
                Ok(searchers) => vacant.insert(searchers),
                Err(error) => {
                    // Said through the queue, since the editor is handling an event.
                    let why = format!("cannot start searching: {error}");
                    let report = SearchReport::Invalid(why);
                    let _ = self.inputs.send(Input::Event(Event::Searched {
                        session,
                        request,
                        report,
                    }));
                    return;
                }
            },
        };
        let pool = if job.is_count() {
            &searchers.counting
        } else {
            &searchers.finding
        };
        let cancel = Cancel::default();
        self.searches.insert(request, cancel.clone());
        let inputs = self.inputs.clone();
        pool.submit(move || {
            // Every job wanted is answered, even one that fails badly.
            let report = guarded(|| job.run(|| cancel.is_cancelled())).unwrap_or_else(|| {
                let why = "searching failed unexpectedly".to_owned();
                Some(SearchReport::Invalid(why))
            });
            if let Some(report) = report {
                let _ = inputs.send(Input::Event(Event::Searched {
                    session,
                    request,
                    report,
                }));
            }
        });
    }

    /// Has a search of a project run on a thread of its own, which hands its matches
    /// back as it finds them.
    fn search_project(&mut self, job: ProjectJob) {
        let id = job.id;
        let inputs = self.inputs.clone();
        if self.project_searchers.is_none() {
            self.project_searchers = Pool::new("project", 2).ok();
        }
        let Some(pool) = &self.project_searchers else {
            let error = Some("cannot start searching".to_owned());
            let report = ProjectReport::Done {
                searched: 0,
                more: false,
                error,
            };
            let _ = inputs.send(Input::Event(Event::ProjectSearched { id, report }));
            return;
        };
        pool.submit(move || {
            let send = |report| {
                let _ = inputs.send(Input::Event(Event::ProjectSearched { id, report }));
            };
            // A search that fails badly still ends, unless it was stopped.
            if guarded(|| job.run(send)).is_none() {
                let error = Some("searching failed unexpectedly".to_owned());
                let report = ProjectReport::Done {
                    searched: 0,
                    more: false,
                    error,
                };
                let _ = inputs.send(Input::Event(Event::ProjectSearched { id, report }));
            }
        });
    }

    /// Asks Git about a buffer's file, off this thread.
    fn read_git(
        &mut self,
        request: RequestId,
        buffer: BufferId,
        path: PathBuf,
        dropped: Arc<AtomicBool>,
    ) {
        let inputs = self.inputs.clone();
        self.askers.submit(move || {
            // Every question is answered, even one that fails badly.
            let wanted = || !dropped.load(Ordering::Relaxed);
            let found = guarded(|| repository::read(&path, &wanted)).flatten();
            // What a stopped asking made of it is not to be kept.
            let found = found.filter(|_| wanted());
            let (file, stamps) = found.unzip();
            let event = Event::GitRead {
                request,
                buffer,
                file,
            };
            let _ = inputs.send(Input::Git(event, stamps.unwrap_or_default()));
        });
    }

    fn compare(&mut self, job: CompareJob) {
        let inputs = self.inputs.clone();
        self.comparers.submit(move || {
            let _ = inputs.send(Input::Event(Event::Compared {
                request: job.request,
                buffer: job.buffer,
                changes: guarded(|| job.run()).flatten(),
            }));
        });
    }

    /// Looks at the watched files of repositories, off this thread.
    fn look_at_git(&mut self) {
        let paths = self.editor.git_watched();
        self.git_look = None;
        if paths.is_empty() {
            self.git_stamps.clear();
            return;
        }
        self.git_look = Some(Instant::now());
        self.git_looking = true;
        let inputs = self.inputs.clone();
        self.readers.submit(move || {
            let found = guarded(|| {
                let stamps = paths.into_iter().map(|path| {
                    let stamp = repository::stamp(&path);
                    (path, stamp)
                });
                stamps.collect()
            });
            let _ = inputs.send(Input::GitLooked(found.unwrap_or_default()));
        });
    }

    /// Tells the editor of the files of repositories that are not as they were.
    fn git_looked(&mut self, found: Vec<(PathBuf, Stamp)>) {
        self.git_looking = false;
        self.git_look = Some(Instant::now() + LOOK);
        let before = std::mem::replace(&mut self.git_stamps, found.into_iter().collect());
        let changed: Vec<PathBuf> = self
            .git_stamps
            .iter()
            .filter(|&(path, stamp)| before.get(path).is_some_and(|was| was != stamp))
            .map(|(path, _)| path.clone())
            .collect();
        for path in changed {
            self.handle(Event::GitChanged { path });
        }
    }

    fn parse(&mut self, job: ParseJob) {
        let inputs = self.inputs.clone();
        self.parsers.submit(move || {
            // Answered even if it fails badly, so that the next is asked for.
            let _ = inputs.send(Input::Event(Event::Parsed {
                request: job.request,
                buffer: job.buffer,
                tree: guarded(|| job.run()).flatten(),
            }));
        });
    }

    /// Makes the recovery copy of a file hold some text, or removes it.
    fn copy(
        &mut self,
        request: RequestId,
        path: PathBuf,
        contents: Option<(Snapshot, FileFormat)>,
    ) {
        let copies = self.copies.clone();
        let inputs = self.inputs.clone();
        self.copiers.submit(move || {
            let result = guarded(|| {
                let Some(copies) = &copies else {
                    return Ok(());
                };
                match contents {
                    Some((snapshot, mut format)) => {
                        // A copy is read back as UTF-8, which holds any text.
                        format.charset = vyne_core::Charset::Utf8;
                        if format.line_ending == vyne_core::LineEnding::Cr {
                            format.line_ending = vyne_core::LineEnding::Lf;
                        }
                        let mut bytes = Vec::with_capacity(snapshot.text.len());
                        encode(&snapshot.text, format, &mut bytes)
                            .map_err(|error| error.to_string())?;
                        copies.keep(&path, &bytes)
                    }
                    None => copies.remove(&path),
                }
                .map_err(|error| error.to_string())
            })
            .unwrap_or_else(|| Err("copying it failed unexpectedly".to_owned()));
            if let Err(error) = &result {
                let path = path.display();
                eprintln!("vyne: cannot keep a recovery copy of {path}: {error}");
            }
            let _ = inputs.send(Input::Event(Event::AutoSaved { request, result }));
        });
    }

    /// Reads the answers an earlier run kept, behind whatever is being written.
    fn load_history(&mut self) {
        let file = self.history.clone();
        let inputs = self.inputs.clone();
        self.copiers.submit(move || {
            let result = guarded(|| match &file {
                Some(file) => history::read(file).map_err(|error| error.to_string()),
                None => Ok(Answered::new()),
            })
            .unwrap_or_else(|| Err("reading it failed unexpectedly".to_owned()));
            let _ = inputs.send(Input::Event(Event::HistoryLoaded { result }));
        });
    }

    fn keep_defaults(&mut self, session: SessionId, defaults: Answered) {
        let Some(file) = self.defaults.clone() else {
            return;
        };
        let inputs = self.inputs.clone();
        self.copiers.submit(move || {
            let result = guarded(|| history::write(&file, &defaults).map_err(|e| e.to_string()))
                .unwrap_or_else(|| Err("writing them failed unexpectedly".to_owned()));
            let event = Event::DefaultsKept { session, result };
            let _ = inputs.send(Input::Event(event));
        });
    }

    fn keep_history(&mut self, answers: Answered) {
        let Some(file) = self.history.clone() else {
            return;
        };
        self.copiers.submit(move || {
            let written = guarded(|| history::write(&file, &answers));
            if let Some(Err(error)) = written {
                eprintln!(
                    "vyne: cannot keep the history in {}: {error}",
                    file.display()
                );
            }
        });
    }

    /// Writes the workspaces to their file, if they are not what it holds.
    fn keep_workspaces(&mut self, forced: bool) {
        let Some(file) = self.workspaces.clone() else {
            return;
        };
        let Some(now) = self.editor.stored_workspaces() else {
            return;
        };
        if now == self.kept && !forced {
            return;
        }
        self.kept.clone_from(&now);
        self.copiers.submit(move || {
            let written = guarded(|| workspaces::write(&file, &now));
            if let Some(Err(error)) = written {
                eprintln!(
                    "vyne: cannot keep the workspaces in {}: {error}",
                    file.display()
                );
            }
        });
    }

    /// Sends each client its view, if it is not what the client has.
    fn show(&mut self) {
        // The lines in sight that font lock procedures have not been asked about.
        let mut wanted = Wanted::new();
        for connection in self.connections.values_mut() {
            let Some(session) = connection.session else {
                continue;
            };
            let session = SessionId(session);
            if let Some(mut now) = view(&self.editor, session, connection.seen, &mut wanted) {
                self.terminals
                    .attach(&mut now, &self.editor, &connection.capabilities);
                // Before the view, which names them.
                connection.surfaces.before(
                    &self.editor,
                    &connection.capabilities,
                    &mut now,
                    &connection.outbox,
                );
                connection.show(now);
            }
        }
        for (name, lines) in wanted {
            self.handle(Event::MatchLines { name, lines });
        }
    }

    fn finish(mut self, inputs: &Receiver<Input>) {
        // Ending the sessions interrupts their scripts and gives up their reads.
        for session in 1..=self.sessions {
            self.handle(Event::SessionEnded {
                session: SessionId(session),
            });
        }
        // Files held back for language servers are written as they are.
        let out = self.languages.release_saves();
        self.language_said(out);
        if self.copies.is_some() || self.history.is_some() {
            self.last_copies(inputs);
        }
        // As the sessions left them.
        self.keep_workspaces(false);
        self.languages.shutdown();
        // Whether copying was given up on, in which case its thread is not waited for.
        let stuck = self.editor.is_writing();
        let Self {
            writers,
            remote_writers,
            copiers,
            connections,
            ..
        } = self;
        // Files being written are finished, so that none is left half done.
        writers.finish();
        remote_writers.finish();
        // So are discards of recovery copies, which nothing reports back on.
        if !stuck {
            copiers.finish();
        }
        for connection in connections.values() {
            connection.gate.close();
            connection.outbox.close(CloseReason::Stopping);
        }
        for connection in connections.values() {
            connection.outbox.wait_until_done(Duration::from_secs(1));
        }
    }
}

impl Core {
    /// Copies whatever is unsaved as the server stops, once the files being written
    /// are written, waiting no longer than [`LAST_COPIES`].
    fn last_copies(&mut self, inputs: &Receiver<Input>) {
        let until = Instant::now() + LAST_COPIES;
        self.handle(Event::AutoSave);
        while self.editor.is_writing() {
            let wait = until.saturating_duration_since(Instant::now());
            match inputs.recv_timeout(wait) {
                Ok(Input::Event(event @ Event::FileWritten { .. })) => {
                    self.handle(event);
                    self.handle(Event::AutoSave);
                }
                Ok(Input::Event(event @ Event::AutoSaved { .. })) => {
                    // A failure is not tried again, or it could go on for ever.
                    let kept = matches!(event, Event::AutoSaved { result: Ok(()), .. });
                    self.handle(event);
                    if kept {
                        self.handle(Event::AutoSave);
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
}

/// What `job` returns, or `None` if it panicked.
fn guarded<T>(job: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).ok()
}

/// The longest Git is given to say what has changed in a directory.
const STATUSES: Duration = Duration::from_secs(10);

/// The longest `.editorconfig` that is read.
const EDITORCONFIG_BYTES: usize = 64 * 1024;

/// The `.editorconfig` files from a file's directory up, to the first that is the
/// root, each with its directory. One that cannot be read says nothing.
fn project_files(
    files: &dyn FileStore,
    path: &std::path::Path,
    cancel: &Cancel,
) -> Vec<(PathBuf, String)> {
    // shortcut: not asked of another machine, where it would be a connection for each
    // directory above the file.
    if vyne_core::remote::Name::of(path).is_some() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for directory in path.ancestors().skip(1) {
        let Ok((_, Some(bytes))) = files.read(&directory.join(".editorconfig"), cancel) else {
            continue;
        };
        if bytes.len() > EDITORCONFIG_BYTES {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let root = vyne_core::editorconfig_root(&text);
        found.push((directory.to_path_buf(), text));
        if root {
            break;
        }
    }
    found
}

fn load(
    files: &dyn FileStore,
    copies: Option<&Copies>,
    path: &std::path::Path,
    cancel: &Cancel,
) -> Result<Loaded, String> {
    let (path, contents) = files.read(path, cancel)?;
    // A copy that cannot be read does not keep the file from being opened.
    let recovery = copies.and_then(|copies| {
        let left = copies.left(&path).map_err(|error| error.to_string());
        let text = left.and_then(|left| {
            left.map(|bytes| decode(&bytes).map(|(text, _)| text))
                .transpose()
                .map_err(|error| error.to_string())
        });
        text.unwrap_or_else(|error| {
            let path = path.display();
            eprintln!("vyne: cannot read the recovery copy of {path}: {error}");
            None
        })
    });
    let project = project_files(files, &path, cancel);
    let asked = vyne_core::editorconfig_format(&project, &path);
    let file = match contents {
        None => None,
        Some(bytes) => {
            let (text, format) =
                vyne_core::decode_as(&bytes, asked).map_err(|error| error.to_string())?;
            Some(LoadedFile {
                text,
                format,
                stamp: vyne_core::FileStamp::of(&bytes),
            })
        }
    };
    let settings = vyne_core::editorconfig(&project, &path).into();
    Ok(Loaded {
        settings,
        new_format: asked.new_file(),
        path,
        file,
        recovery,
    })
}

/// A client's tables of widths, if there are no more of them and they are no longer
/// than such tables can be.
fn advances(fonts: Vec<FontAdvances>) -> Result<Vec<(FaceFont, Vec<u16>)>, String> {
    let whole = |font: &FontAdvances| {
        font.family.len() <= FAMILY_BYTES
            && font.advances.len() == 95
            && font.advances.iter().all(|&width| width <= WIDEST)
    };
    if fonts.len() > FONTS || !fonts.iter().all(whole) {
        return Err(format!(
            "at most {FONTS} fonts are measured, each by 95 widths of at most {WIDEST}"
        ));
    }
    let fonts = fonts.into_iter().map(|font| {
        let of = FaceFont {
            family: font.family,
            bold: font.bold,
            weight: font.weight,
            italic: font.italic,
        };
        (of, font.advances)
    });
    Ok(fonts.collect())
}

/// The most fonts a session's client says the widths of.
const FONTS: usize = 64;
/// The longest family name among them.
const FAMILY_BYTES: usize = 200;
/// The widest a character is said to be, in hundredths of a cell.
const WIDEST: u16 = 1000;

/// The kinds of picture a paste may keep.
const PASTED_IMAGES: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff"];

/// Keeps a pasted image in `directory` (`~/.vyne/pasted`), and says where.
// shortcut: kept before anything takes it and never cleared, so a paste nothing takes leaves
// its file; clear `pasted` of files no goal names once that folder grows.
fn keep_image(
    directory: &std::path::Path,
    bytes: &[u8],
    extension: &str,
) -> Result<String, String> {
    let extension = extension.to_ascii_lowercase();
    if bytes.is_empty() || !PASTED_IMAGES.contains(&extension.as_str()) {
        return Err(format!("not a picture to paste: {extension}"));
    }
    std::fs::create_dir_all(directory).map_err(|why| format!("could not keep the image: {why}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let mut path = directory.join(format!("{stamp}.{extension}"));
    let mut again = 1;
    while path.exists() {
        path = directory.join(format!("{stamp}-{again}.{extension}"));
        again += 1;
    }
    std::fs::write(&path, bytes).map_err(|why| format!("could not keep the image: {why}"))?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use vyne_protocol::{Element, Hello, Node};

    use super::*;

    #[test]
    fn a_pasted_image_is_kept_in_its_folder_under_a_name_of_its_own() {
        let directory = std::env::temp_dir().join(format!("vyne-pasted-{}", std::process::id()));
        let first = keep_image(&directory, &[1, 2, 3], "PNG").unwrap();
        let second = keep_image(&directory, &[4], "png").unwrap();
        assert!(first.ends_with(".png") && first != second);
        assert_eq!(std::fs::read(&first).unwrap(), [1, 2, 3]);
        assert!(keep_image(&directory, &[1], "sh").is_err());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// A message pushed to a client is drawn by no editor: one for a person goes
    /// through `tell`, which leaves two places that push, `reply` and the carry-out
    /// of `Effect::Message`.
    #[test]
    fn nothing_else_pushes_a_message_that_no_editor_draws() {
        let needle = concat!("ServerMessage::", "Message {");
        assert_eq!(include_str!("server.rs").matches(needle).count(), 2);
    }

    /// Nothing makes nodes yet, so the view with them is made here.
    #[test]
    fn a_client_is_sent_what_fits_its_greeting_when_that_changes() {
        let (inputs, _receiver) = mpsc::channel();
        let runtime = Runtime::spawn(|_| {}).unwrap();
        let mut core = Core::new(Options::default(), runtime, inputs).unwrap();
        let outbox = Arc::<Outbox>::default();
        let connection = Connection::new(Arc::clone(&outbox), Arc::default());
        core.take(Input::Connected(1, Box::new(connection)));
        let capabilities = Capabilities {
            versions: BTreeMap::from([("split".to_owned(), 1)]),
            ..Capabilities::default()
        };
        let hello = Request::Hello(Hello {
            version: VERSION,
            attach: Attach::New,
            capabilities: capabilities.clone(),
            pid: None,
            directory: None,
        });
        core.take(Input::Request {
            connection: 1,
            frame: Ok(ClientFrame {
                seq: 1,
                request: hello,
            }),
        });
        assert_eq!(core.connections[&1].capabilities, capabilities);

        let plain = view(&core.editor, SessionId(1), 1, &mut Wanted::new()).unwrap();
        let node = |kind: &str, children| {
            Element::Node(Node {
                kind: kind.to_owned(),
                version: 1,
                attributes: BTreeMap::new(),
                children,
            })
        };
        let with = |panels: &[&str]| {
            let mut children = vec![plain.root.clone()];
            children.extend(panels.iter().map(|kind| node(kind, Vec::new())));
            View {
                root: node("split", children),
                ..plain.clone()
            }
        };
        let connection = core.connections.get_mut(&1).unwrap();
        connection.show(with(&["panel"]));
        let next = || outbox.next().unwrap();
        assert!(matches!(next(), ServerMessage::Welcome { .. }));
        assert_eq!(next(), ServerMessage::View(Box::new(with(&[]))));
        // What differs only in what is left out is not sent again.
        connection.show(with(&["panel", "tree"]));
        connection.show(with(&[]));
        connection.show(with(&["split"]));
        assert_eq!(next(), ServerMessage::View(Box::new(with(&["split"]))));
        outbox.close(CloseReason::Ended);
        assert!(matches!(next(), ServerMessage::Closed { .. }));
        assert!(outbox.next().is_none());
    }
}
