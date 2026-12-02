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

/// The version of this protocol. An engine serves only clients of its version.
pub const VERSION: u32 = 1;

/// The longest message accepted, in bytes.
const MAX_LINE: u64 = 64 * 1024;

/// How long a peer has to say something.
const PATIENCE: Duration = Duration::from_secs(5);

/// What a client says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMessage {
    /// The first message.
    Hello { version: u32 },
    /// Asks what the engine is.
    Status,
}

/// What the engine says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    Welcome { version: u32 },
    Refused { reason: String },
    Status(Status),
}

/// What an engine says of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The process the engine runs in.
    pub pid: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the engine said something this client does not know: {0}")]
    Bad(#[from] serde_json::Error),
    #[error("the engine refused: {0}")]
    Refused(String),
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
                        // A client that goes wrong costs only its own thread.
                        let _ = thread::Builder::new()
                            .name("board-client".to_owned())
                            .spawn(move || {
                                let _ = serve(stream);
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

fn serve(mut stream: UnixStream) -> Result<(), Error> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut from = BufReader::new(stream.try_clone()?);
    match receive(&mut from)? {
        ClientMessage::Hello { version } if version == VERSION => {
            send(&mut stream, &ServerMessage::Welcome { version: VERSION })?;
        }
        other => {
            let reason = match other {
                ClientMessage::Hello { version } => {
                    format!("this engine speaks version {VERSION}, not {version}")
                }
                ClientMessage::Status => "say hello first".to_owned(),
            };
            return send(&mut stream, &ServerMessage::Refused { reason });
        }
    }
    loop {
        match receive(&mut from) {
            Ok(ClientMessage::Status) => {
                let status = Status {
                    pid: std::process::id(),
                };
                send(&mut stream, &ServerMessage::Status(status))?;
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
            ServerMessage::Status(_) => Err(Error::Unexpected),
        }
    }

    /// Asks what the engine is.
    pub fn status(&mut self) -> Result<Status, Error> {
        send(&mut self.stream, &ClientMessage::Status)?;
        match receive(&mut self.from)? {
            ServerMessage::Status(status) => Ok(status),
            ServerMessage::Refused { reason } => Err(Error::Refused(reason)),
            ServerMessage::Welcome { .. } => Err(Error::Unexpected),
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
        drop(listening);
        assert!(!path.exists());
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
