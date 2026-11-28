use serde::{Deserialize, Serialize};

/// A request, numbered by its client so that views can say how far they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientFrame {
    /// Greater than in the frame before it.
    pub seq: u64,
    pub request: Request,
}

/// What a client can ask for. There is no way to name a session, a user or a buffer
/// here: the server knows whose connection a request came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// The first request of a connection, and only that one.
    Hello(Hello),
    /// A key press, written as in Emacs: `a`, `C-x`, `M-<`, `RET`.
    Key { key: String },
    /// Text entered as a whole, by an input method or a paste.
    Text { text: String },
    /// Runs a command by name.
    Command { name: String },
    /// Shows a file. The path must be absolute.
    Open { path: String },
    /// The window shows this many lines of text.
    Resize { rows: u32 },
    /// Moves the window this many lines down, or up if negative.
    Scroll { lines: i64 },
    /// Closes this connection and keeps the session.
    Detach,
    /// Ends the session and the connection.
    End,
    /// Stops the server. Refused while there are unsaved changes, unless forced.
    Shutdown { force: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub version: u32,
    pub attach: Attach,
    #[serde(default)]
    pub capabilities: Capabilities,
}

/// Which session the connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Attach {
    New,
    /// One that exists. A client already connected to it is disconnected.
    Session(u64),
    /// None: for asking the server to stop.
    Control,
}

/// What a client can display beyond what every client must.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Kinds of [`Element`] the client can draw, besides `window`. The server sends
    /// no other kinds.
    #[serde(default)]
    pub elements: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// The answer to a `Hello` that was accepted. `session` is 0 for a control
    /// connection.
    Welcome { version: u32, session: u64 },
    /// What to show now. A later view replaces an earlier one entirely, and a slow
    /// client may be sent only the later one.
    View(Box<View>),
    /// A line for the message area.
    Message { text: String },
    /// A request that could not be carried out. The connection goes on.
    Error { seq: Option<u64>, text: String },
    /// The last message of a connection.
    Closed { reason: CloseReason },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseReason {
    /// The client asked, or a command disconnected it. The session remains.
    Detached,
    /// Another client attached to the session.
    Replaced,
    /// The session is over.
    Ended,
    /// The server is stopping.
    Stopping,
    /// The connection could not be accepted.
    Refused(String),
}

/// What a session's client is to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    /// The `seq` of the last request the server has taken. A request that has to
    /// wait for a command to finish counts as taken.
    pub seen: u64,
    pub root: Element,
    /// The command the session is waiting for, if any.
    pub running: Option<String>,
    /// The keys of a sequence not yet complete.
    pub keys: String,
    /// What the message area below the windows shows, if anything: the latest message,
    /// until the session's next input. It never takes focus.
    pub message: Option<String>,
    /// The file being read to be shown, if one is.
    pub opening: Option<String>,
    /// The question the session is being asked, shown below the windows. While there is
    /// one, input goes to it.
    pub prompt: Option<Prompt>,
}

/// A question and what has been entered in answer, with a page of the candidates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    /// Shown before the input.
    pub label: String,
    pub input: String,
    /// The cursor's place in `input`, in bytes.
    pub cursor: u64,
    /// The candidates from number `first` on of those that match, a page of them.
    pub candidates: Vec<Candidate>,
    /// Counting from zero.
    pub first: u64,
    /// The number of the selected candidate, which is among `candidates`.
    pub selected: Option<u64>,
    /// How many candidates match.
    pub matches: u64,
    /// Whether candidates are still being read.
    pub loading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub text: String,
    /// What to show beside it, possibly nothing.
    pub note: String,
}

/// A part of the interface. Clients draw elements and decide nothing about which
/// there are. New kinds are sent only to clients that declare them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Element {
    /// Lines of a buffer, with the cursor and selections.
    Window(TextWindow),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextWindow {
    /// Identifies the buffer shown.
    pub buffer: u64,
    pub name: String,
    pub modified: bool,
    /// Changes whenever the buffer's text does.
    pub revision: u64,
    /// The number of the first line in `lines`, counting from zero.
    pub first_line: u64,
    /// How many lines the buffer has.
    pub line_count: u64,
    /// The lines the window shows, at most as many as it has room for.
    pub lines: Vec<Line>,
    /// The cursor of the primary selection, which may be outside `lines`.
    pub cursor: Position,
    /// The selections that reach into `lines`, in order. Past a limit, later ones
    /// are left out.
    pub selections: Vec<Selected>,
}

/// A line of text without its line break, or a part of a very long one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// How many bytes of the line come before `text`.
    pub start: u64,
    pub text: String,
    /// Whether the line goes on after `text`.
    pub cut: bool,
}

/// A place in a buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Position {
    /// Counting from zero.
    pub line: u64,
    /// In bytes of UTF-8 from the start of the line.
    pub column: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selected {
    pub anchor: Position,
    /// Where the cursor is.
    pub head: Position,
    pub primary: bool,
}
