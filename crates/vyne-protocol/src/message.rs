use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The most elements a server sends one inside another, counting the root.
pub const MAX_ELEMENT_DEPTH: usize = 24;

/// The most lists a server sends one inside another in a node's attribute.
pub const MAX_VALUE_DEPTH: usize = 8;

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
    /// Moves the window this many lines down, or up if negative, to start `offset`
    /// into the line it comes to: see [`TextWindow::offset`]. The offset is dropped if
    /// there are not that many lines that way.
    Scroll {
        lines: i64,
        #[serde(default)]
        offset: u16,
    },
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
    /// no other kinds. A kind named only here is drawn at version 1.
    #[serde(default)]
    pub elements: Vec<String>,
    /// The highest version the client can draw of a kind of [`Node`]. Naming a kind
    /// here declares it, whether or not `elements` names it too.
    #[serde(default)]
    pub versions: BTreeMap<String, u32>,
    /// Whether the client draws with themes and settings. Only such a client is sent
    /// [`ServerMessage::Style`].
    #[serde(default)]
    pub style: bool,
}

impl Capabilities {
    /// Whether the client declared that it can draw this version of a kind.
    pub fn draws(&self, kind: &str, version: u32) -> bool {
        match self.versions.get(kind) {
            Some(&highest) => version <= highest,
            None => version <= 1 && self.elements.iter().any(|named| named == kind),
        }
    }
}

/// The themes and settings in force.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    /// The theme chosen for a light appearance, if there is one.
    #[serde(default)]
    pub light: Option<Theme>,
    /// The theme chosen for a dark appearance, if there is one.
    #[serde(default)]
    pub dark: Option<Theme>,
    /// Settings by name, such as `font-size`.
    #[serde(default)]
    pub settings: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    /// Faces by name, such as `selection`.
    #[serde(default)]
    pub faces: BTreeMap<String, Face>,
}

/// How text in one face looks. What is absent is that of the text beneath.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Face {
    /// `0xRRGGBB`.
    #[serde(default)]
    pub foreground: Option<u32>,
    /// `0xRRGGBB`.
    #[serde(default)]
    pub background: Option<u32>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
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
    /// What to draw with, for a client that declared [`Capabilities::style`]: sent
    /// after the welcome and again whenever it changes, each replacing the last.
    Style(Box<Style>),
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
    /// The search the session is making in the focused window, shown below the windows.
    /// While there is one, typed text goes to it. What it finds is in the window's
    /// `highlights`.
    #[serde(default)]
    pub search: Option<Search>,
}

/// An incremental search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    pub query: String,
    pub forward: bool,
    /// Whether the query is a regular expression.
    pub regex: bool,
    /// Whether letters match their other case.
    pub folds: bool,
    /// Whether it has gone past an end of the text and started over.
    pub wrapped: bool,
    /// Whether nothing more was found.
    pub failing: bool,
    /// Whether it is still looking.
    pub pending: bool,
    /// Why the query cannot be searched for, if it cannot.
    pub error: Option<String>,
    /// The number, from one, of the current match among all of them, once known.
    pub number: Option<u64>,
    /// How many matches there are, once they have been counted.
    pub total: Option<u64>,
    /// Whether there are more than `total`.
    pub more: bool,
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
    /// Lines of a buffer, with the cursor and selections. Every client draws these.
    Window(TextWindow),
    /// Any other element.
    Node(Node),
}

impl Element {
    /// The text window with the focus among this element and those inside it: the
    /// first marked so, or if none is, the first.
    pub fn focused_window(&self) -> Option<&TextWindow> {
        self.window_where(&|window| window.focused)
            .or_else(|| self.window_where(&|_| true))
    }

    fn window_where(&self, wanted: &dyn Fn(&TextWindow) -> bool) -> Option<&TextWindow> {
        match self {
            Self::Window(window) => wanted(window).then_some(window),
            Self::Node(node) => node
                .children
                .iter()
                .find_map(|child| child.window_where(wanted)),
        }
    }
}

/// An element whose kind is named, so that kinds can be added without changing the
/// messages. Sent only to a client that declared the kind at this version or a later
/// one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub kind: String,
    /// Which form of the kind this is, counting from 1. It says what the attributes
    /// and children mean.
    pub version: u32,
    #[serde(default)]
    pub attributes: BTreeMap<String, Value>,
    /// The elements inside this one, in order.
    #[serde(default)]
    pub children: Vec<Element>,
}

/// The value of a node's attribute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    Integer(i64),
    Text(String),
    List(Vec<Value>),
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
    /// Whether this is the window with the focus.
    #[serde(default)]
    pub focused: bool,
    /// How far into its first line the window starts, in 65,536ths of that line's
    /// height. When this is not zero, `lines` holds one more line than the window is
    /// high, if there is one. A client that cannot show part of a line ignores it.
    #[serde(default)]
    pub offset: u16,
    /// Stretches of text to show in a face, such as the matches of a search, that
    /// reach into `lines`, in order and not overlapping.
    #[serde(default)]
    pub highlights: Vec<Highlight>,
}

/// A stretch of a buffer to show in a face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Highlight {
    pub start: Position,
    pub end: Position,
    /// The name of a face of the theme.
    pub face: String,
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
