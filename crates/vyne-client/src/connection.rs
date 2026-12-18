//! The connection, run on threads of its own so that the window's thread never waits
//! for the server (plan, section 1.3).

use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use vyne_protocol::{
    Attach, Capabilities, Client, ClientError, FLOAT, Request, SPLIT, ServerMessage, TAB_LINE,
};

/// How long one wait for the server lasts before the next begins.
const WAIT: Duration = Duration::from_secs(60 * 60);

/// What comes in from the server.
#[derive(Debug)]
pub enum Incoming {
    Message(Box<ServerMessage>),
    /// The connection is gone without the server having said why.
    Lost(String),
}

/// What the window declares that it draws: text windows, which every client does,
/// with themes and settings, splits, floating windows and tab lines, and that it
/// reaches a
/// clipboard, which whoever runs the client answers for: see
/// [`Frontend::take_clipboard`](crate::Frontend::take_clipboard).
pub fn capabilities() -> Capabilities {
    Capabilities {
        elements: vec![SPLIT.to_owned(), FLOAT.to_owned(), TAB_LINE.to_owned()],
        style: true,
        clipboard: true,
        // The surfaces plugins make: see `crate::surface`.
        // `image`: a picture is drawn, or described where it cannot be: see `crate::image`.
        versions: std::collections::BTreeMap::from([
            ("surface".to_owned(), 1),
            ("image".to_owned(), 1),
            ("terminal".to_owned(), 1),
        ]),
        ..Capabilities::default()
    }
}

pub struct Connection {
    requests: mpsc::Sender<Request>,
    session: u64,
    /// The requests beyond the first set that the server takes, such as `image`.
    accepts: Vec<String>,
    /// The number of the last request handed over.
    sent: u64,
}

impl Connection {
    /// Greets the server with `capabilities` (the window's are [`capabilities`]), waiting for its answer, then hands everything it says to
    /// `deliver` on a thread of the connection's own, until `deliver` returns false
    /// or the connection ends.
    pub fn open(
        stream: UnixStream,
        attach: Attach,
        capabilities: Capabilities,
        mut deliver: impl FnMut(Incoming) -> bool + Send + 'static,
    ) -> Result<Self, ClientError> {
        let client = Client::greet(stream, attach, capabilities)?;
        let session = client.session();
        let accepts = client.accepts().to_vec();
        let (mut sender, mut receiver) = client.split();
        let spawn_failed = |error| ClientError::Frame(vyne_protocol::FrameError::Io(error));
        thread::Builder::new()
            .name("vyne-receive".to_owned())
            .spawn(move || {
                loop {
                    let incoming = match receiver.receive(WAIT) {
                        Ok(message) => Incoming::Message(Box::new(message)),
                        Err(ClientError::TimedOut) => continue,
                        Err(error) => {
                            deliver(Incoming::Lost(error.to_string()));
                            return;
                        }
                    };
                    let closing = matches!(
                        &incoming,
                        Incoming::Message(message)
                            if matches!(**message, ServerMessage::Closed { .. })
                    );
                    if !deliver(incoming) || closing {
                        return;
                    }
                }
            })
            .map_err(spawn_failed)?;
        let (requests, queued) = mpsc::channel();
        thread::Builder::new()
            .name("vyne-send".to_owned())
            .spawn(move || {
                // A failure to send ends the connection, which the receiving thread
                // reports. Dropping the sender here closes it.
                for request in queued {
                    if sender.send(request).is_err() {
                        return;
                    }
                }
            })
            .map_err(spawn_failed)?;
        Ok(Self {
            requests,
            session,
            accepts,
            // The greeting was the first.
            sent: 1,
        })
    }

    /// The session this connection is for.
    pub fn session(&self) -> u64 {
        self.session
    }

    /// Whether the server takes a request beyond the first set, such as `image`.
    pub fn accepts(&self, request: &str) -> bool {
        self.accepts.iter().any(|name| name == request)
    }

    /// Queues a request, without waiting for it to be sent.
    pub fn send(&mut self, request: Request) {
        // With the connection gone, the receiving thread says so.
        if self.requests.send(request).is_ok() {
            self.sent += 1;
        }
    }

    /// The number of the last request queued, which a view's `seen` reaches once the
    /// server has taken it.
    pub fn sent(&self) -> u64 {
        self.sent
    }
}
