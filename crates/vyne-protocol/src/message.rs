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
/// The same as [`SHARE`] in ten-thousandths, which says a number of lines or columns
/// exactly. A client that reads it goes by it, and of the lines or columns the second
/// child gets, rounds down.
pub const FINE_SHARE: &str = "fine-share";
/// The second child is below the first.
pub const BELOW: &str = "below";
/// The second child is to the right of the first.
pub const RIGHT: &str = "right";
/// What a client that draws [tab lines](TextWindow::tabs) names among the elements it
/// declares.
pub const TAB_LINE: &str = "tab-line";
/// The lines of text a tab line takes the place of.
pub const TAB_ROWS: u32 = 2;
/// The kind of a [`Node`] whose second child, a window, floats over its first. Its
/// attribute [`SHARE`] is the percent of the lines it gets, and [`WIDE_SHARE`] how
/// wide it is.
pub const FLOAT: &str = "float";
/// The attribute of a [`FLOAT`] node with the ten-thousandths of the width, an
/// integer, that the floating window gets. Without it that is four fifths.
pub const WIDE_SHARE: &str = "wide-share";

/// The most lists a server sends one inside another in a node's attribute.
pub const MAX_VALUE_DEPTH: usize = 8;

/// A request, numbered by its client so that views can say how far they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientFrame {
    /// Greater than in the frame before it.
    pub seq: u64,
    pub request: Request,
}

/// How wide the printable ASCII characters of one font are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontAdvances {
    /// The family a face names.
    pub family: String,
    /// As [`Face::bold`], [`Face::weight`] and [`Face::italic`] of the faces over
    /// the text come to.
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub weight: Option<u16>,
    #[serde(default)]
    pub italic: bool,
    /// For the 95 characters from space to `~`, how far each goes at the editor's
    /// size, in hundredths of the editor font's cell. 0 for one not measured.
    pub advances: Vec<u16>,
}

/// What a client can ask for. There is no way to name a session, a user or a buffer
/// here: the server knows whose connection a request came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// The first request of a connection, and only that one.
    Hello(Hello),
    /// A key press, written as in Emacs: `a`, `C-x`, `M-<`, `RET`.
    Key { key: String },
    /// A key typed while the focused terminal's program asks for more than the key says
    /// (see [`TermScreen::keyboard`]): whether Shift was held, and 1 for a press, 2 a
    /// repeat, 3 a release.
    TerminalKey { key: String, shift: bool, event: u8 },
    /// Text entered as a whole, by an input method or a paste.
    Text { text: String },
    /// An image pasted: its bytes, in the format its file extension names (`png`, `jpg`).
    /// Sent only to a server whose welcome `accepts` names `image`.
    Image { bytes: Vec<u8>, extension: String },
    /// Runs a command by name.
    Command { name: String },
    /// Shows a file. The path must be absolute.
    Open { path: String },
    /// The window shows this many lines of text.
    Resize { rows: u32 },
    /// How wide text of other families than the editor's is drawn, replacing what
    /// was said before. Only a client of [`Capabilities::scaled_faces`] says so, and
    /// the server wraps and moves by it.
    Advances { fonts: Vec<FontAdvances> },
    /// The window of this [`TextWindow::id`] has room for this many columns of text,
    /// which lines are wrapped at where that is asked for. Without it none are.
    Columns {
        window: u64,
        columns: u32,
        /// The columns the window takes beside those, for its margin and line
        /// numbers.
        #[serde(default)]
        margin: u32,
    },
    /// The room the windows share is this many columns wide, counted as those of
    /// text are. Without it widths cannot be given in columns.
    Width { columns: u32 },
    /// The user dragged the division before this window, the first of the second of
    /// the two parts it divides, which is now to have `share` percent of their room,
    /// or `fine` ten-thousandths of it if that is said.
    /// The server keeps some for each.
    Divide {
        window: u64,
        share: u8,
        #[serde(default)]
        fine: Option<u16>,
    },
    /// The user dragged an edge of the floating window of this [`TextWindow::id`],
    /// which is to have this many ten-thousandths of the width of the room, or of
    /// its lines, where that is said. The server keeps it within what it allows.
    Float {
        window: u64,
        #[serde(default)]
        width: Option<u16>,
        #[serde(default)]
        height: Option<u16>,
    },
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
    /// Shows the buffer of a tab of the window of this [`TextWindow::id`], or takes
    /// the tab off the line, as a click on it does. Ignored if there is no such tab.
    Tab {
        window: u64,
        buffer: u64,
        #[serde(default)]
        close: bool,
    },
    /// Runs what is offered beside a line of the window of this [`TextWindow::id`],
    /// counting lines from zero, as a click on it does: see [`Note`]. So does a
    /// click on a heading of a diff or on a place that compiling names. The window
    /// takes the focus.
    Lens { window: u64, line: u64 },
    /// Puts the cursor of the window of this [`TextWindow::id`] at a place in its
    /// buffer, as a click in the text does, and gives it the focus. `line` counts
    /// from zero and `column` is in bytes of UTF-8 from the start of the line, as
    /// [`Position`] has them; both are held to the text. Ignored for a window no
    /// longer there, or while a prompt has the keyboard.
    Click {
        window: u64,
        line: u64,
        column: u64,
        /// Whether the place is given a cursor beside those there are, or has the one
        /// on it taken away.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        add: bool,
    },
    /// What the mouse did over the cells of a terminal window after a [`Request::Click`]
    /// in it: drags and the release of the button, and moves with no button held. The
    /// program is told only of what it asked for; otherwise it is ignored.
    Mouse {
        window: u64,
        line: u64,
        column: u64,
        action: MouseAction,
    },
    /// Goes to the workspace of this [`Workspace::id`], as a click on its name does.
    /// A number no workspace has is ignored.
    SwitchWorkspace { workspace: u64 },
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
    /// An event of an element of a surface: see [`Surface`]. Only sent to a server whose
    /// [`ServerMessage::Welcome::accepts`] names `ui`. `event` is a name such as
    /// `activate`, `toggle`, `input`, `scroll`, `expand`, `sort` or `measured`, so that
    /// new ones need no new variant. Ignored for a surface or element that is gone.
    Ui {
        /// The [`TextWindow::id`] it came from.
        window: u64,
        target: UiTarget,
        event: String,
        #[serde(default)]
        value: Option<Value>,
    },
    /// Closes this connection. The session lasts as long as the server does.
    Detach,
    /// Ends the session and the connection.
    End,
    /// Stops the server. Refused while there are unsaved changes, unless forced.
    Shutdown { force: bool },
    /// Asks a connected window process (one that declared
    /// [`Capabilities::open_windows`]) to open a top-level window. A control connection
    /// may send it. Answered with a [`ServerMessage::Message`], or an
    /// [`ServerMessage::Error`] if no window process is connected.
    OpenWindow {
        /// A file to show in it, which must be absolute.
        #[serde(default)]
        path: Option<String>,
        /// A session to attach it to; none is a new one.
        #[serde(default)]
        session: Option<u64>,
        /// What the window shows; the editor if not given.
        #[serde(default)]
        kind: WindowKind,
    },
    /// Asks the editor to show the terminal buffer of this name (an agent's, started with
    /// `agent-terminal`) in the window of one of its sessions, as `agent-terminal-jump`
    /// does. A control connection may send it. Answered with a [`ServerMessage::Message`],
    /// or an [`ServerMessage::Error`] if no editor window is open.
    JumpTerminal { tab: String },
    /// Starts a coding agent in a terminal, as `agent-terminal` does: `program` with `args`
    /// in `directory` (a whole path), in a buffer named after `title`, then shows it. A
    /// control connection may send it (the Board's "start agent"). Answered with a
    /// [`ServerMessage::Message`] naming the buffer, or an [`ServerMessage::Error`].
    AgentTerminal {
        title: String,
        program: String,
        args: Vec<String>,
        directory: String,
        /// The host it runs on over ssh, as `agent-terminal-launch-on!` takes it, with
        /// `directory` a folder there; "" for this machine.
        #[serde(default)]
        host: String,
        /// The Board project (its folder on this machine) an agent on `host` works for: it
        /// is then given the Board's MCP tools there. "" gives it none.
        #[serde(default)]
        board: String,
    },
    /// Asks the editor to open its merge editor on the four files Git's merge tool gives
    /// (`vyne mergetool`), in the window of one of its sessions. The paths must be
    /// absolute. The editor writes "resolved" or "left" in `done` (named `done`, in a
    /// directory only the user can enter) when the user marks the file resolved or leaves
    /// it; the sender waits for that. A control connection may send it. Answered with a
    /// [`ServerMessage::Message`], or an [`ServerMessage::Error`] if no editor window is open.
    MergeTool {
        base: String,
        local: String,
        remote: String,
        merged: String,
        done: String,
        /// For a conflict of a Jujutsu repository (`jj resolve`): its root, the path in
        /// it, and the names of the base, the left and the right side. Empty for Git's.
        #[serde(default)]
        context: Vec<String>,
    },
    /// Asks the editor to open its diff editor on the two trees Jujutsu gives
    /// (`vyne diffedit`, for `jj split -i` and `jj squash -i`), in the window of one of its
    /// sessions. The paths must be absolute directories. The editor writes "applied" or
    /// "cancelled" in `done` (named `done`, in a directory only the user can enter) once
    /// the right tree holds what was chosen, or the choice is given up; the sender waits
    /// for that. `context` is the root of the repository, the verb (`split` or `squash`)
    /// and the change, or empty. A control connection may send it. Answered with a
    /// [`ServerMessage::Message`], or an [`ServerMessage::Error`] if no editor window is open.
    DiffEdit {
        left: String,
        right: String,
        done: String,
        #[serde(default)]
        context: Vec<String>,
    },
    /// Asks the editor for a secret that Git or ssh wants (`vyne askpass`), which the user
    /// types in a prompt that shows dots, in the window of one of its sessions. With
    /// `ticket` 0 it is a new question, `prompt` being the text Git or ssh gave, and the
    /// answer is a [`ServerMessage::Message`] saying `ticket N`. With that number it asks
    /// what became of it: a message `pending`, or `answer ` and the secret, once, or an
    /// [`ServerMessage::Error`] if it was cancelled or is unknown (or no editor window is
    /// open). The secret is never kept: it is handed over by the first of those. A control
    /// connection may send it.
    Askpass { prompt: String, ticket: u64 },
    /// What a program outside the editor asks, on a control connection; answered by
    /// [`ServerMessage::Outside`].
    Outside(crate::Outside),
}

/// What a top-level window is for, in a request to open one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowKind {
    /// The editor, which `path` and `session` are for.
    #[default]
    Editor,
    /// The board's buffers in the editor (M56): a goal when one is named, as
    /// `vyne://board/<project>/<goal>` names it (the project its folder or the folder's name),
    /// else the list of goals. Neither `path` nor `session` apply.
    Board {
        project: Option<String>,
        #[serde(default)]
        goal: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub version: u32,
    pub attach: Attach,
    #[serde(default)]
    pub capabilities: Capabilities,
    /// The client's process number, for the process monitor to list it (M30).
    #[serde(default)]
    pub pid: Option<u32>,
    /// The folder the client was started in, where its session asks for file names
    /// when a buffer and its workspace have none. The server uses it only if it is
    /// a folder on its own machine.
    #[serde(default)]
    pub directory: Option<String>,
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
    /// Whether the client is a process that can open more top-level windows on request.
    /// Only such a client is sent [`ServerMessage::OpenWindow`].
    #[serde(default)]
    pub open_windows: bool,
    /// Whether the client draws a line as tall as its largest scaled face. Only such a
    /// session has its lines fitted to `rows` by their weights.
    #[serde(default)]
    pub scaled_faces: bool,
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub strikethrough: bool,
    /// From 100 to 900, counting instead of `bold`. A client that cannot choose
    /// weights goes by `bold`.
    #[serde(default)]
    pub weight: Option<u16>,
    /// Size relative to the editor's, in hundredths from 100 to 300. A client that
    /// does not declare `scaled_faces` ignores it.
    #[serde(default)]
    pub scale: Option<u16>,
    /// A font family instead of the editor's. A client that does not declare
    /// `scaled_faces` ignores it.
    #[serde(default)]
    pub family: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// The answer to a `Hello` that was accepted. `session` is 0 for a control
    /// connection.
    Welcome {
        version: u32,
        session: u64,
        /// Names of the requests the server takes beyond the first set, such as `ui`,
        /// so that a client sends them only to a server that has them.
        #[serde(default)]
        accepts: Vec<String>,
    },
    /// A surface's tree, for a client that declared `surface` in
    /// [`Capabilities::versions`]. Sent whenever its revision changes and before any
    /// view that names it; a later one of the same id replaces the earlier.
    Surface(Box<Surface>),
    /// The surface of this id is over: forget it.
    Dropped { surface: u64 },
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
    /// What came of the [`Request::Outside`] numbered `seq`: what was asked for, or
    /// why not.
    Outside { seq: u64, ok: bool, text: String },
    /// A command waits to hear what the clipboard holds: answer with
    /// [`Request::Clipboard`] and this number. For a client that declared
    /// [`Capabilities::clipboard`].
    ReadClipboard { id: u64 },
    /// Open another top-level window, for a client that declared
    /// [`Capabilities::open_windows`]: see [`Request::OpenWindow`].
    OpenWindow {
        path: Option<String>,
        session: Option<u64>,
        kind: WindowKind,
    },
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
    /// The workspaces, in order, if there is more than one or the bar of them has
    /// segments.
    #[serde(default)]
    pub workspaces: Vec<Workspace>,
    /// The segments of the bar of workspaces, those of each end in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspace_status: Vec<Segment>,
    /// The keys of the focused window's buffer, with what each does, which a client
    /// shows in the message area when it has nothing else to say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key_row: Vec<KeyAction>,
}

/// A key and what it does, as a row of keys shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyAction {
    /// Written as it is typed, such as `C-c C-c`.
    pub key: String,
    pub label: String,
}

/// A set of windows and buffers kept for a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// What tells it from the others for as long as it lasts.
    pub id: u64,
    pub name: String,
    /// Whether the session's windows are of it.
    #[serde(default)]
    pub current: bool,
}

/// Keys to choose from, each with what it does, listed under headings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    pub title: String,
    /// In order; those of a heading follow one another.
    pub entries: Vec<MenuEntry>,
    /// The entry the arrow keys have chosen, which RET runs: an index of `entries`.
    #[serde(default)]
    pub selected: u64,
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
    /// What the menu says of an entry that destroys something ("asks first"), empty for the
    /// others; a client draws its label in the error colour and this beside it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub danger: String,
    /// Whether it cannot act now, which a client draws muted; `value` is then why.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// A key that can follow those typed of a sequence not yet complete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyHint {
    /// Written as keys are in requests.
    pub key: String,
    /// The command it would run. If more keys would still be wanted, the prefix's
    /// name after a `+`, or none if it has no name.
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
    /// How many bytes at the start of `input` narrow the list to a heading, and are
    /// not matched against candidates.
    #[serde(default)]
    pub narrowed: u64,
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
    /// Stretches of `preview` to show in a face. They may overlap, each to be drawn
    /// over those before it.
    #[serde(default)]
    pub preview_faces: Vec<Stretch>,
}

/// A stretch of a prompt's preview to show in a face, counted in bytes of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub start: u64,
    pub end: u64,
    /// The name of a face of the theme.
    pub face: String,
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
    /// A heading it is listed under, which those next to it may share. Empty
    /// without.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// Stretches of `text` in faces that tell its parts apart: a directory, a line's
    /// number, code. A client draws the letters that match over them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<Stretch>,
}

/// A part of the interface. Clients draw elements and decide nothing about which
/// there are. New kinds are sent only to clients that declare them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// Nearly every element is a window, so boxing it would only add to the work.
#[allow(clippy::large_enum_variant)]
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

/// What the mouse did, in a [`Request::Mouse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseAction {
    /// Moved with the left button held.
    Drag,
    /// The left button let go.
    Release,
    /// Moved with no button held.
    Motion,
}

/// What an event of [`Request::Ui`] is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiTarget {
    /// An element of a surface, by the `id` attribute of its [`Node`].
    Element { surface: u64, element: u64 },
    /// A status, tab or workspace item that has an action, by its name.
    Segment { name: String },
}

/// The most elements a surface's tree holds one inside another, root included.
pub const MAX_SURFACE_DEPTH: usize = 16;

/// A tree of elements made by a plugin, which a window shows in place of text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surface {
    pub id: u64,
    /// Changes whenever the tree does.
    pub revision: u64,
    /// At most [`MAX_SURFACE_DEPTH`] levels deep.
    pub root: Node,
    /// The `id` of the element with the keyboard, if one.
    #[serde(default)]
    pub focus: Option<u64>,
    /// The rows in sight of the models that elements read from.
    #[serde(default)]
    pub pages: Vec<ModelPage>,
}

/// Rows of a model, which a list, tree or table shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPage {
    /// The `id` of the element that shows it.
    pub element: u64,
    /// The number of the first of `rows`, counting from zero among those shown.
    pub first: u64,
    /// How many rows the element has in all.
    pub total: u64,
    /// The row with the cursor, counting as `first` does, if there is one.
    #[serde(default)]
    pub cursor: Option<u64>,
    /// The column a table is sorted by, counting from zero, and whether downward.
    #[serde(default)]
    pub sort: Option<u32>,
    #[serde(default)]
    pub descending: bool,
    pub rows: Vec<ModelRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRow {
    pub key: String,
    /// How many levels in, for a tree.
    #[serde(default)]
    pub depth: u32,
    /// Whether it has children, which a tree marks as closed or open by `open`.
    #[serde(default)]
    pub children: bool,
    #[serde(default)]
    pub open: bool,
    /// A symbol drawn before the cells.
    #[serde(default)]
    pub icon: String,
    /// One for a list or tree, one a column for a table.
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub text: String,
    /// The name of a face of the theme, or empty for the usual.
    #[serde(default)]
    pub face: String,
    /// A cell drawn in several faces: its stretches as text and face, whose text is `text`
    /// joined. Empty for a cell of one face.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<(String, String)>,
}

/// The colour of a terminal cell, packed so that a screen stays shallow on the wire:
/// 0 is the default; `1 << 24 | n` is the palette colour `n`, of which 0 to 15 are the
/// theme's faces `term-black` to `term-bright-white`; `2 << 24 | 0xRRGGBB` is RGB.
pub type TermColour = u32;

/// A stretch of cells of one row of a terminal that are drawn alike, left to right.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermRun {
    pub row: u16,
    pub col: u16,
    pub text: String,
    #[serde(default)]
    pub fg: TermColour,
    #[serde(default)]
    pub bg: TermColour,
    /// Bits: 1 bold, 2 faint, 4 italic, 8 underline, 16 strike, 32 inverse, 64 hidden.
    #[serde(default)]
    pub attrs: u8,
}

/// What a terminal window shows: see `docs/design/terminal.md`. A cell not in a run is
/// blank in the default colours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermScreen {
    pub cols: u16,
    pub rows: u16,
    /// Changes whenever the screen does.
    pub revision: u64,
    pub runs: Vec<TermRun>,
    /// Where the cursor is, if it shows.
    #[serde(default)]
    pub cursor: Option<(u16, u16)>,
    /// 0 block, 1 bar, 2 underline.
    #[serde(default)]
    pub shape: u8,
    /// The title the program set, cleaned.
    #[serde(default)]
    pub title: String,
    /// What the program asked of the mouse: 0 none, 1 clicks, 2 drags, 3 all motion.
    #[serde(default)]
    pub mouse: u8,
    /// How many rows of scrollback there are.
    #[serde(default)]
    pub history: u32,
    /// Why the program is no longer running, once it is not.
    #[serde(default)]
    pub ended: Option<String>,
    /// Whether it ended in failure, which `ended` is drawn in the error face for.
    #[serde(default)]
    pub failed: bool,
    /// How many rows back the view is scrolled; the cursor is not shown then.
    #[serde(default)]
    pub offset: u32,
    /// In copy mode, where the copy cursor and the selection are.
    #[serde(default)]
    pub copy: Option<TermCopy>,
    /// The web addresses in the text on view, to draw underlined.
    #[serde(default)]
    pub links: Vec<TermLink>,
    /// The Kitty keyboard protocol's flags the program has in force.
    #[serde(default)]
    pub keyboard: u8,
}

/// Copy mode, counted in cells from the top left of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermCopy {
    /// The copy cursor as (column, row), which `TermScreen::cursor` is too while this is set.
    pub cursor: (u16, u16),
    /// The other end of the selection, as (column, row); the row is above or below the
    /// view where the selection reaches out of it.
    #[serde(default)]
    pub mark: Option<(u16, i32)>,
    /// Whether the selection is of whole rows.
    #[serde(default)]
    pub lines: bool,
}

/// A web address in the text of a terminal, where it stands in cells.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermLink {
    pub row: u16,
    pub col: u16,
    pub len: u16,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextWindow {
    /// The screen of the terminal this window shows in place of lines of text, for a
    /// client that declared `terminal` in [`Capabilities::versions`]. `lines` is then
    /// a line saying so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<Box<TermScreen>>,
    /// The surface this window shows in place of lines of text, if it shows one: see
    /// [`ServerMessage::Surface`]. `lines` is then a line saying so for a client that
    /// cannot draw surfaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<u64>,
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
    /// How many selections there are in all, shown or not. Zero from a server that
    /// does not say.
    #[serde(default)]
    pub selected: u64,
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
    /// Symbols to show beside lines, at most one a line, in the order of the lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signs: Vec<Sign>,
    /// The lines that differ from the file's last commit, at most one a line, in the
    /// order of the lines: a client marks them between the numbers and the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<LineChange>,
    /// Text to write among the lines which is no part of the buffer, in the order of
    /// the lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    /// Stretches of lines to draw as other text, or as none, in the order of the
    /// lines. A client that draws them maps places in them to their ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conceals: Vec<Conceal>,
    /// A few rows a client draws over the text at the cursor, if there are any to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub popup: Option<Popup>,
    /// Settings that differ in this window from those of the [`Style`], by name. A
    /// client draws the window by these where it knows them.
    #[serde(default)]
    pub settings: BTreeMap<String, Value>,
    /// The parts of the window's status line, those of each end in order. A client
    /// draws its own line from the rest of this where there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status: Vec<Segment>,
    /// The window's tab line, which only a client that declares [`TAB_LINE`] is sent.
    /// Where there is one it takes [`TAB_ROWS`] lines above the text, which `rows`
    /// does not count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<Tab>,
    /// The segments of that tab line, those of each end in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tab_status: Vec<Segment>,
}

/// A symbol shown beside a line, such as for what a language server finds in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sign {
    pub line: u64,
    pub text: String,
    pub face: String,
}

/// How a line differs from the file's last commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineChange {
    pub line: u64,
    /// `added`, `changed`, `removed` for lines gone from before this one, or
    /// `removed-after` for lines gone from the end, after this one.
    pub kind: String,
    pub face: String,
}

/// Text about a line that a client writes there, such as what a language server says
/// of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub line: u64,
    pub text: String,
    pub face: String,
    /// Whether it takes a row of its own, after the line's rows and any such before
    /// it. Otherwise it follows the text of the line's last row.
    #[serde(default)]
    pub below: bool,
    /// Whether it is a row of its own before the line's rows, which a click runs a
    /// command of, as a code lens does. A client that does not lay such a row out writes
    /// it after the line's text.
    #[serde(default)]
    pub above: bool,
    /// Whether a click on it runs a command, as a click on a code lens does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clickable: bool,
    /// Where a client that can write within a line writes it instead, and in what
    /// words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<Within>,
}

/// A stretch of one line drawn as other text, which may be none, as Markdown's marks are
/// where it is drawn as it reads. Which lines have them is up to the server: it leaves
/// out those that hold a cursor or part of a selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conceal {
    pub line: u64,
    /// In bytes from the start of the line.
    pub start: u64,
    pub end: u64,
    /// What is drawn in its place.
    pub text: String,
    /// The face of that text, if it has one of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
}

/// A note's place in its line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Within {
    /// In bytes from the start of the line: the note goes before what is there.
    pub column: u64,
    pub text: String,
}

/// Rows drawn over a window's text, beside its primary cursor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Popup {
    pub rows: Vec<PopupRow>,
    /// Whether it goes above the cursor's row where there is room, and not below.
    #[serde(default)]
    pub above: bool,
    /// How many characters before the cursor its text begins.
    #[serde(default)]
    pub back: u64,
    /// The row that is chosen, counting from zero, if one is.
    #[serde(default)]
    pub selected: Option<u64>,
    /// A surface to draw in the popup's place, which holds no rows then: the `id` of a
    /// [`Surface`] the server sent. It never takes the keyboard.
    #[serde(default)]
    pub surface: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PopupRow {
    pub text: String,
    /// The bytes of the text that stand out, from the first up to the second.
    #[serde(default)]
    pub mark: Option<(u64, u64)>,
    /// What is said beside it, quietly.
    #[serde(default)]
    pub detail: String,
    /// Whether the text itself is to be quiet.
    #[serde(default)]
    pub quiet: bool,
    /// The faces of stretches of the text, in bytes, a later one over an earlier.
    #[serde(default)]
    pub faces: Vec<Stretch>,
    /// A symbol drawn before the text, in a column that rows share, and its face.
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub icon_face: String,
}

/// A tab of a window's tab line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// Identifies the buffer, as [`TextWindow::buffer`] does.
    pub buffer: u64,
    pub label: String,
    #[serde(default)]
    pub modified: bool,
    /// Whether the next preview takes its place.
    #[serde(default)]
    pub preview: bool,
    /// Whether the window shows it.
    #[serde(default)]
    pub active: bool,
}

/// A part of a status line, a tab line or the bar of workspaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub name: String,
    /// What it reads. Empty for `buffer`, `position` and `modes`, which a client
    /// writes from the window unless there is text here.
    pub text: String,
    /// The text cut where its face changes: its stretches as text and face, which is
    /// empty for the segment's own. Empty if all of it is in that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<(String, String)>,
    /// Whether it stands at the right end of the line.
    #[serde(default)]
    pub right: bool,
    /// The higher, the sooner it is shortened or left out where room is short.
    pub priority: u8,
    /// Whether it can be clicked, or chosen from the keyboard with `status-items`.
    #[serde(default)]
    pub action: bool,
    /// What it is called to a reader who cannot see it; empty if it has no action.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// A stretch of a buffer to show in a face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Highlight {
    pub start: Position,
    pub end: Position,
    /// The name of a face of the theme.
    pub face: String,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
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
    /// How many lines after this one are folded away: the next row is of the line
    /// that follows them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub folded: u64,
    /// For a further row of a wrapped line: how many columns of blanks it starts with,
    /// which are no part of its text. Its tab stops count from there.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub indent: u64,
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
