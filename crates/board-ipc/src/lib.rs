//! The socket between `vyne` processes and the board's engine, which runs inside the
//! server process. It is a second socket in the server's own private directory, so the
//! server's lock covers it and no Vyne type comes in here.
//!
//! A connection says hello with the protocol's version, is welcomed or refused, and then
//! asks questions. Messages are one line of JSON each.

use std::fs::{self, Permissions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version of this protocol. An engine serves only clients of its version.
pub const VERSION: u32 = 1;

/// The longest message accepted, in bytes.
const MAX_LINE: u64 = 64 * 1024;

/// How long a peer has to say something.
const PATIENCE: Duration = Duration::from_secs(5);
/// The calls that wait for something to happen, up to a minute, and how long they are given.
pub const LONG_POLLS: [&str; 1] = ["wait_events"];
const LONG_PATIENCE: Duration = Duration::from_secs(75);

/// What a client says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMessage {
    /// The first message.
    Hello { version: u32 },
    /// Asks what the engine is.
    Status,
    /// Calls a tool of the engine: one of the MCP tools, or a command of the board's own
    /// (named `board.`), which MCP does not offer to agents.
    Call { tool: String, args: Value },
}

/// What the engine says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    Welcome {
        version: u32,
    },
    Refused {
        reason: String,
    },
    Status(Status),
    /// What a call returned.
    Reply(Value),
    /// Why a call failed, in words an agent can act on.
    Failed(String),
}

/// What an engine says of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The process the engine runs in.
    pub pid: u32,
    /// Sessions heard from lately: what the tray shows.
    #[serde(default)]
    pub sessions: u32,
    /// Cards that wait for the user.
    #[serde(default)]
    pub needs_you: u32,
    /// Whether syncing is paused.
    #[serde(default)]
    pub paused: bool,
}

/// What answers on an engine's socket. It lives in whoever listens; this crate knows
/// nothing of what it does.
pub trait Engine: Send + Sync {
    /// Runs a tool. The error is a message for whoever called.
    fn call(&self, tool: &str, args: Value) -> Result<Value, String>;

    /// What the engine says of itself.
    fn status(&self) -> Status;
}

/// An engine that has nothing to offer, for a server built without one.
struct Bare;

impl Engine for Bare {
    fn call(&self, tool: &str, _: Value) -> Result<Value, String> {
        Err(format!("this engine has no tool {tool}"))
    }

    fn status(&self) -> Status {
        Status {
            pid: std::process::id(),
            sessions: 0,
            needs_you: 0,
            paused: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the engine said something this client does not know: {0}")]
    Bad(#[from] serde_json::Error),
    #[error("the engine refused: {0}")]
    Refused(String),
    #[error("{0}")]
    Failed(String),
    #[error("the engine answered out of turn")]
    Unexpected,
}

/// Where the engine of the server that listens on `server` listens: beside it, so that
/// the same private directory and the same lock cover both. The name is short, since
/// socket paths of about 100 bytes are refused.
pub fn socket_beside(server: &Path) -> PathBuf {
    server.with_extension("board.sock")
}

/// An engine's socket, listened on. Dropping it stops listening and removes the socket.
pub struct Listening {
    path: PathBuf,
    stopping: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
}

/// Listens on `path`, which is in a directory that only the user can enter and whose
/// lock the caller holds, so that a socket found there belongs to no running engine.
pub fn listen(path: &Path) -> io::Result<Listening> {
    listen_with(path, Arc::new(Bare))
}

/// Like [`listen`], with an engine to answer.
pub fn listen_with(path: &Path, engine: Arc<dyn Engine>) -> io::Result<Listening> {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, Permissions::from_mode(0o600))?;
    let stopping = Arc::new(AtomicBool::new(false));
    let theirs = Arc::clone(&stopping);
    let accepting = thread::Builder::new()
        .name("board-listen".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                if theirs.load(Ordering::Acquire) {
                    return;
                }
                match stream {
                    Ok(stream) => {
                        let engine = Arc::clone(&engine);
                        // A client that goes wrong costs only its own thread.
                        let _ = thread::Builder::new()
                            .name("board-client".to_owned())
                            .spawn(move || {
                                let _ = serve(stream, &*engine);
                            });
                    }
                    // Such as too many open files: give it time to pass.
                    Err(_) => thread::sleep(Duration::from_millis(100)),
                }
            }
        })?;
    Ok(Listening {
        path: path.to_owned(),
        stopping,
        accepting: Some(accepting),
    })
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        // Wakes the thread, which is waiting for someone to connect.
        if UnixStream::connect(&self.path).is_ok()
            && let Some(accepting) = self.accepting.take()
        {
            let _ = accepting.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

fn send<T: Serialize>(stream: &mut UnixStream, message: &T) -> Result<(), Error> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    Ok(())
}

fn receive<T: for<'a> Deserialize<'a>>(from: &mut BufReader<UnixStream>) -> Result<T, Error> {
    let mut line = String::new();
    let read = from.by_ref().take(MAX_LINE).read_line(&mut line)?;
    if read == 0 || !line.ends_with('\n') {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    Ok(serde_json::from_str(&line)?)
}

fn serve(mut stream: UnixStream, engine: &dyn Engine) -> Result<(), Error> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut from = BufReader::new(stream.try_clone()?);
    match receive(&mut from)? {
        ClientMessage::Hello { version } if version == VERSION => {
            send(&mut stream, &ServerMessage::Welcome { version: VERSION })?;
            // A greeted client may be idle for as long as it likes: an agent between
            // calls. Its thread ends when it leaves.
            stream.set_read_timeout(None)?;
        }
        other => {
            let reason = match other {
                ClientMessage::Hello { version } => {
                    format!("this engine speaks version {VERSION}, not {version}")
                }
                ClientMessage::Status | ClientMessage::Call { .. } => "say hello first".to_owned(),
            };
            return send(&mut stream, &ServerMessage::Refused { reason });
        }
    }
    loop {
        match receive(&mut from) {
            Ok(ClientMessage::Status) => {
                send(&mut stream, &ServerMessage::Status(engine.status()))?;
            }
            Ok(ClientMessage::Call { tool, args }) => {
                let said = match engine.call(&tool, args) {
                    Ok(value) => ServerMessage::Reply(value),
                    Err(why) => ServerMessage::Failed(why),
                };
                send(&mut stream, &said)?;
            }
            Ok(ClientMessage::Hello { .. }) => {
                let reason = "already greeted".to_owned();
                return send(&mut stream, &ServerMessage::Refused { reason });
            }
            // The client left.
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}

/// A connection to an engine.
pub struct Client {
    stream: UnixStream,
    from: BufReader<UnixStream>,
}

impl Client {
    /// Connects to the engine listening on `path` and greets it. With no engine there, the
    /// error is an `Io` of the kind `NotFound` or `ConnectionRefused`.
    pub fn connect(path: &Path) -> Result<Self, Error> {
        let mut stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut from = BufReader::new(stream.try_clone()?);
        send(&mut stream, &ClientMessage::Hello { version: VERSION })?;
        match receive(&mut from)? {
            ServerMessage::Welcome { .. } => Ok(Self { stream, from }),
            ServerMessage::Refused { reason } => Err(Error::Refused(reason)),
            _ => Err(Error::Unexpected),
        }
    }

    /// Asks what the engine is.
    pub fn status(&mut self) -> Result<Status, Error> {
        send(&mut self.stream, &ClientMessage::Status)?;
        match receive(&mut self.from)? {
            ServerMessage::Status(status) => Ok(status),
            ServerMessage::Refused { reason } => Err(Error::Refused(reason)),
            _ => Err(Error::Unexpected),
        }
    }

    /// Calls a tool of the engine. The engine's own refusals are [`Error::Failed`].
    pub fn call(&mut self, tool: &str, args: Value) -> Result<Value, Error> {
        let call = ClientMessage::Call {
            tool: tool.to_owned(),
            args,
        };
        // A long poll (a master's `wait_events`) is waited for past the usual patience.
        let long = LONG_POLLS.contains(&tool);
        if long {
            self.stream.set_read_timeout(Some(LONG_PATIENCE))?;
        }
        send(&mut self.stream, &call)?;
        let said = receive(&mut self.from);
        if long {
            self.stream.set_read_timeout(Some(PATIENCE))?;
        }
        match said? {
            ServerMessage::Reply(value) => Ok(value),
            ServerMessage::Failed(why) => Err(Error::Failed(why)),
            ServerMessage::Refused { reason } => Err(Error::Refused(reason)),
            _ => Err(Error::Unexpected),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("board-ipc-{name}-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn a_client_is_welcomed_and_told_what_the_engine_is() {
        let directory = directory("welcome");
        let path = directory.join("b.sock");
        let listening = listen(&path).unwrap();
        let status = Client::connect(&path).unwrap().status().unwrap();
        assert_eq!(status.pid, std::process::id());
        assert_eq!(status.sessions, 0);
        drop(listening);
        assert!(!path.exists());
        fs::remove_dir_all(directory).unwrap();
    }

    struct Echo;

    impl Engine for Echo {
        fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
            match tool {
                "echo" => Ok(args),
                _ => Err(format!("no {tool}")),
            }
        }

        fn status(&self) -> Status {
            Status {
                pid: 1,
                sessions: 2,
                needs_you: 3,
                paused: true,
            }
        }
    }

    #[test]
    fn calls_reach_the_engine_and_its_refusals_come_back_as_failures() {
        let directory = directory("call");
        let path = directory.join("b.sock");
        let _listening = listen_with(&path, Arc::new(Echo)).unwrap();
        let mut client = Client::connect(&path).unwrap();
        let said = client.call("echo", serde_json::json!({"a": 1})).unwrap();
        assert_eq!(said, serde_json::json!({"a": 1}));
        let refused = client.call("nope", Value::Null);
        assert!(matches!(refused, Err(Error::Failed(why)) if why == "no nope"));
        // The connection is still good after a failure.
        assert_eq!(client.status().unwrap().needs_you, 3);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_client_of_another_version_is_refused() {
        let directory = directory("version");
        let path = directory.join("b.sock");
        let _listening = listen(&path).unwrap();
        let mut stream = UnixStream::connect(&path).unwrap();
        let mut from = BufReader::new(stream.try_clone().unwrap());
        send(
            &mut stream,
            &ClientMessage::Hello {
                version: VERSION + 1,
            },
        )
        .unwrap();
        let said: ServerMessage = receive(&mut from).unwrap();
        assert!(matches!(said, ServerMessage::Refused { .. }), "{said:?}");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_socket_left_by_a_dead_engine_is_taken_over() {
        let directory = directory("stale");
        let path = directory.join("b.sock");
        // A socket nobody listens on, as a killed process leaves.
        drop(UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        let _listening = listen(&path).unwrap();
        assert!(Client::connect(&path).is_ok());
        fs::remove_dir_all(directory).unwrap();
    }
}
