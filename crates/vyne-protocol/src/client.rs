//! A client's end of a connection, without any interface: what the command line
//! and tests use.

use std::error::Error;
use std::fmt;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::VERSION;
use crate::frame::{FrameError, decode, read_frame, write_frame};
use crate::message::{
    Attach, Capabilities, ClientFrame, CloseReason, Hello, Request, ServerMessage,
};

/// How long a server has to answer a `Hello`.
const GREETING: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum ClientError {
    Frame(FrameError),
    /// The server would not take the connection.
    Refused(CloseReason),
    /// The connection has closed.
    Closed,
    /// Nothing came in time.
    TimedOut,
    /// The server said something that makes no sense here.
    Unexpected(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(error) => write!(f, "{error}"),
            Self::Refused(CloseReason::Refused(why)) => write!(f, "refused: {why}"),
            Self::Refused(reason) => write!(f, "refused: {reason:?}"),
            Self::Closed => f.write_str("the server closed the connection"),
            Self::TimedOut => f.write_str("the server did not answer in time"),
            Self::Unexpected(what) => write!(f, "unexpected answer: {what}"),
        }
    }
}

impl Error for ClientError {}

impl From<FrameError> for ClientError {
    fn from(error: FrameError) -> Self {
        Self::Frame(error)
    }
}

/// A connection to a server.
pub struct Client {
    sender: Sender,
    receiver: Receiver,
    session: u64,
    accepts: Vec<String>,
}

/// The half of a connection that sends requests. Dropping it closes the connection.
pub struct Sender {
    writer: UnixStream,
    seq: u64,
}

/// The half of a connection that receives what the server says.
pub struct Receiver {
    /// Messages, as a thread of the client's reads them.
    incoming: mpsc::Receiver<Result<ServerMessage, FrameError>>,
}

impl Client {
    /// Greets the server over a stream that is connected to it.
    pub fn greet(
        stream: UnixStream,
        attach: Attach,
        capabilities: Capabilities,
    ) -> Result<Self, ClientError> {
        let writer = stream.try_clone().map_err(FrameError::Io)?;
        let (send, incoming) = mpsc::channel();
        let mut reader = stream;
        thread::Builder::new()
            .name("vyne-client".to_owned())
            .spawn(move || {
                loop {
                    let message = match read_frame(&mut reader) {
                        Ok(Some(bytes)) => decode::<ServerMessage>(&bytes),
                        Ok(None) => return,
                        Err(error) => {
                            let _ = send.send(Err(error));
                            return;
                        }
                    };
                    if send.send(message).is_err() {
                        return;
                    }
                }
            })
            .map_err(FrameError::Io)?;
        let mut client = Self {
            sender: Sender { writer, seq: 0 },
            receiver: Receiver { incoming },
            session: 0,
            accepts: Vec::new(),
        };
        client.send(Request::Hello(Hello {
            version: VERSION,
            attach,
            capabilities,
            pid: Some(std::process::id()),
            directory: std::env::current_dir()
                .ok()
                .and_then(|folder| folder.into_os_string().into_string().ok()),
        }))?;
        match client.receive(GREETING)? {
            ServerMessage::Welcome {
                session, accepts, ..
            } => {
                client.session = session;
                client.accepts = accepts;
                Ok(client)
            }
            ServerMessage::Closed { reason } => Err(ClientError::Refused(reason)),
            other => Err(ClientError::Unexpected(format!("{other:?}"))),
        }
    }

    /// The session this connection is for.
    pub fn session(&self) -> u64 {
        self.session
    }

    /// The requests beyond the first set that the server said it takes, such as `image`.
    pub fn accepts(&self) -> &[String] {
        &self.accepts
    }

    /// Sends a request and returns its number.
    pub fn send(&mut self, request: Request) -> Result<u64, ClientError> {
        self.sender.send(request)
    }

    /// The next message from the server, waiting at most `patience` for it.
    pub fn receive(&mut self, patience: Duration) -> Result<ServerMessage, ClientError> {
        self.receiver.receive(patience)
    }

    /// Parts the two directions, so that one thread can wait for the server while
    /// another sends to it.
    pub fn split(self) -> (Sender, Receiver) {
        (self.sender, self.receiver)
    }
}

impl Sender {
    /// Sends a request and returns its number. The greeting was number 1, and each
    /// request after it has the next.
    pub fn send(&mut self, request: Request) -> Result<u64, ClientError> {
        self.seq += 1;
        let frame = ClientFrame {
            seq: self.seq,
            request,
        };
        write_frame(&mut self.writer, &frame)?;
        Ok(self.seq)
    }
}

impl Receiver {
    /// The next message from the server, waiting at most `patience` for it.
    pub fn receive(&mut self, patience: Duration) -> Result<ServerMessage, ClientError> {
        match self.incoming.recv_timeout(patience) {
            Ok(message) => Ok(message?),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(ClientError::TimedOut),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(ClientError::Closed),
        }
    }
}

impl Drop for Sender {
    /// Closes the connection, which also ends the reading thread.
    fn drop(&mut self) {
        let _ = self.writer.shutdown(Shutdown::Both);
    }
}
