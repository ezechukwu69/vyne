//! A server and clients of it for tests, over streams within the process.

// Each test program uses a different part of this.
#![allow(dead_code)]

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use std::{fs, io};

use vyne_protocol::*;
use vyne_server::{Options, Process, Server, Spawn};

/// Generous, so that a slow machine does not fail a test.
pub const LIMIT: Duration = Duration::from_secs(30);

/// A directory of a test's own, removed afterwards.
pub struct Directory(pub PathBuf);

impl Directory {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("vyne-t-{}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        // The temporary directory may itself be reached through a link.
        Self(fs::canonicalize(path).unwrap())
    }

    pub fn file(&self, name: &str, contents: &str) -> String {
        let path = self.0.join(name);
        fs::write(&path, contents).unwrap();
        self.path(name)
    }

    pub fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Starts a server kept from the user's own state: what it remembers, such as the
/// projects its files are in, goes to a directory of this test program's own.
pub fn isolated(mut options: Options) -> io::Result<Server> {
    static STATE: std::sync::Once = std::sync::Once::new();
    STATE.call_once(|| {
        let state = std::env::temp_dir().join(format!("vyne-state-{}", std::process::id()));
        vyne_core::keep_state_in(state);
    });
    // No grammar is fetched for the files tests open.
    let scheme = options.scheme.take().unwrap_or_default();
    options.scheme = Some(format!("(set-setting! 'grammar-fetching #f)\n{scheme}"));
    Server::start(options)
}

pub fn server() -> Server {
    isolated(Options {
        spawn: Arc::new(Silent),
        ..Options::default()
    })
    .unwrap()
}

/// Language servers that say nothing, so that no test runs one of this machine's.
pub struct Silent;

impl Spawn for Silent {
    fn spawn(&self, _command: &[String], _directory: &Path) -> io::Result<Process> {
        let (output, held) = UnixStream::pair()?;
        Ok(Process {
            input: Box::new(io::sink()),
            output: Box::new(output),
            end: Box::new(move |_| drop(held)),
        })
    }
}

pub fn stream(server: &Server) -> UnixStream {
    let (ours, theirs) = UnixStream::pair().unwrap();
    server.connect(theirs).unwrap();
    ours
}

/// A client that keeps the latest of what it was told.
pub struct TestClient {
    pub client: Client,
    pub view: Option<View>,
    /// The latest tree of each surface, by its number.
    pub surfaces: std::collections::BTreeMap<u64, Surface>,
    /// The latest style, sent only to a client that declared it draws with one.
    pub style: Option<Style>,
    /// Messages and errors not yet looked at.
    pub said: Vec<String>,
    pub closed: Option<CloseReason>,
    /// What has been asked of the clipboard and not yet looked at.
    pub clipboard: Vec<ServerMessage>,
    sent: u64,
    /// What came of the last call of the API for outside programs.
    pub answered: Option<(bool, String)>,
}

impl TestClient {
    pub fn attach(server: &Server, attach: Attach) -> Result<Self, ClientError> {
        Self::declaring(server, attach, Capabilities::default())
    }

    /// Attaches, declaring what the client can draw.
    pub fn declaring(
        server: &Server,
        attach: Attach,
        capabilities: Capabilities,
    ) -> Result<Self, ClientError> {
        let client = Client::greet(stream(server), attach, capabilities)?;
        let mut client = Self {
            client,
            view: None,
            surfaces: Default::default(),
            style: None,
            said: Vec::new(),
            closed: None,
            clipboard: Vec::new(),
            // The greeting was the first.
            sent: 1,
            answered: None,
        };
        if attach != Attach::Control {
            client.settle();
        }
        Ok(client)
    }

    pub fn new(server: &Server) -> Self {
        Self::attach(server, Attach::New).unwrap()
    }

    pub fn send(&mut self, request: Request) {
        self.sent = self.client.send(request).unwrap();
    }

    fn receive(&mut self, patience: Duration) -> bool {
        match self.client.receive(patience) {
            Ok(ServerMessage::View(view)) => self.view = Some(*view),
            Ok(ServerMessage::Surface(surface)) => {
                self.surfaces.insert(surface.id, *surface);
            }
            Ok(ServerMessage::Dropped { surface }) => {
                self.surfaces.remove(&surface);
            }
            Ok(ServerMessage::Message { text }) => self.said.push(text),
            Ok(ServerMessage::Style(style)) => self.style = Some(*style),
            Ok(ServerMessage::Error { text, .. }) => self.said.push(format!("error: {text}")),
            Ok(ServerMessage::Closed { reason }) => self.closed = Some(reason),
            Ok(
                asked @ (ServerMessage::SetClipboard { .. } | ServerMessage::ReadClipboard { .. }),
            ) => self.clipboard.push(asked),
            Ok(ServerMessage::Outside { ok, text, .. }) => self.answered = Some((ok, text)),
            Ok(other) => panic!("{other:?}"),
            Err(ClientError::TimedOut) => return false,
            Err(error) => panic!("{error}"),
        }
        true
    }

    /// Takes messages until `done` says so.
    #[track_caller]
    pub fn until(&mut self, done: impl Fn(&Self) -> bool) {
        self.until_within(LIMIT, done);
    }

    /// As `until`, with a limit of its own, for a step known to take long.
    #[track_caller]
    pub fn until_within(&mut self, limit: Duration, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + limit;
        while !done(self) {
            let patience = deadline.saturating_duration_since(Instant::now());
            assert!(
                self.receive(patience),
                "gave up waiting; view {:?}, said {:?}",
                self.view,
                self.said
            );
        }
    }

    /// Waits until the server has taken everything sent, no command is running and
    /// no search is looking.
    #[track_caller]
    pub fn settle(&mut self) {
        let sent = self.sent;
        self.until(|client| {
            let view = client.view.as_ref();
            view.is_some_and(|view| {
                let looking = view.search.as_ref().is_some_and(|search| search.pending);
                view.seen >= sent && view.running.is_none() && !looking
            })
        });
    }

    /// Waits until the server has taken everything sent, whatever is still going on.
    #[track_caller]
    pub fn taken(&mut self) {
        let sent = self.sent;
        self.until(|client| client.view.as_ref().is_some_and(|view| view.seen >= sent));
    }

    /// Waits for a message that contains `text`, and forgets those before it.
    #[track_caller]
    pub fn hear(&mut self, text: &str) {
        self.until(|client| client.said.iter().any(|said| said.contains(text)));
        let at = self
            .said
            .iter()
            .position(|said| said.contains(text))
            .unwrap();
        self.said.drain(..=at);
    }

    #[track_caller]
    pub fn ends(&mut self) -> CloseReason {
        self.until(|client| client.closed.is_some());
        self.closed.clone().unwrap()
    }

    /// Presses a sequence such as `C-x C-s`.
    pub fn press(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            self.send(Request::Key {
                key: key.to_owned(),
            });
        }
    }

    #[track_caller]
    pub fn run(&mut self, keys: &str) {
        self.press(keys);
        self.settle();
    }

    pub fn open(&mut self, path: &str) {
        self.send(Request::Open {
            path: path.to_owned(),
        });
    }

    /// Opens a file and waits until the window shows it.
    #[track_caller]
    pub fn show(&mut self, path: &str) {
        self.open(path);
        let name = path.rsplit('/').next().unwrap().to_owned();
        self.settle();
        self.until(|client| client.window().name == name);
    }

    pub fn window(&self) -> &TextWindow {
        let root = &self.view.as_ref().expect("a view").root;
        root.focused_window().expect("a window")
    }

    /// The lines shown, joined.
    pub fn text(&self) -> String {
        let lines: Vec<&str> = self
            .window()
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect();
        lines.join("\n")
    }
}
