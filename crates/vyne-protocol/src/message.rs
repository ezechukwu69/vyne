use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The most elements a server sends one inside another, counting the root.
pub const MAX_ELEMENT_DEPTH: usize = 24;

/// The kind of a [`Node`] that divides its room equally between two children, windows
/// or further such nodes. Its attribute [`DIVIDE`] says how.
pub const SPLIT: &str = "split";
/// The attribute of a [`SPLIT`] node that is [`BELOW`] or [`RIGHT`].
pub const DIVIDE: &str = "divide";
/// The attribute of a [`SPLIT`] node with the percent of the room, an integer, that
/// the second child gets. Without it the two are equal.
pub const SHARE: &str = "share";
/// The second child is below the first.
pub const BELOW: &str = "below";
/// The second child is to the right of the first.
pub const RIGHT: &str = "right";
/// The kind of a [`Node`] whose second child, a window, floats over its first. Its
/// attribute [`SHARE`] is the percent of the lines it gets.
pub const FLOAT: &str = "float";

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
    /// The window of this [`TextWindow::id`] has room for this many columns of text,
    /// which lines are wrapped at where that is asked for. Without it none are.
    Columns { window: u64, columns: u32 },
    /// Moves the window this many lines down, or up if negative, to start `offset`
    /// into the line it comes to: see [`TextWindow::offset`]. The offset is dropped if
    /// there are not that many lines that way.
    Scroll {
        lines: i64,
        #[serde(default)]
        offset: u16,
        /// The [`TextWindow::id`] of the window to move, or without one the window
        /// with the focus.
        #[serde(default)]
        window: Option<u64>,
    },
    /// Gives the window of this [`TextWindow::id`] the focus, as a click in it does.
    /// A number no window has is ignored.
    Focus { window: u64 },
    /// Chooses the prompt's candidate at this place among those that match, as a
    /// click on it does: see [`Prompt::first`]. The text is the candidate's, so that
    /// one which has since moved is still the one chosen. Ignored if there is no
    /// prompt, or nothing in it reads so.
    Choose { number: u64, text: String },
    /// What the client found on its clipboard, in answer to
    /// [`ServerMessage::ReadClipboard`] of this number, or nothing if it could not read
    /// it.
    Clipboard {
        id: u64,
        #[serde(default)]
        text: Option<String>,
    },
    /// Closes this connection. The session lasts as long as the server does.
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
    /// Whether the client reaches a clipboard. Only such a client is sent
    /// [`ServerMessage::SetClipboard`] and [`ServerMessage::ReadClipboard`].
    #[serde(default)]
    pub clipboard: bool,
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
    /// From 100 to 900, counting instead of `bold`. A client that cannot choose
    /// weights goes by `bold`.
    #[serde(default)]
    pub weight: Option<u16>,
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
    /// Text to put on the clipboard, for a client that declared
    /// [`Capabilities::clipboard`].
    SetClipboard { text: String },
    /// A command waits to hear what the clipboard holds: answer with
    /// [`Request::Clipboard`] and this number. For a client that declared
    /// [`Capabilities::clipboard`].
    ReadClipboard { id: u64 },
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
    /// While `keys` holds the start of a sequence, what can follow it.
    #[serde(default)]
    pub hints: Vec<KeyHint>,
    /// The menu the session is shown, below the windows. While there is one, keys
    /// choose from it.
    #[serde(default)]
    pub menu: Option<Menu>,
    /// What there is to say of the function whose call is being typed at the cursor,
    /// to show in the message area when it has nothing else to say.
    #[serde(default)]
    pub documentation: Option<String>,
}

/// Keys to choose from, each with what it does, listed under headings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    pub title: String,
    /// In order; those of a heading follow one another.
    pub entries: Vec<MenuEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuEntry {
    pub group: String,
    /// Written as keys are in requests, separated by spaces.
    pub keys: String,
    pub description: String,
    /// What it stands for or holds, possibly nothing.
    pub value: String,
    /// Whether it is set, such as a switch that is on.
    pub active: bool,
}

/// A key that can follow those typed of a sequence not yet complete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyHint {
    /// Written as keys are in requests.
    pub key: String,
    /// The command it would run, or none if more keys would still be wanted.
    pub command: Option<String>,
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
    /// More about the selected candidate, in lines, to show beside the list. Empty
    /// without.
    #[serde(default)]
    pub preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub text: String,
    /// What to show beside it, possibly nothing.
    pub note: String,
    /// What sort of thing it is, such as `command`, `file`, `directory` or
    /// `buffer`, for a client to mark it with. Empty if that is not said.
    #[serde(default)]
    pub kind: String,
    /// The keys that do what choosing it does, if any. Empty without.
    #[serde(default)]
    pub key: String,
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
    /// Tells this window from the session's others, for as long as it is open.
    #[serde(default)]
    pub id: u64,
    /// How many lines of text the window has room for, which the lines of
    /// [`Request::Resize`] are shared into. Zero from a server that has one window.
    #[serde(default)]
    pub rows: u32,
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
    /// What the buffer's modes are called: the major one first, if it has one, then
    /// the minor ones.
    #[serde(default)]
    pub modes: Vec<String>,
    /// Stretches of text to show in a face as the rules of font lock say. They may
    /// overlap, each to be drawn over those before it, and under the selections and
    /// `highlights`.
    #[serde(default)]
    pub font_lock: Vec<Highlight>,
    /// Settings that differ in this window from those of the [`Style`], by name. A
    /// client draws the window by these where it knows them.
    #[serde(default)]
    pub settings: BTreeMap<String, Value>,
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
    /// Whether this is a further row of the line before, in a window that wraps its
    /// lines. In the first line of a window, of a line that begins above it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continues: bool,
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
