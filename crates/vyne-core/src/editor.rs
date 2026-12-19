//! The editor's state and the one way to change it: [`Editor::handle`].
//!
//! Handling an event does no IO, starts nothing and reads no clock. Work that needs
//! the outside world is returned as an [`Effect`], and its outcome comes back as
//! another event. The same events therefore always give the same state.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use vyne_syntax::Tree;

use crate::ansi::Printed;
use crate::argument::{ARGUMENT_KEYS, Argument};
use crate::buffer::{
    Applied, ApplyError, Buffer, Limits, Origin, Snapshot, Transaction, Version, ViewId,
};
use crate::change::{Assoc, ChangeSet, Edit};
use crate::command::{Command, CommandError, RegisterError, Registry, Run};
use crate::commands::{self, Revert};
use crate::compare::Change;
use crate::file::{DirEntry, Expect, FileStamp, Found, Loaded, WriteError};
use crate::fontlock::{LockChange, Locks};
use crate::format::{FileFormat, LineEnding};
use crate::git::{CompareJob, GIT_SETTING, GitFile};
use crate::hints::{HINT_SETTING, Hint, Hints, REACH};
use crate::history::{Author, HELD};
use crate::key::{Key, KeyCode};
use crate::keymap::{BindError, Keymap, Lookup};
use crate::kill::{Join, KillRing};
use crate::language::{
    Answer, CompletionItem, Diagnostic, DocumentJob, FileOperation, Forward, InlayHint,
    LANGUAGE_SERVERS_SETTING, LanguageServer, Languages, Lens, Location, Operated, ProjectSymbol,
    ServerEdit, ServerSetting, SignatureHelp, Token, Unopened,
};
use crate::local::{
    AUTO_PAIRS_SETTING, INLAY_HINTS_SETTING, SCROLL_MARGIN_SETTING, SELF_INSERT_SETTING,
    SMART_INDENT_SETTING,
};
use crate::local::{LocalChange, Locals};
use crate::markdown;
use crate::modes::{
    BEFORE_SAVE_HOOK, BUFFER_SWITCHED_HOOK, BufferModes, DIAGNOSTICS_CHANGED_HOOK, DueHook,
    FILE_OPENED_HOOK, FILE_SAVED_HOOK, INPUT_MODES, ModeChange, Modes, SESSION_STARTED_HOOK,
    exit_hook, mode_hook,
};
use crate::project_search::{ProjectJob, ProjectReport};
use crate::prompt::{
    CANDIDATES, Candidate, Candidates, Choice, HISTORY_ORDER_SETTING, Listing, MATCHING_SETTING,
    MINIBUFFER, Marks, MatchStyle, Prompt, PromptRequest, Source, Usual,
};
use crate::script::{
    Action, Binding, Definition, KeyLog, Leave, Menu, Offered, Previous, ScriptCall, ScriptOutcome,
    Ticket,
};
use crate::search::{SEARCH_KEYS, Search, SearchJob, SearchOp, SearchReport};
use crate::selection::{Selection, SelectionRange};
use crate::status::{Said, Segment, SegmentChange};
use crate::style::{Setting, Style, StyleChange};
use crate::syntax::{GRAMMAR_SETTING, ParseJob, Parsing};
use crate::text::Text;
use crate::wrap::{
    FaceFont, Hidden, Rows, Span, Spans, TAB_WIDTH, TAB_WIDTH_SETTING, WRAP_KEEPS_INDENT_SETTING,
    WRAP_SETTING, Widths, weight_of,
};

/// Closing buffers, and saving one a command was not run in.
mod answers;
mod beside;
mod buffers;
mod clipboard;
mod completion;
mod debug;
pub use debug::{Breakpoint, DebugAction, DebugHeard, DebugJob, DebugSession, DebugView, Reach};
mod display;
mod folds;
mod found;
mod git;
pub(crate) use found::ProjectSearch;
mod hover;
mod inline;
mod names;
mod on_type;
mod outside;
mod popups;
mod processes;
mod projects;
mod questions;
mod recent;
mod repeat;
mod revert;
mod rewrite;
mod signature;
mod surfaces;
mod tabs;
mod tools;
pub use tabs::{TAB_LINE_SETTING, TAB_ROWS, Tab, TabAction, tab_labels};
mod visit;
mod windows;
mod workspaces;

pub use processes::{
    CopyStep, OUTPUT_BYTES, ProcessEnd, ProcessJob, Program, SIGNALS, TERMINAL_ESCAPE,
    TERMINAL_SIZE, TerminalJob,
};

pub use clipboard::{CLIPBOARD_BYTES, CLIPBOARD_SETTING};

pub use answers::{Answered, SAVE_HISTORY_SETTING};
use completion::SNIPPET_KEYS;
pub use completion::{COMPLETION_KEYS, Completions};
pub(crate) use completion::{Chosen, CompletionOp, Snippet};
pub use display::{
    BufferMatch, Placement, Rule, RuleChange, Rules, SEMANTIC_SETTING, Size, syntax_faces,
    token_face,
};
use display::{Showing, Spot};
pub use popups::PopupPlace;
pub use windows::{
    Divide, Edge, Layout, WHOLE, WINDOWS, WindowAction, WindowId, WindowState, percent_of,
};
pub use workspaces::{
    FIRST_WORKSPACE, Pane, SAVE_WORKSPACES_SETTING, SESSION_RESTORE_SETTING, Shown,
    StoredWorkspace, WORKSPACES, Windows, Workspace, WorkspaceAction, WorkspaceId, WorkspaceState,
};

/// One client's connection to the editor, which may outlive any one link to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BufferId(pub u64);

/// Matches a file effect with the event that reports its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestId(pub u64);

/// The most of a session's typed keys kept for a script to replay.
const KEPT_KEYS: usize = 2048;

/// The most keys a buffer's key row holds.
const KEY_ROW: usize = 24;

/// The most keys scripts may feed a session between two the user types.
const FED_KEYS: usize = 10_000;

/// The command that typing runs.
pub const SELF_INSERT: &str = "self-insert-command";

/// The command that opening a directory runs.
pub const FIND_DIRECTORY: &str = "find-directory";

/// How many insertions by typing one undo reverses at most, as in Emacs.
const TYPING_GROUP: usize = 20;

/// How many lines a window shows until its client says.
const DEFAULT_ROWS: usize = 24;
/// The most a client can say a window shows.
const MAX_ROWS: usize = 1000;

/// The most columns a window is taken to have.
const MAX_COLUMNS: usize = 10_000;

/// The buffer that keeps what the message area has said.
pub const MESSAGES: &str = "*messages*";
/// The buffer of what language servers log.
const SERVER_LOG: &str = "*language-server-log*";
/// How many lines of it are kept.
pub const MESSAGE_LINES: usize = 1000;
/// The longest message, in bytes. A longer one is cut.
pub const MESSAGE_BYTES: usize = 16 * 1024;
/// What a call to run hooks is called.
const RUN_HOOKS: &str = "run-hooks";

/// The most runs of hooks with nothing from the user between them, after which they
/// are taken to be setting one another off for ever.
const HOOK_CHAIN: u8 = 16;
/// What chooses the selected candidate of a prompt.
const MINIBUFFER_ACCEPT: &str = "minibuffer-accept";
/// The command a click on a code lens runs, told the line.
const RUN_LENS: &str = "run-code-lens";
/// The links of a text the editor writes, the target and command of each, and its faces.
type TextMarks = (Vec<Range<usize>>, Vec<(String, String)>, markdown::Faces);

/// The command run after a click in a read-only buffer, which opens a link it is on.
const CLICK_LINK: &str = "open-link-clicked";

/// Something that happened.
#[derive(Clone, Debug)]
pub enum Event {
    /// What a debug adapter said, or what became of it.
    Debug {
        debug: u64,
        heard: DebugHeard,
    },
    /// A new session for the person `user`, whose number is theirs for good.
    SessionStarted {
        session: SessionId,
        user: u64,
    },
    /// The session is over. A client that only lost its link keeps its session.
    SessionEnded {
        session: SessionId,
    },
    Key {
        session: SessionId,
        key: Key,
    },
    /// A key with what a terminal's program may have asked to be told of it. A press or
    /// a repeat is a [`Event::Key`] in every other way; a release only reaches a terminal.
    TerminalKey {
        session: SessionId,
        key: Key,
        press: crate::terminal::KeyPress,
    },
    /// Text entered as a whole, by an input method or a paste.
    Text {
        session: SessionId,
        text: String,
    },
    /// An image pasted, kept at this absolute path.
    Image {
        session: SessionId,
        path: String,
    },
    /// Runs a command by name.
    Invoke {
        session: SessionId,
        command: String,
    },
    /// Shows a file in the session's window. The path must be absolute.
    OpenFile {
        session: SessionId,
        path: PathBuf,
    },
    /// The outcome of [`Effect::ReadFile`].
    FileRead {
        request: RequestId,
        result: Result<Loaded, String>,
    },
    /// The outcome of [`Effect::WriteFile`]: the stamp of what is now in the file.
    FileWritten {
        request: RequestId,
        result: Result<FileStamp, WriteError>,
    },
    /// What [`Effect::ReadFile`] asked for is a directory, under this, its one name.
    DirectoryFound {
        request: RequestId,
        path: PathBuf,
    },
    /// The outcome of [`Effect::FindFile`].
    FileFound {
        request: RequestId,
        result: Result<Found, String>,
    },
    /// The places that a code lens run for a session names, to be shown to it.
    ServerPlaces {
        session: SessionId,
        places: Vec<Location>,
    },
    /// The outcome of [`Effect::OperateFiles`]: what came of those done, in order,
    /// and why the next could not be.
    FilesOperated {
        request: RequestId,
        done: Vec<Operated>,
        failed: Option<String>,
    },
    /// What language servers would have changed before a file is written, for
    /// [`DocumentJob::Saving`], if any of them would change something.
    ServerSaving {
        request: RequestId,
        edit: Option<ServerEdit>,
    },
    /// What a language server would lay out differently after a
    /// [`DocumentJob::TypedFormat`].
    TypedFormat {
        session: SessionId,
        edit: ServerEdit,
    },
    /// What a language server found for a [`DocumentJob::Search`].
    ProjectSymbols {
        request: RequestId,
        symbols: Vec<ProjectSymbol>,
    },
    /// What Git says has changed since the last commit of the paths of a directory,
    /// as [`Effect::MarkDirectory`] asked: by path from there, one ending in `/`
    /// standing for all under it.
    DirectoryMarked {
        request: RequestId,
        changed: BTreeMap<String, String>,
    },
    /// The outcome of [`Effect::ListDirectory`].
    DirectoryListed {
        request: RequestId,
        result: Result<Vec<DirEntry>, String>,
    },
    /// What a language server offers for [`DocumentJob::Complete`]: its candidates
    /// and whether it has more to say, or nothing if it was not asked.
    ServerCompletions {
        request: RequestId,
        answer: Option<(Vec<CompletionItem>, bool)>,
    },
    /// What a language server says of a candidate, for [`DocumentJob::Explain`].
    ServerExplained {
        request: RequestId,
        /// As Markdown.
        documentation: String,
        /// Further changes it makes, in text before the word, such as an import.
        also: Vec<(Range<usize>, String)>,
    },
    /// The outcome of [`Effect::Complete`], and of [`Effect::CompleteWord`].
    Completed {
        request: RequestId,
        result: Result<Vec<Candidate>, String>,
    },
    /// Time to keep copies of what is not saved. The core reads no clock, so whoever
    /// runs it says when.
    AutoSave,
    /// Nothing has come from any user for a while. As with `AutoSave`, whoever runs
    /// the core says when.
    Paused,
    /// A directory of [`Editor::watched`] is not as it was.
    DirectoryChanged {
        path: PathBuf,
    },
    /// The outcome of [`Effect::LoadHistory`].
    HistoryLoaded {
        result: Result<Answered, String>,
    },
    /// The defaults of menus that an earlier run kept.
    DefaultsLoaded {
        result: Result<Answered, String>,
    },
    /// The outcome of [`Effect::KeepDefaults`].
    DefaultsKept {
        session: SessionId,
        result: Result<(), String>,
    },
    /// The outcome of [`Effect::AutoSave`].
    AutoSaved {
        request: RequestId,
        result: Result<(), String>,
    },
    /// The session's window shows this many lines of text.
    Viewport {
        session: SessionId,
        rows: usize,
    },
    /// One of a session's windows has room for this many columns of text.
    Columns {
        session: SessionId,
        window: WindowId,
        columns: usize,
        /// The columns it takes beside those, for its margin and line numbers.
        margin: usize,
    },
    /// The room a session's windows share is this many columns wide, counted as
    /// those of text are.
    Width {
        session: SessionId,
        columns: usize,
    },
    /// Shows the text this many lines further down, or up if negative, leaving the
    /// cursor where it is.
    Scroll {
        session: SessionId,
        /// The window to move, or without one the window with the focus.
        window: Option<WindowId>,
        lines: i64,
        /// How far into the line the window comes to it is to start. It is dropped
        /// if there are not that many lines that way.
        offset: u16,
    },
    /// The user moved the division before a window, as by dragging it: what is after
    /// it is to have `share` of the room the two parts have, of [`WHOLE`]. A window
    /// with no division before it is ignored.
    Divide {
        session: SessionId,
        /// The first window of the second of the two parts.
        window: WindowId,
        share: u16,
    },
    /// The user dragged an edge of the floating popup, which is to have `width` and
    /// `height` of the room, of [`WHOLE`], where they are said.
    Float {
        session: SessionId,
        window: WindowId,
        width: Option<u16>,
        height: Option<u16>,
    },
    /// The user chose a window, as with a pointer. A number no window of the
    /// session has is ignored.
    Focus {
        session: SessionId,
        window: WindowId,
    },
    /// The user chose a candidate of the session's prompt, as with a pointer: the one
    /// at this place among those matching, which reads as `text`. Ignored if there
    /// is no prompt or nothing in it reads so.
    Choose {
        session: SessionId,
        number: usize,
        text: String,
    },
    /// A user clicked a window's tab for a buffer, to show it or to take it off.
    Tab {
        session: SessionId,
        window: WindowId,
        buffer: BufferId,
        close: bool,
    },
    /// A user asked to go to a workspace, as by clicking it in a bar of them.
    SwitchWorkspace {
        session: SessionId,
        workspace: WorkspaceId,
    },
    /// Language servers a script has declared. One takes the place of any of its
    /// name, and one with no command takes it away.
    DeclareLanguageServers {
        servers: Vec<LanguageServer>,
        /// What servers, by name, have another answer for them, taken after those.
        forwards: Vec<(String, Forward)>,
        /// What is set about servers, by name.
        settings: Vec<(String, ServerSetting)>,
        /// Servers, by name, that are alternatives for one language, each group with
        /// its name, in the order they are tried.
        groups: Vec<(String, Vec<String>)>,
    },
    /// What a language server is busy with, or None once it no longer is.
    ServerProgress {
        server: u64,
        text: Option<String>,
    },
    /// A part of what the process of a number printed, whose buffer this is.
    ProcessOutput {
        buffer: BufferId,
        process: u64,
        printed: Printed,
    },
    /// The screen of the terminal in this buffer changed. Nothing is read from this:
    /// it makes the views be made again.
    TerminalChanged {
        buffer: BufferId,
    },
    /// A program on the terminal in this buffer said it listens on this port.
    TerminalPort {
        buffer: BufferId,
        port: u16,
    },
    /// Copy mode of the terminal in this buffer copied this text, and ended.
    TerminalCopied {
        buffer: BufferId,
        text: String,
    },
    /// A web address in the terminal in this buffer was clicked.
    TerminalLink {
        buffer: BufferId,
        url: String,
    },
    /// That process has ended, and all of its output has come.
    ProcessEnded {
        buffer: BufferId,
        process: u64,
        end: ProcessEnd,
    },
    /// What a language server has logged.
    ServerLog {
        text: String,
    },
    /// The outside world's copy of a document is no longer the buffer's text: give
    /// it again.
    ReopenDocument {
        buffer: BufferId,
    },
    /// What came of a [`DocumentJob::Ask`].
    ServerAnswered {
        request: RequestId,
        answer: Answer,
    },
    /// All that a language server would now write beside the lines of a buffer.
    InlayHints {
        buffer: BufferId,
        server: String,
        version: Version,
        hints: Vec<InlayHint>,
    },
    /// All that a server now says the parts of a buffer are, found in its text of a
    /// version.
    SemanticTokens {
        buffer: BufferId,
        server: String,
        version: Version,
        tokens: Vec<Token>,
    },
    /// All the code lenses a server now offers for a buffer, found in its text of a
    /// version.
    CodeLenses {
        buffer: BufferId,
        server: String,
        version: Version,
        lenses: Vec<Lens>,
    },
    /// What came of a [`DocumentJob::Signature`]: none if there is none to show.
    SignatureHelp {
        request: RequestId,
        help: Option<SignatureHelp>,
    },
    /// A session clicked what is offered beside a line of one of its windows,
    /// counting lines from zero.
    Lens {
        session: SessionId,
        window: WindowId,
        line: u64,
    },
    /// A session clicked in the text of one of its windows, at a line counted from
    /// zero and a column in bytes of it, perhaps to have a cursor more there.
    Click {
        session: SessionId,
        window: WindowId,
        line: u64,
        column: u64,
        add: bool,
    },
    /// What the mouse did over a terminal window after a click in it.
    TerminalMouse {
        session: SessionId,
        window: WindowId,
        line: u64,
        column: u64,
        action: crate::terminal::MouseMove,
    },
    /// The script engine was rebuilt after a failure: what it drew is gone.
    ScriptRestarted,
    /// Time to look at the timers of surfaces that are shown.
    SurfaceTick,
    /// A session clicked a status, tab or workspace item that has an action.
    StatusItem {
        session: SessionId,
        name: String,
    },
    /// A session used an element of a surface its window shows: a click on a row, say.
    Ui {
        session: SessionId,
        window: WindowId,
        surface: u64,
        element: u64,
        event: String,
        /// The key of the row it happened to, or empty.
        key: String,
    },
    /// Changes a server asks for, or why there are none, to be made for a session
    /// and answered with [`DocumentJob::Edited`] of the same number.
    ServerEdit {
        session: SessionId,
        token: u64,
        /// The command they are for.
        command: String,
        edit: Result<ServerEdit, String>,
    },
    /// A server asks a session to choose among what it offers, to be answered with
    /// [`DocumentJob::Chosen`] of the same number.
    ServerQuestion {
        session: SessionId,
        token: u64,
        /// What it says, after its name.
        text: String,
        titles: Vec<String>,
    },
    /// All that a server now says of a buffer, found in its text of a version.
    Diagnostics {
        buffer: BufferId,
        server: String,
        version: Version,
        diagnostics: Vec<Diagnostic>,
    },
    /// The folder a session's client was started in.
    ClientFolder {
        session: SessionId,
        folder: PathBuf,
    },
    /// All that a server now says of a file no buffer is open for: nothing once
    /// the file is clean, or the server that said otherwise is gone.
    UnopenedDiagnostics {
        server: String,
        path: PathBuf,
        found: Vec<Unopened>,
    },
    /// The workspaces of an earlier run, to be sent before any session begins.
    RestoreWorkspaces {
        stored: Vec<StoredWorkspace>,
    },
    /// A task has ended: with the strings its command is to get, or an error.
    TaskFinished {
        session: SessionId,
        command: String,
        name: String,
        result: Result<Vec<String>, String>,
    },
    /// What the session's client can draw: whether more windows than the one with
    /// the focus. Assumed until it is said otherwise.
    Drawing {
        session: SessionId,
        splits: bool,
        /// Whether it draws a window floating over the others.
        floats: bool,
        /// Whether it draws tab lines.
        tabs: bool,
        /// Whether it reaches a clipboard.
        clipboard: bool,
    },
    /// Whether the session's client draws lines at the height of their scaled faces,
    /// so that its windows are filled by the lines' weights.
    Scaled {
        session: SessionId,
        scaled: bool,
    },
    /// The session's client says how wide it draws the fonts of faces that name a
    /// family, replacing what it said before.
    Advances {
        session: SessionId,
        fonts: Vec<(FaceFont, Vec<u16>)>,
    },
    /// A script has a source of completions, which is to be asked about words.
    DeclareCompletionSources,
    /// A script says which commands read the clipboard before they run.
    DeclarePasting {
        commands: Vec<String>,
    },
    /// What the session's client found on the clipboard, or why it could not.
    ClipboardRead {
        session: SessionId,
        request: RequestId,
        text: Result<String, String>,
    },
    /// A script declares rules for where buffers are shown.
    DeclareRules {
        changes: Vec<RuleChange>,
    },
    /// A script declares or removes segments of the status line.
    DeclareSegments {
        changes: Vec<SegmentChange>,
    },
    /// A script declares or removes rules of [font lock](crate::Lock).
    DeclareLocks {
        changes: Vec<LockChange>,
    },
    /// A view wants to know what a font lock rule's procedure says of some lines.
    MatchLines {
        name: String,
        lines: Vec<String>,
    },
    /// The outcome of [`Effect::MatchLines`], for each line the characters where its
    /// stretches start and end, or of [`Effect::MatchStyle`], the texts it found.
    Matched {
        request: RequestId,
        result: Result<Vec<String>, String>,
    },
    /// A script says how settings differ in some buffers.
    DeclareLocals {
        changes: Vec<LocalChange>,
    },
    /// A change computed elsewhere, such as by an agent or a worker.
    Edit {
        buffer: BufferId,
        transaction: Transaction,
    },
    /// A script declares these commands, which replace any others of their names.
    Define {
        definitions: Vec<Definition>,
    },
    /// A script takes back the commands of these names.
    Undefine {
        names: Vec<String>,
    },
    /// A script declares modes, what files get them and the hooks it runs.
    DeclareModes {
        changes: Vec<ModeChange>,
    },
    /// A script says what to show at the cursor in calls of these names.
    DeclareHints {
        hints: Vec<Hint>,
    },
    /// A script binds these keys, replacing what the same sequences ran.
    Bind {
        bindings: Vec<Binding>,
    },
    /// A script changes the themes or settings clients draw with.
    Restyle {
        changes: Vec<StyleChange>,
    },
    /// Something everyone is to be told, such as that the init file failed: the
    /// sessions there are now, and each one that starts afterwards.
    Notice {
        text: String,
    },
    /// Something the server says of its own accord to these sessions. It is kept in
    /// `*messages*`, also when there are none.
    Told {
        sessions: Vec<SessionId>,
        text: String,
    },
    /// What the work of an [`Effect::ProjectSearch`] came to so far.
    ProjectSearched {
        id: u64,
        report: ProjectReport,
    },
    /// What the work of an [`Effect::Search`] came to.
    Searched {
        session: SessionId,
        request: RequestId,
        report: SearchReport,
    },
    /// What Git says of the file of an [`Effect::ReadGit`]: nothing if it is in no
    /// repository, or Git cannot say.
    GitRead {
        request: RequestId,
        buffer: BufferId,
        file: Option<GitFile>,
    },
    /// What the work of an [`Effect::Compare`] came to: nothing if it was stopped.
    Compared {
        request: RequestId,
        buffer: BufferId,
        changes: Option<Vec<Change>>,
    },
    /// One of [`Editor::git_watched`] has changed.
    GitChanged {
        path: PathBuf,
    },
    /// What the work of an [`Effect::Parse`] came to: nothing if it was stopped or
    /// the text could not be parsed.
    Parsed {
        request: RequestId,
        buffer: BufferId,
        tree: Option<Tree>,
    },
    /// The outcome of [`Effect::RunScript`]. An error is words for the message area.
    ScriptDone {
        ticket: Ticket,
        result: Result<ScriptOutcome, String>,
    },
}

/// Something for the outside world to do.
#[derive(Clone, Debug)]
pub enum Effect {
    /// Run, signal or end a program whose output goes into a buffer.
    Process(ProcessJob),
    /// Reach, ask or end a debug adapter.
    Debug(DebugJob),
    /// Run, type to, resize or end a program on a pseudoterminal.
    Terminal(TerminalJob),
    /// Read and decode a file, then send [`Event::FileRead`].
    ReadFile { request: RequestId, path: PathBuf },
    /// [`Editor::watched`] has changed: send [`Event::DirectoryChanged`] for those
    /// that change from now on.
    Watch,
    /// Create, rename and delete files, in order, stopping at one that cannot be.
    OperateFiles {
        request: RequestId,
        operations: Vec<FileOperation>,
    },
    /// Encode and write a file, then send [`Event::FileWritten`].
    WriteFile {
        request: RequestId,
        path: PathBuf,
        snapshot: Snapshot,
        format: FileFormat,
        /// What the file may hold now. Anything else is [`WriteError::Changed`].
        expect: Expect,
    },
    /// Read the answers an earlier run kept, and say them with
    /// [`Event::HistoryLoaded`].
    LoadHistory,
    /// Keep these answers for later runs, in place of those kept before; with none,
    /// remove what was kept.
    KeepHistory { answers: Answered },
    /// Have the scripts recall these answers, which an earlier run kept among them.
    RestoreAnswers { answers: Answered },
    /// Keep these defaults of menus for later runs, in place of those kept before, and
    /// say how it went with [`Event::DefaultsKept`].
    KeepDefaults {
        session: SessionId,
        defaults: Answered,
    },
    /// Have the scripts give menus these defaults.
    RestoreDefaults { defaults: Answered },
    /// Say what is at `path`, which is to be written to, with [`Event::FileFound`].
    /// Anything there but a regular file is an error.
    FindFile { request: RequestId, path: PathBuf },
    /// Keep a copy of the unsaved text of the file at `path`, in place of the copy
    /// kept before in this run, or with no contents remove that copy. Then send
    /// [`Event::AutoSaved`]. The file itself is not touched.
    AutoSave {
        request: RequestId,
        path: PathBuf,
        contents: Option<(Snapshot, FileFormat)>,
    },
    /// Remove what earlier runs kept for the file at `path`.
    DiscardRecovery {
        path: PathBuf,
        /// Every earlier run's copy, and not only the newest, which was offered.
        every: bool,
    },
    /// List the directory at `path`, then send [`Event::DirectoryListed`]. One that
    /// does not exist has no entries.
    ListDirectory { request: RequestId, path: PathBuf },
    /// Ask Git what has changed in the directory at `path`, then send
    /// [`Event::DirectoryMarked`]: of its own names, or with `deep` of every path
    /// under it.
    MarkDirectory {
        request: RequestId,
        path: PathBuf,
        deep: bool,
    },
    /// Nobody wants that read any more. Its outcome will be ignored.
    CancelRead { request: RequestId },
    /// Ask a script's source for the candidates of this input, then send
    /// [`Event::Completed`]. At most one question is under way for a prompt.
    Complete {
        request: RequestId,
        source: u64,
        input: String,
    },
    /// Ask the sources scripts have for completion what completes a word, then send
    /// [`Event::Completed`].
    CompleteWord {
        request: RequestId,
        word: String,
        /// The major mode of the buffer the word is in, empty without one.
        mode: String,
    },
    /// The source's prompt has closed: forget it, and stop the question under way,
    /// whose outcome will be ignored.
    EndSource {
        source: u64,
        pending: Option<RequestId>,
    },
    /// A buffer was added, with this text. Sent before any change to it.
    Opened {
        buffer: BufferId,
        snapshot: Snapshot,
    },
    /// A buffer's text changed. Applying every such change in order to a copy of
    /// the text keeps the copy equal to the buffer.
    Changed { buffer: BufferId, applied: Applied },
    /// A buffer was killed. Nothing more is said of it, and its number is not used
    /// again.
    Closed { buffer: BufferId },
    /// Put this on the clipboard of the session's client.
    SetClipboard { session: SessionId, text: String },
    /// Ask the session's client what its clipboard holds, and report it with
    /// [`Event::ClipboardRead`], or why it is not to be had.
    ReadClipboard {
        session: SessionId,
        request: RequestId,
    },
    /// Show text in a session's message area.
    Message { session: SessionId, text: String },
    /// Write the workspaces to their file now, whether or not they have changed since
    /// they were last written.
    KeepWorkspaces,
    /// An [`Event::Edit`] changed nothing.
    EditRejected { buffer: BufferId, error: ApplyError },
    /// The themes or settings are different: see [`Editor::style`].
    Restyled,
    /// Run this job off the editor's thread and send what it comes to as
    /// [`Event::Searched`]. It may take seconds: see [`SearchJob::is_count`].
    Search(Box<SearchJob>),
    /// Run this search of a project off the editor's thread, handing what it finds
    /// back as [`Event::ProjectSearched`] until it ends, or its flag says to stop.
    ProjectSearch(Box<ProjectJob>),
    /// Nobody wants that job's outcome any more. It will be ignored.
    CancelSearch { request: RequestId },
    /// Parse a buffer's text off the editor's thread and send what comes of it as
    /// [`Event::Parsed`].
    Parse(Box<ParseJob>),
    /// Ask Git about a file, then send [`Event::GitRead`].
    ReadGit {
        request: RequestId,
        buffer: BufferId,
        path: PathBuf,
        /// Set once the answer is not wanted, for the asking to stop.
        dropped: Arc<std::sync::atomic::AtomicBool>,
    },
    /// Do this work on another thread, then send [`Event::Compared`].
    Compare(Box<CompareJob>),
    /// Tell language servers of a document.
    Document(Box<DocumentJob>),
    /// The user asked to leave: end the session's connection, as `leave` says.
    Disconnect { session: SessionId, leave: Leave },
    /// The user asked for a Vyne Board window: the server passes it to a window process.
    OpenBoard {
        session: SessionId,
        project: Option<String>,
    },
    /// Run a script's command, then send [`Event::ScriptDone`]. Scripts run in the
    /// order asked for.
    RunScript(Box<ScriptCall>),
    /// Run a script's hooks beside everything else, waiting for no command, then
    /// send [`Event::ScriptDone`].
    RunBeside(Box<ScriptCall>),
    /// Ask a script's matching style which of these texts a prompt's input matches,
    /// beside everything else, then send [`Event::Matched`].
    MatchStyle {
        request: RequestId,
        name: String,
        query: String,
        candidates: Vec<String>,
    },
    /// Ask the procedure of a font lock rule about these lines, beside everything
    /// else, then send [`Event::Matched`].
    MatchLines {
        request: RequestId,
        name: String,
        lines: Vec<String>,
    },
    /// Stop that script if it has not finished; its outcome is no longer wanted.
    InterruptScript { ticket: Ticket },
    /// A definition in an [`Event::Define`] was refused.
    NotDefined { error: RegisterError },
    /// A binding in an [`Event::Bind`] was refused.
    NotBound { error: BindError },
}

/// A buffer together with what it is called and where it is stored.
pub struct OpenBuffer {
    pub(crate) buffer: Buffer,
    name: String,
    path: Option<PathBuf>,
    /// The file's contents as last read or written, if it has existed.
    stamp: Option<FileStamp>,
    /// The write under way, if any.
    writing: Option<RequestId>,
    /// The kill that waits for that write.
    doomed: Option<buffers::Doomed>,
    /// Whether only the editor itself changes the text.
    read_only: bool,
    /// The syntax of the text, if the buffer has a grammar.
    parsing: Parsing,
    /// Text an earlier run kept for the file, neither saved nor discarded since.
    recovery: Option<Text>,
    /// Whether it has been put back, so that the next save is the end of it.
    recovered: bool,
    /// Whether nobody has been told of the recovery text yet.
    untold: bool,
    /// The copy this run keeps of the unsaved text.
    copy: RecoveryCopy,
    /// Whether it is not one of the editor's buffers, such as a prompt's input, whose
    /// changes nobody outside is told of.
    private: bool,
    modes: BufferModes,
    /// Whether the major mode was asked for, so that the file's name no longer says.
    chose_major: bool,
    /// Hooks to run when a window next shows the buffer.
    due: Vec<String>,
    /// The version the hook for changes to the text last saw, once one is added.
    seen: Option<Version>,
    /// The stretches of a text the editor wrote that lead somewhere, in order.
    links: Vec<Range<usize>>,
    /// For each of `links`, its target and the command that follows it.
    follows: Vec<(String, String)>,
    /// The faces of a text the editor wrote, and the version of it they are of.
    faces: Option<(Version, markdown::Faces)>,
    /// The directories whose changes the buffer's hook is told of.
    watched: Vec<PathBuf>,
    /// For a log: `true`, every window showing it goes to what is added; `false`, none
    /// does; unset, those whose cursor is at the end.
    following: Option<bool>,
    /// Those that have changed, and no session has been told of yet.
    /// The settings `.editorconfig` files give its file.
    pub(crate) file_settings: Vec<(String, Setting)>,
    changed: BTreeSet<PathBuf>,
    /// What segments of the status line were last given to read, by name.
    segments: BTreeMap<String, Said>,
    /// The latest run of each hook beside typing whose segments and key row were kept.
    said: BTreeMap<&'static str, Ticket>,
    /// The keys shown at the foot of the frame for the buffer, with what each does.
    key_row: Vec<(String, String)>,
    /// Places scripts keep by name, each a view of its own, which edits move.
    markers: BTreeMap<String, ViewId>,
    /// What Git says of its file.
    git: git::Tracking,
}

/// What this run's recovery copy of a buffer holds.
#[derive(Default)]
struct RecoveryCopy {
    /// The version of the text in the copy, if there is one.
    holds: Option<Version>,
    /// The request under way.
    pending: Option<Pending>,
    /// Whether the latest request failed, so that only the first failure is told.
    failing: bool,
    /// A file the buffer no longer visits whose copy is still to be removed.
    left: Option<PathBuf>,
}

/// A request about a recovery copy that has not been answered.
struct Pending {
    request: RequestId,
    /// The file whose copy it is about.
    path: PathBuf,
    /// What the copy holds once it is done.
    holds: Option<Version>,
}

impl OpenBuffer {
    /// The syntax of the text as it is now, once a grammar has parsed some of it.
    pub fn tree(&self) -> Option<&Tree> {
        self.parsing.tree()
    }

    /// What syntax says of the faces of a stretch of the text, and maybe of more
    /// about it, which the caller leaves out.
    pub fn highlights(&self, span: Range<usize>) -> Arc<[vyne_syntax::Highlight]> {
        self.parsing.highlights(&self.buffer, span, false)
    }

    /// The syntax moved along to the text as it is, as keys may come faster than the
    /// trees are settled.
    pub(crate) fn current_tree(&mut self) -> Option<Tree> {
        self.parsing.catch_up(&self.buffer);
        self.parsing.tree().cloned()
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    /// Whether only the editor itself changes the text.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// What a segment of the status line was last given to read here.
    pub fn segment(&self, name: &str) -> Option<&str> {
        self.segments.get(name).map(|said| said.text.as_str())
    }

    /// That text cut where its face changes, each stretch with the name of its face,
    /// empty for the segment's own. Nothing if all of it is in that.
    pub fn segment_spans(&self, name: &str) -> &[(String, String)] {
        self.segments.get(name).map_or(&[], |said| &said.spans)
    }

    /// The keys to show at the foot of the frame while the buffer has the focus.
    pub fn key_row(&self) -> &[(String, String)] {
        &self.key_row
    }

    fn set_key_row(&mut self, keys: &[(String, String)]) {
        // As a segment is kept: each on one line, and not too many.
        self.key_row = keys
            .iter()
            .take(KEY_ROW)
            .map(|(key, label)| (crate::status::text(key), crate::status::text(label)))
            .collect();
    }

    /// Where the places scripts named are now.
    fn markers(&self) -> Vec<(String, usize)> {
        let places = self.markers.iter().filter_map(|(name, &view)| {
            let selection = self.buffer.selection(view)?;
            Some((name.clone(), selection.primary().head))
        });
        places.collect()
    }

    /// Keeps a place by name, replacing the one of that name. `next` numbers the view
    /// of a new one.
    fn set_marker(&mut self, name: String, at: usize, next: &mut u64) -> Result<(), String> {
        let view = match self.markers.get(&name) {
            Some(&view) => view,
            None if self.markers.len() >= MARKERS => {
                return Err(format!("a buffer keeps at most {MARKERS} markers"));
            }
            None => {
                *next += 1;
                let view = ViewId(*next);
                self.buffer.attach_view(view);
                self.markers.insert(name, view);
                view
            }
        };
        let at = self.buffer.text().floor_char_boundary(at);
        let version = self.buffer.version();
        self.buffer
            .set_selection(view, version, Selection::cursor(at))
            .map_err(|error| error.to_string())
    }

    fn set_segment(&mut self, name: &str, spans: &[(String, String)]) {
        let said = Said::new(spans);
        if said.text.is_empty() {
            self.segments.remove(name);
        } else {
            self.segments.insert(name.to_owned(), said);
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The modes on in the buffer.
    /// The stretches of the text, in order, that lead somewhere. Only a buffer the
    /// editor writes has any.
    pub fn links(&self) -> &[Range<usize>] {
        &self.links
    }

    /// The faces of the stretches of a text the editor wrote, while it holds that
    /// text.
    pub fn faces(&self) -> &[(Range<usize>, &'static str)] {
        let now = self.buffer.version();
        let held = self.faces.as_ref().filter(|(version, _)| *version == now);
        held.map_or(&[], |(_, faces)| faces)
    }

    pub fn modes(&self) -> &BufferModes {
        &self.modes
    }

    /// Notes that a hook is to be run, once however often it is asked for before
    /// then.
    fn owe(&mut self, hook: String) {
        self.due.retain(|due| *due != hook);
        self.due.push(hook);
    }

    /// Notes that a mode has been turned on in the buffer.
    fn came_into(&mut self, mode: &str) {
        self.owe(mode_hook(mode));
    }

    /// Notes that a mode has been turned off in the buffer.
    fn left_mode(&mut self, mode: &str) {
        // What was to run on coming in is too late.
        let enter = mode_hook(mode);
        self.due.retain(|due| *due != enter);
        self.owe(exit_hook(mode));
    }

    /// Whether this buffer visits the file and has its copy to replace or remove, and
    /// would not lose track of it by moving on, as it would while another file it left
    /// still has a copy to be removed.
    fn sees_to_copy_of(&self, path: &Path) -> bool {
        let left = self.copy.left.as_deref();
        self.path.as_deref() == Some(path)
            && self.copy.holds.is_some()
            && left.is_none_or(|left| left == path)
    }
}

/// A place showing a buffer, with its own selection there.
#[derive(Clone, Debug)]
pub struct Window {
    pub id: WindowId,
    pub view: ViewId,
    pub buffer: BufferId,
    /// A second view of the buffer, whose cursor marks the first line shown, so
    /// that the window stays on the same text when the text above it changes.
    pub(crate) anchor: ViewId,
    /// How many lines of text the window shows.
    pub rows: usize,
    /// How many columns of text its client says fit in it, or 0 if it has not said.
    pub columns: usize,
    /// How many columns it takes beside those, as its client says.
    pub(crate) margin: usize,
    /// The columns a rule asked for, to be counted again beside the window's own
    /// margin once its client has said what that is.
    awaited: Option<usize>,
    /// How far into its first line the window starts, for each buffer where that is
    /// not at the top of it. See [`Editor::scroll_offset`].
    pub(crate) offsets: BTreeMap<BufferId, u16>,
    /// The columns that moving between lines aims for, while that goes on.
    pub(crate) goal: Option<Vec<usize>>,
    /// A view whose cursors are the places marked in the buffer. The buffer knows it
    /// only once something is marked there.
    pub(crate) mark: ViewId,
    /// Whether moving selects from the mark.
    pub(crate) mark_active: bool,
    /// The snippet whose places are being filled in here.
    pub(crate) snippet: Option<Snippet>,
    /// Views whose cursors are the places marked before, latest first, for each
    /// buffer that has any. See [`MARKS`].
    pub(crate) rings: BTreeMap<BufferId, VecDeque<ViewId>>,
    /// For each buffer that has lines folded away here, a view whose selection holds
    /// them. See the `folds` module.
    pub(crate) folds: BTreeMap<BufferId, ViewId>,
    /// For each buffer, a view of each fold made by hand here, and whether it is closed.
    pub(crate) made_folds: BTreeMap<BufferId, Vec<(ViewId, bool)>>,
    /// The buffers shown before this one that are still open, the latest last.
    pub(crate) previous: Vec<BufferId>,
    /// The buffers of the window's tab line, in order. See the `tabs` module.
    pub(crate) tabs: Vec<BufferId>,
    /// The buffer whose tab the next preview takes the place of.
    pub(crate) preview: Option<BufferId>,
    /// Whether a tab line takes some of the window's lines.
    pub tab_line: bool,
    /// What the window was made for, if a rule made it.
    made: Option<windows::Made>,
}

impl Window {
    /// The lines the window takes of the session's: those of text, and of its tab line.
    pub(crate) fn lines_taken(&self) -> usize {
        self.rows + if self.tab_line { TAB_ROWS } else { 0 }
    }

    /// How far into its first line the window starts, in 65,536ths of a line's
    /// height. A client that cannot show part of a line ignores it.
    pub fn offset(&self) -> u16 {
        self.offsets.get(&self.buffer).copied().unwrap_or(0)
    }
}

/// How many earlier marks a window keeps for each buffer.
pub const MARKS: usize = 16;

impl Window {
    /// Keeps a place that stops being the window's mark in a buffer, to go back to.
    /// Beyond [`MARKS`] of them the oldest goes.
    pub(crate) fn keep_mark(
        &mut self,
        id: BufferId,
        buffer: &mut Buffer,
        mark: Selection,
        next_view: &mut u64,
    ) {
        let ring = self.rings.entry(id).or_default();
        let oldest = (ring.len() >= MARKS).then(|| ring.pop_back()).flatten();
        let view = oldest.unwrap_or_else(|| {
            *next_view += 1;
            ViewId(*next_view)
        });
        buffer.attach_view(view);
        buffer
            .set_selection(view, buffer.version(), mark)
            .expect("a mark fits the text it was taken from");
        ring.push_front(view);
    }

    /// Returns the window's mark in a buffer, if it has one, and makes the latest
    /// one kept its mark instead. The one returned becomes the oldest kept.
    pub(crate) fn pop_mark(&mut self, id: BufferId, buffer: &mut Buffer) -> Option<Selection> {
        let mark = buffer.selection(self.mark)?.clone();
        if let Some(ring) = self.rings.get_mut(&id)
            && let Some(view) = ring.pop_front()
        {
            let attached = "a kept mark's view is attached to its buffer";
            let earlier = buffer.selection(view).expect(attached).clone();
            let version = buffer.version();
            let fits = "marks fit the current text";
            buffer
                .set_selection(self.mark, version, earlier)
                .expect(fits);
            buffer
                .set_selection(view, version, mark.clone())
                .expect(fits);
            ring.push_back(view);
        }
        Some(mark)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Typing {
    group: u64,
    buffer: BufferId,
    count: usize,
}

/// A session's script that has not reported back.
struct Running {
    ticket: Ticket,
    command: String,
    /// The buffer the script was given, which the window may have left since.
    buffer: BufferId,
    /// The version of that buffer the script saw.
    base: Version,
    group: u64,
    /// The argument it was given, which a question it asks keeps and a command
    /// it runs gets.
    argument: Option<Argument>,
    /// Whether that buffer has been killed since.
    killed: bool,
    /// Whether the command has a task's result, and so may not take the keyboard.
    background: bool,
    /// The buffer is to be saved once the script is done, over whatever its file has
    /// become if so.
    save: Option<bool>,
    /// Whether hooks asked for this, directly or through other commands.
    from_hooks: bool,
    /// When it began, and whether it is the command of an event of a surface, which
    /// is stopped if it takes longer than [`surfaces::EVENT_LIMIT`].
    started: std::time::Instant,
    limited: bool,
}

/// Input that arrived while a script ran.
pub(crate) enum Input {
    Key(Key),
    /// A key a script has typed again.
    Fed(Key),
    Text(String),
    /// The path of a pasted image, kept by the server.
    Image(String),
    Invoke(String),
    /// The command a script asked to be run after it, with the argument it gets.
    Next(String, Option<Argument>),
    /// The code a script asked to be evaluated after it, for the command named.
    Evaluate(String, String),
    OpenFile(PathBuf),
    Focus(WindowId),
    /// A tab clicked: its window and buffer, and whether to take it off.
    Tab(WindowId, BufferId, bool),
    /// A workspace to go to.
    Workspace(WorkspaceId),
    /// What is offered beside a line of a window clicked: the window and the line.
    Lens(WindowId, u64),
    /// A place in the text of a window clicked: the window, the line and the column,
    /// and whether it is to have a cursor beside those there are.
    Click(WindowId, u64, u64, bool),
    /// An element of a surface used: the window, the surface, the element, what
    /// happened and the key of the row it happened to.
    Ui(WindowId, u64, u64, String, String),
    /// A prompt's candidate chosen: its place among those matching, and its text.
    Choose(usize, String),
    /// The places a language server names, to be gone to.
    Places(Vec<Location>),
    /// A language server's question: its number, text and what it offers.
    Question(u64, String, Vec<String>),
}

pub struct Session {
    /// Whether a client has said what it draws, so that somebody is looking: not
    /// so of a session made for one call from outside.
    attached: bool,
    /// When it last had a key, so that a timer runs as the one in use: a session
    /// whose client has gone stays, with the windows it had.
    pub(crate) keyed: Option<std::time::Instant>,
    /// The folder its client was started in, on this machine.
    folder: Option<PathBuf>,
    user: u64,
    /// The window with the focus, which commands act on.
    pub(crate) window: Window,
    /// The other windows, in no order.
    others: Vec<Window>,
    /// Where each window that is not a panel is.
    layout: Layout,
    /// The windows kept at the edges, around those.
    panels: BTreeMap<windows::Edge, windows::Panel>,
    /// The windows that are put away and brought back.
    popups: popups::Popups,
    /// Whether the session's client draws a window floating over others.
    floats: bool,
    /// Whether its client draws tab lines.
    tab_lines: bool,
    /// Whether its client draws lines as tall as their largest scaled face.
    scaled: bool,
    /// How wide that client draws the fonts of faces that name a family.
    fonts: BTreeMap<FaceFont, Arc<Widths>>,
    /// The workspace its windows are of.
    workspace: WorkspaceId,
    /// What windows are to show once files being read for their workspace are.
    awaited: BTreeMap<WindowId, Pane>,
    /// Whether the file being opened is to have a preview tab.
    preview: bool,
    /// The buffer just shown that is to have one.
    previewing: Option<BufferId>,
    /// The lines of text the session's windows have between them.
    height: usize,
    /// The columns the windows have between them, or 0 if the client has not said.
    width: usize,
    /// Whether the session's client draws only the window with the focus.
    one_window: bool,
    /// Whether the file last asked for is to be shown in another window.
    elsewhere: bool,
    /// Where to put the cursor once that file is shown.
    line: Option<Spot>,
    /// Whether that file is for a window of code, the keyboard staying in a panel.
    beside: bool,
    /// What the panel at the bottom showed and its share, when it was last closed.
    shut: Option<(BufferId, u16)>,
    /// The commands of tasks that have ended, with their results, yet to be run.
    finished: VecDeque<(String, Vec<String>)>,
    /// The keys of a sequence not yet complete.
    pub(crate) pending: Vec<Key>,
    /// The key that completed the sequence a command is about to be run by.
    invoked: Option<Key>,
    /// The universal argument typed for the next command.
    argument: Option<Argument>,
    /// Which of [`INPUT_MODES`] the session was in when last looked at.
    inputs: [bool; INPUT_MODES.len()],
    /// The hooks of input modes come into, which run while the session is in them.
    entered: Vec<String>,
    /// The session's other hooks, such as those of input modes left, which run once
    /// the session is out of prompts and searches.
    later: Vec<DueHook>,
    /// The buffer the window with the keyboard showed when last looked at.
    shown_buffer: BufferId,
    /// How many runs of hooks there have been with nothing from the user between them.
    hook_runs: u8,
    /// What is offered for the word at the cursor.
    completing: completion::Completer,
    /// What a language server says of where the cursor came to rest.
    hover: hover::Hovered,
    /// The buffer, cursor and top of the window the hook for movement last saw, once one
    /// is added.
    cursor_seen: Option<(BufferId, usize, usize)>,
    /// Whether the user has done something since the last pause.
    typed: bool,
    /// Whether the session's client reaches a clipboard.
    clipboard: bool,
    /// The command that waits to hear what the clipboard holds.
    pasting: Option<clipboard::Pasting>,
    /// Whether what it holds has just been taken in for the command about to run.
    pasted: bool,
    pub(crate) typing: Option<Typing>,
    /// The keys typed, and whether the last one taken was a script's.
    keys: KeyLog,
    /// How many keys scripts have fed since the user typed one.
    fed: usize,
    /// The buffer a script holds an undo step open in, and the step.
    joined: Option<(BufferId, u64)>,
    signing: signature::Signing,
    /// The character typed since a server was last asked to lay out after one.
    formatting: Option<char>,
    running: Option<Running>,
    /// The path being looked at before the buffer is written there.
    finding: Option<visit::Finding>,
    /// The question to a language server whose answer opens a prompt, and the command
    /// that asked.
    listing: Option<(RequestId, String)>,
    /// What waits for `running`, for `finding`, for `listing` or for a search that is
    /// looking, in order. Empty without any.
    pub(crate) waiting: VecDeque<Input>,
    /// The incremental search under way.
    pub(crate) search: Option<Box<Search>>,
    /// The strings searched for, latest last.
    pub(crate) searches: Vec<String>,
    /// The menu whose keys take what is typed.
    menu: Option<Box<Menu>>,
    /// The command that the next key sequence is to be given to.
    /// The command the next keys are for, and whether it takes a single one.
    reading: Option<(String, bool)>,
    /// The command the next key runs if it is this one.
    offered: Option<(Key, String)>,
    /// The repeat map whose keys the next key may be one of.
    repeating: Option<String>,
    /// The latest thing said to the session since its latest input.
    echo: Option<String>,
    /// The last thing it was told because it attached, which what its client does
    /// on starting leaves in the message area.
    greeting: Option<String>,
    /// The question it is being asked. Its input goes there while there is one.
    pub(crate) prompt: Option<Prompt>,
    /// The text it has killed.
    kills: KillRing,
    /// What its last command did, if it matters to the next.
    pub(crate) last: Option<Previous>,
}

impl Session {
    /// The spans of a line some of whose faces name a family: at each stretch what
    /// the faces over it come to, as a client lays them over each other.
    // shortcut: quadratic in the faces of a line, which only a family on a line of
    // very many would make felt.
    fn composed(&self, faces: &[(Range<usize>, &crate::Face)]) -> Vec<Span> {
        let mut cuts: Vec<usize> = faces
            .iter()
            .flat_map(|(bytes, _)| [bytes.start, bytes.end])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut found = Vec::new();
        for pair in cuts.windows(2) {
            let (mut scale, mut font) = (None, FaceFont::default());
            for (_, face) in faces
                .iter()
                .filter(|(bytes, _)| bytes.start <= pair[0] && bytes.end >= pair[1])
            {
                scale = scale.max(face.scale);
                if let Some(family) = &face.family {
                    font.family.clone_from(family);
                }
                if face.bold {
                    (font.bold, font.weight) = (true, None);
                }
                if face.weight.is_some() {
                    (font.bold, font.weight) = (false, face.weight);
                }
                font.italic |= face.italic;
            }
            if scale.is_none() && font.family.is_empty() {
                continue;
            }
            let widths = (!font.family.is_empty()).then(|| self.widths(font));
            found.push(Span {
                bytes: pair[0]..pair[1],
                scale: scale.unwrap_or(100),
                widths: widths.flatten(),
                shown: None,
            });
        }
        found
    }

    /// The widths of a font, or for one not measured the widest of its family.
    fn widths(&self, font: FaceFont) -> Option<Arc<Widths>> {
        if let Some(widths) = self.fonts.get(&font) {
            return Some(Arc::clone(widths));
        }
        let family = self.fonts.iter().filter(|(of, _)| of.family == font.family);
        let widest = family.map(|(_, widths)| widths.widest).max()?;
        Some(Arc::new(Widths {
            advances: Vec::new(),
            widest,
        }))
    }

    /// Whether the client draws lines as tall as their scaled faces.
    pub fn scaled(&self) -> bool {
        self.scaled
    }

    pub fn user(&self) -> u64 {
        self.user
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn pending_keys(&self) -> &[Key] {
        &self.pending
    }

    /// The universal argument typed for the next command, if any.
    pub fn argument(&self) -> Option<Argument> {
        self.argument
    }

    /// The menu the session is shown, if any.
    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_deref()
    }

    /// The question the session is being asked, if any.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// What the message area shows: the latest message, until the next input.
    pub fn echo(&self) -> Option<&str> {
        self.echo.as_deref()
    }

    /// How many inputs wait for the script command, the write or the search under way.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Whether a command can be run that the user did not just give: nothing running
    /// or waiting, and the user not in the middle of anything.
    fn free(&self) -> bool {
        let midway = !self.pending.is_empty() || self.menu.is_some() || self.reading.is_some();
        let asked = self.prompt.is_some() || self.search.is_some() || self.argument.is_some();
        !self.blocked() && self.waiting.is_empty() && !midway && !asked
    }

    /// Whether input has to wait.
    fn blocked(&self) -> bool {
        let looking = self.search.as_ref().is_some_and(|s| s.pending.is_some());
        let answering = self.finding.is_some() || self.listing.is_some();
        let waiting = self.running.is_some() || answering;
        waiting || self.pasting.is_some() || looking
    }

    /// The command under way, which the session's input waits for: a script's, or one
    /// that waits to hear what is at the path it is to write to.
    pub fn running_command(&self) -> Option<&str> {
        let running = self.running.as_ref().map(|running| &running.command);
        let finding = self.finding.as_ref().map(|finding| &finding.command);
        let pasting = self.pasting.as_ref().map(|pasting| &pasting.command);
        let listing = self.listing.as_ref().map(|(_, command)| command);
        running
            .or(finding)
            .or(pasting)
            .or(listing)
            .map(String::as_str)
    }
}

/// How many lines a window of so many rows showing a buffer keeps above and below the
/// cursor: what [`SCROLL_MARGIN_SETTING`] says, up to half the window, as more would
/// ask the cursor to be in two places.
fn scroll_margin(locals: &Locals, style: &Style, open: &OpenBuffer, rows: usize) -> usize {
    let own = locals.of(open).get(SCROLL_MARGIN_SETTING).copied();
    let lines = match own.or_else(|| style.setting(SCROLL_MARGIN_SETTING)) {
        Some(&Setting::Integer(lines)) => usize::try_from(lines).unwrap_or(0),
        _ => 0,
    };
    lines.min(rows.saturating_sub(1) / 2)
}

/// The columns lines are wrapped at in a window so many columns wide showing a
/// buffer: none if [`WRAP_SETTING`] does not ask for it or the width is not known.
fn wrap_columns(
    locals: &Locals,
    style: &Style,
    open: &OpenBuffer,
    columns: usize,
) -> Option<usize> {
    let own = locals.of(open).get(WRAP_SETTING).copied();
    let asked = own.or_else(|| style.setting(WRAP_SETTING));
    let asked = matches!(asked, Some(&Setting::Bool(true)));
    (asked && columns > 0).then_some(columns)
}

/// What a window's wrapped rows keep of their line's start, if they do: the buffer's
/// `comment-string`, which leaders of comments are known by.
fn keeps_indent<'a>(locals: &'a Locals, style: &'a Style, open: &'a OpenBuffer) -> Option<&'a str> {
    let own = locals.of(open).get(WRAP_KEEPS_INDENT_SETTING).copied();
    let on = !matches!(
        own.or_else(|| style.setting(WRAP_KEEPS_INDENT_SETTING)),
        Some(Setting::Bool(false))
    );
    let own = locals.of(open).get("comment-string").copied();
    let comment = match own.or_else(|| style.setting("comment-string")) {
        Some(Setting::Text(text)) => text.split("%s").next().unwrap_or(""),
        _ => "",
    };
    on.then_some(comment)
}

/// The setting that holds one step of indentation.
const INDENT_SETTING: &str = "indent-unit";

/// The grammar a buffer's text is to be parsed by, if one is named and known.
fn grammar(
    locals: &Locals,
    style: &Style,
    open: &OpenBuffer,
) -> Option<&'static vyne_syntax::Language> {
    let own = locals.of(open).get(GRAMMAR_SETTING).copied();
    match own.or_else(|| style.setting(GRAMMAR_SETTING)) {
        Some(Setting::Text(name)) => vyne_syntax::language(name),
        _ => None,
    }
}

/// How many of the rows above, of these weights from the nearest, fit in the height
/// of so many rows of the base size.
fn held_above(room: usize, weights: impl Iterator<Item = u16>) -> usize {
    let mut used = 0;
    let fits = weights.take_while(|&weight| {
        used += usize::from(weight);
        used <= room * 100
    });
    fits.count()
}

/// A client's tables of widths, by their fonts.
fn measured(fonts: Vec<(FaceFont, Vec<u16>)>) -> BTreeMap<FaceFont, Arc<Widths>> {
    fonts
        .into_iter()
        .map(|(font, advances)| {
            let widest = advances.iter().copied().max().unwrap_or(0);
            (font, Arc::new(Widths { advances, widest }))
        })
        .collect()
}

/// How many columns apart a buffer's tab stops are.
fn tab_width(locals: &Locals, style: &Style, open: &OpenBuffer) -> usize {
    let own = locals.of(open).get(TAB_WIDTH_SETTING).copied();
    match own.or_else(|| style.setting(TAB_WIDTH_SETTING)) {
        Some(&Setting::Integer(apart)) => usize::try_from(apart.clamp(1, 16)).unwrap_or(TAB_WIDTH),
        _ => TAB_WIDTH,
    }
}

/// One step of indentation in a buffer.
fn indent_unit(locals: &Locals, style: &Style, open: &OpenBuffer) -> String {
    let own = locals.of(open).get(INDENT_SETTING).copied();
    match own.or_else(|| style.setting(INDENT_SETTING)) {
        Some(Setting::Text(unit)) => unit.clone(),
        _ => "    ".to_owned(),
    }
}

/// What is typed in pairs in a buffer, and whether its lines are indented as it is
/// typed.
fn typing_help(locals: &Locals, style: &Style, open: &OpenBuffer) -> (String, bool) {
    let own = locals.of(open);
    let held = |name| own.get(name).copied().or_else(|| style.setting(name));
    let pairs = match held(AUTO_PAIRS_SETTING) {
        Some(Setting::Text(pairs)) => pairs.clone(),
        _ => String::new(),
    };
    let smart = matches!(held(SMART_INDENT_SETTING), Some(&Setting::Bool(true)));
    (pairs, smart)
}

/// How a window's rows are counted: by how many columns, if its lines are not each a
/// row in turn, and without which lines.
fn rows_of(
    locals: &Locals,
    style: &Style,
    open: &OpenBuffer,
    window: &Window,
) -> (Option<usize>, Hidden) {
    let hidden = window.hidden_of(open);
    let wrap = wrap_columns(locals, style, open, window.columns);
    let columns = wrap.or_else(|| (!hidden.is_empty()).then_some(usize::MAX));
    (columns, hidden)
}

/// What a command works on. Nothing about "the current buffer" is global.
pub struct Context<'a> {
    /// One step of indentation in the buffer.
    pub(crate) indent_unit: String,
    /// The characters typed in pairs there, two by two.
    pub(crate) pairs: String,
    /// Whether lines are indented around brackets, and where no rules say how.
    pub(crate) smart_indent: bool,
    pub session: SessionId,
    /// Whose change it is, if the command makes one.
    pub author: Author,
    /// The name the command was run by.
    pub command: &'a str,
    /// The text being typed, for [`SELF_INSERT`].
    pub input: Option<&'a str>,
    /// The universal argument the command was given.
    pub(crate) argument: Option<Argument>,
    /// The key that completed the sequence the command was run by.
    pub(crate) key: Option<Key>,
    pub(crate) next_view: &'a mut u64,
    pub buffer_id: BufferId,
    pub(crate) open: &'a mut OpenBuffer,
    pub(crate) window: &'a mut Window,
    /// Changes with the same group are undone together.
    group: u64,
    /// Whether the command runs in a prompt's input.
    pub(crate) prompting: bool,
    /// How many lines the window keeps above and below the cursor.
    pub(crate) margin: usize,
    /// How many columns the window wraps lines at, if it does.
    pub(crate) wrap: Option<usize>,
    /// The lines the window folds away.
    pub(crate) hidden: Hidden,
    /// How many columns apart tab stops are.
    pub(crate) tab_width: usize,
    /// Whether wrapped rows keep their line's indentation, with the buffer's comment string.
    pub(crate) keep: Option<String>,
    /// For a command that moves by what is drawn, in a client that draws scaled
    /// faces: what is drawn larger.
    pub(crate) spans: Option<Spans>,
    /// Whether the prompt asks for a file.
    pub(crate) files: bool,
    /// In a file prompt, what `~` stands for, if that is known.
    pub(crate) home: Option<&'a str>,
    /// What the editor is to do for the command once it has run.
    pub(crate) then: Option<Then>,
    /// What taking the candidate chosen for completion would do.
    pub(crate) chosen: Option<Chosen>,
    /// Whether saving is to run something first.
    before_save: bool,
    /// The columns the command before this one was aiming for.
    pub(crate) previous_goal: Option<Vec<usize>>,
    pub(crate) writes: &'a mut BTreeMap<RequestId, Write>,
    pub(crate) next_request: &'a mut u64,
    pub(crate) effects: &'a mut Vec<Effect>,
}

impl Context<'_> {
    pub fn buffer(&self) -> &Buffer {
        &self.open.buffer
    }

    pub fn view(&self) -> ViewId {
        self.window.view
    }

    pub fn selection(&self) -> Selection {
        self.open
            .buffer
            .selection(self.window.view)
            .expect("a window's view is attached to its buffer")
            .clone()
    }

    /// Changes the buffer, as this command by this author, and sets the window's
    /// selection afterwards if one is given.
    pub fn apply(
        &mut self,
        changes: ChangeSet,
        selection: Option<Selection>,
    ) -> Result<(), CommandError> {
        if self.open.read_only && !changes.is_empty() {
            return Err(CommandError(ApplyError::ReadOnly.to_string()));
        }
        let origin = Origin::from(self.author.clone()).via(self.command);
        let transaction = Transaction {
            view: Some(self.window.view),
            selection,
            group: Some(self.group),
            ..Transaction::new(self.open.buffer.version(), changes, origin)
        };
        let applied = self
            .open
            .buffer
            .apply(transaction)
            .map_err(|error| CommandError(error.to_string()))?;
        // Changing the text ends selecting from the mark.
        if !applied.changes.is_empty() {
            self.window.mark_active = false;
        }
        if !self.open.private {
            report(self.buffer_id, applied, self.effects);
        }
        Ok(())
    }

    /// Reverses the author's latest change to the buffer, or makes the one last
    /// undone again. Returns what changed, or `None` if there was nothing to do.
    pub(crate) fn revert(&mut self, which: Revert) -> Result<Option<Applied>, ApplyError> {
        if self.open.read_only {
            return Err(ApplyError::ReadOnly);
        }
        let view = Some(self.window.view);
        let buffer = &mut self.open.buffer;
        let applied = match which {
            Revert::Undo => buffer.undo(&self.author, view)?,
            Revert::Redo => buffer.redo(&self.author, view)?,
            Revert::To(target) => buffer.undo_to(&self.author, view, target)?,
        };
        if let Some(applied) = &applied {
            self.window.mark_active = false;
            if !self.open.private {
                report(self.buffer_id, applied.clone(), self.effects);
            }
        }
        Ok(applied)
    }

    /// Moves the window's selection, which must fit the text as it is now.
    pub fn select(&mut self, selection: Selection) -> Result<(), CommandError> {
        let version = self.open.buffer.version();
        self.open
            .buffer
            .set_selection(self.window.view, version, selection)
            .map_err(|error| CommandError(error.to_string()))
    }

    /// The first line the window shows.
    pub(crate) fn first_line(&self) -> usize {
        let anchor = self.open.buffer.selection(self.window.anchor);
        let anchor = anchor.expect("a window's views are attached to its buffer");
        let line = self.open.buffer.text().line_of(anchor.primary().head);
        self.hidden.shown(line)
    }

    /// The offset at which the window starts.
    pub(crate) fn top(&self) -> usize {
        let anchor = self.open.buffer.selection(self.window.anchor);
        let anchor = anchor.expect("a window's views are attached to its buffer");
        anchor.primary().head
    }

    /// Makes the line holding `at` the first the window shows, from its top.
    pub(crate) fn scroll_to(&mut self, at: usize) -> Result<(), CommandError> {
        self.window.offsets.remove(&self.buffer_id);
        let version = self.open.buffer.version();
        self.open
            .buffer
            .set_selection(self.window.anchor, version, Selection::cursor(at))
            .map_err(|error| CommandError(error.to_string()))
    }

    /// Marks where the cursors are, keeping the mark there was to go back to.
    pub(crate) fn push_mark(&mut self) -> Result<(), CommandError> {
        let selection = self.selection();
        let heads = selection
            .ranges()
            .iter()
            .map(|range| SelectionRange::cursor(range.head))
            .collect();
        let heads = Selection::new(heads, selection.primary_index()).expect("one per range");
        let buffer = &mut self.open.buffer;
        if let Some(mark) = buffer.selection(self.window.mark).cloned() {
            self.window
                .keep_mark(self.buffer_id, buffer, mark, self.next_view);
        }
        buffer.attach_view(self.window.mark);
        buffer
            .set_selection(self.window.mark, buffer.version(), heads)
            .map_err(|error| CommandError(error.to_string()))
    }

    /// Asks the editor to act on the open prompt once the command has run.
    pub(crate) fn then(&mut self, then: Then) -> Result<(), CommandError> {
        if !self.prompting {
            return Err(CommandError("There is no prompt".to_owned()));
        }
        self.then = Some(then);
        Ok(())
    }

    pub fn message(&mut self, text: impl Into<String>) {
        let session = self.session;
        self.effects.push(Effect::Message {
            session,
            text: text.into(),
        });
    }
}

/// What a command is run with.
#[derive(Clone, Copy)]
enum Asked<'a> {
    Nothing,
    /// Text being typed.
    Typed(&'a str),
    /// The answer to a prompt the command opened, or was named by, and what the
    /// prompt kept to hand back with it.
    Answer(&'a str, &'a [String]),
    /// Something the core has found that the command is to deal with.
    About(&'a [String]),
    /// Code to evaluate in the command's place.
    Evaluate(&'a str),
    /// Hooks to run, which no command names.
    Hooks(&'a [DueHook]),
    /// What a task came to, for the command that is to have it. Nobody is at the
    /// keyboard for it, so it must not take it.
    Task(&'a [String]),
}

/// Whether doing this would take the keyboard, or what it works on, from the user.
fn takes_over(action: &Action) -> bool {
    matches!(
        action,
        Action::Prompt(_)
            | Action::Open(_)
            | Action::ShowAtLine(_)
            | Action::ShowAtPlace { .. }
            | Action::AskServer { .. }
            | Action::RunLens { .. }
            | Action::AskWaiting
            | Action::Rename { .. }
            | Action::Format { .. }
            | Action::RunAction { .. }
            | Action::ShowSignature
            | Action::FollowLink
            | Action::ShowAtCursor(_)
            | Action::Run(_)
            | Action::Evaluate(_)
            | Action::Menu(_)
            | Action::ReadKey(..)
            | Action::FeedKeys(_)
            | Action::OfferKey(..)
            | Action::AfterKeys(_)
            | Action::Window(_)
            | Action::Tab(_)
            | Action::Workspace(_)
            | Action::ShowPrevious
            | Action::Disconnect(_)
            | Action::OpenBoard(_)
            | Action::WriteTo { .. }
    )
}

/// How a script's command ends the prompt it ran in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    Accept { input: bool },
    Close,
}

/// What a command asks of the open prompt, which needs the whole editor.
#[derive(Clone, Copy)]
pub(crate) enum Then {
    /// Answer with the selected candidate, or with the input as it is.
    Accept { input: bool },
    /// Select the candidate this many further on, going round at the ends.
    Select(isize),
    /// Make the input the selected candidate.
    Insert,
    /// Carry out a search command, which needs the whole editor too.
    Search(SearchOp),
    /// Give the next command this argument.
    Argument(Option<Argument>),
    /// Run what is to run before the buffer is saved, then save it.
    Save { overwrite: bool },
    /// Carry out a completion command.
    Completion(CompletionOp),
    /// Make the changes shown to the user, or drop them.
    Changes { make: bool },
}

/// The command a change is part of, and what it is undone together with.
#[derive(Clone, Copy)]
struct Step<'a> {
    command: &'a str,
    group: u64,
}

/// A write to start.
struct Wanted {
    /// Who asked, and is told how it went.
    session: SessionId,
    /// Whether to replace whatever the file holds.
    overwrite: bool,
    /// The file, if it is not the one the buffer visits.
    to: Option<PathBuf>,
}

/// A write under way.
pub(crate) struct Write {
    buffer: BufferId,
    session: SessionId,
    snapshot: Snapshot,
    /// Who asked to save again meanwhile, and whether to overwrite.
    again: Option<(SessionId, bool)>,
    /// The file being written, if it is not the one the buffer visits: it is to be
    /// visited once written.
    to: Option<PathBuf>,
    /// Reads that found that file before the write was done.
    held: Vec<(RequestId, Loaded)>,
    /// Whether hooks asked for it, so that saving runs none: a hook that saves
    /// would otherwise run for ever.
    quiet: bool,
    /// Whether language servers have been asked about it, and the writing itself
    /// while they have yet to answer.
    asked: bool,
    held_back: Option<Box<Effect>>,
}

/// A read under way, and who is waiting to see the file.
struct Read {
    path: PathBuf,
    waiting: Vec<SessionId>,
    /// The files of buffers killed since the read was asked for.
    outdated: Vec<PathBuf>,
}

/// The folds a buffer may have, for the version of its text they were found in.
type Foldable = (Version, Arc<Vec<(usize, usize)>>);

pub struct Editor {
    registry: Registry,
    keymap: Keymap,
    /// The keymaps by name, which apply only where their names say.
    /// Shared with the scripts that are told of them, and copied only to change.
    keymaps: Arc<BTreeMap<String, Keymap>>,
    /// What the buffer of recent keys holds.
    recent_shown: Option<recent::Shown>,
    hints: Hints,
    modes: Modes,
    rules: display::Rules,
    locks: Locks,
    segments: Vec<Segment>,
    /// What language servers are busy with, by each one's number.
    progress: BTreeMap<u64, String>,
    languages: Languages,
    /// What scripts have asked language servers and not yet been given.
    questions: BTreeMap<RequestId, questions::Question>,
    /// The programs whose output goes into buffers, by the buffer of each.
    processes: BTreeMap<BufferId, processes::Running>,
    /// The debug sessions and breakpoints.
    debugger: debug::Debugger,
    next_process: u64,
    /// Changes servers ask for that wait for files.
    rewrites: Vec<rewrite::Rewrite>,
    /// Changes shown to a user, which wait to be made.
    held: Option<rewrite::Held>,
    /// Changes whose files are being made, renamed or deleted.
    operating: BTreeMap<RequestId, rewrite::Operating>,
    /// Project searches scripts have started, by the number they gave them.
    projects: BTreeMap<u64, projects::Run>,
    /// Replacements that wait for files.
    applying: Vec<projects::Applying>,
    /// The workspaces in order: there is always one.
    workspaces: Vec<Workspace>,
    /// The last workspace given a number.
    next_workspace: u64,
    /// Where a new session starts.
    last_workspace: WorkspaceId,
    locals: Locals,
    /// What each buffer may have folded, for the version of its text it was found in.
    foldable: std::sync::Mutex<BTreeMap<BufferId, Foldable>>,
    /// The commands that read the clipboard before they run.
    pasting: BTreeSet<String>,
    /// Whether any script has a source of completions to ask.
    scripts_complete_words: bool,
    /// The runs of the hooks that follow typing, and how many of each hook's runs in
    /// a row have failed.
    beside: BTreeMap<(&'static str, SessionId), beside::Beside>,
    failures: BTreeMap<&'static str, u8>,
    /// The trees plugins have made, each held by a buffer of no text.
    surfaces: crate::ui::Surfaces,
    decorations: crate::decorate::Decorations,
    style: Style,
    pub(crate) buffers: BTreeMap<BufferId, OpenBuffer>,
    pub(crate) sessions: BTreeMap<SessionId, Session>,
    reads: BTreeMap<RequestId, Read>,
    /// Those of `reads` asked for to restore the workspaces of an earlier run.
    restoring: Vec<RequestId>,
    /// The session of an earlier run, kept to be restored by a command (the setting
    /// `session-restore` is not `always`) until it is restored, forgotten or saved over.
    previous_session: Vec<StoredWorkspace>,
    /// The files being read to revert buffers.
    reverting: BTreeMap<RequestId, revert::Reverting>,
    writes: BTreeMap<RequestId, Write>,
    scratch: BufferId,
    messages: BufferId,
    /// How many of the effects being gathered have had their messages recorded.
    recorded: usize,
    next_buffer: u64,
    /// What each new session is told.
    notice: Option<String>,
    /// What came with the key being handled, for a terminal's program.
    /// shortcut: a key held back while a command runs reaches the program without it,
    /// and its release, which is not held back, is dropped; queue releases with the
    /// presses if a program is seen to stick on one.
    key_press: crate::terminal::KeyPress,
    /// The user's home directory, ending in `/`: what `~` stands for in a file
    /// prompt. The core reads no environment, so whoever runs it says.
    home: Option<String>,
    pub(crate) next_view: u64,
    next_window: u64,
    pub(crate) next_request: u64,
    /// The answers given to each command's prompts.
    /// Whether what is being done was asked for by hooks.
    in_hooks: bool,
    /// The buffer to write once its server has laid it out, for each session that asked.
    save_after_format: BTreeMap<SessionId, BufferId>,
    answers: answers::Answers,
    defaults: answers::Defaults,
    next_group: u64,
    next_ticket: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    /// An editor with an empty buffer, and no commands or keys until it is told of
    /// them.
    pub fn new() -> Self {
        let mut editor = Self {
            registry: Registry::default(),
            keymap: Keymap::default(),
            keymaps: Arc::default(),
            recent_shown: None,
            hints: Hints::default(),
            modes: Modes::default(),
            rules: display::Rules::default(),
            locks: Locks::default(),
            segments: Vec::new(),
            progress: BTreeMap::new(),
            languages: Languages::default(),
            questions: BTreeMap::new(),
            processes: BTreeMap::new(),
            debugger: debug::Debugger::default(),
            next_process: 0,
            rewrites: Vec::new(),
            projects: BTreeMap::new(),
            applying: Vec::new(),
            held: None,
            operating: BTreeMap::new(),
            workspaces: vec![Workspace::first()],
            next_workspace: 0,
            last_workspace: WorkspaceId(0),
            locals: Locals::default(),
            foldable: Default::default(),
            pasting: BTreeSet::new(),
            scripts_complete_words: false,
            beside: BTreeMap::new(),
            failures: BTreeMap::new(),
            surfaces: crate::ui::Surfaces::default(),
            decorations: crate::decorate::Decorations::default(),
            style: Style::default(),
            buffers: BTreeMap::new(),
            sessions: BTreeMap::new(),
            key_press: Default::default(),
            reverting: BTreeMap::new(),
            reads: BTreeMap::new(),
            restoring: Vec::new(),
            previous_session: Vec::new(),
            writes: BTreeMap::new(),
            scratch: BufferId(0),
            messages: BufferId(0),
            recorded: 0,
            next_buffer: 0,
            next_view: 0,
            next_window: 0,
            next_request: 0,
            in_hooks: false,
            save_after_format: BTreeMap::new(),
            answers: answers::Answers::default(),
            defaults: answers::Defaults::default(),
            next_group: 0,
            next_ticket: 0,
            home: None,
            notice: None,
        };
        editor.scratch = editor.add_buffer("*scratch*", None, Text::new(), FileFormat::default());
        editor.messages = editor.add_log(MESSAGES);
        editor
    }

    /// Says where `~` leads in a file prompt. A path that is not absolute, or is
    /// not UTF-8, is not taken.
    pub fn set_home(&mut self, home: &Path) {
        let named = home.to_str().filter(|_| home.is_absolute());
        self.home = named.map(|home| format!("{}/", home.trim_end_matches('/')));
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// For adding commands.
    pub fn registry_mut(&mut self) -> &mut Registry {
        &mut self.registry
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub fn keymap_mut(&mut self) -> &mut Keymap {
        &mut self.keymap
    }

    /// The keymaps other than the global one, by name.
    pub fn keymaps(&self) -> impl Iterator<Item = (&str, &Keymap)> {
        self.keymaps.iter().map(|(name, map)| (name.as_str(), map))
    }

    pub fn session(&self, id: SessionId) -> Option<&Session> {
        self.sessions.get(&id)
    }

    /// The file being read to be shown in a session's window.
    pub fn opening(&self, session: SessionId) -> Option<&Path> {
        self.reads
            .values()
            .find(|read| read.waiting.contains(&session))
            .map(|read| read.path.as_path())
    }

    pub fn buffer(&self, id: BufferId) -> Option<&OpenBuffer> {
        self.buffers.get(&id)
    }

    pub fn buffers(&self) -> impl Iterator<Item = (BufferId, &OpenBuffer)> {
        self.buffers.iter().map(|(&id, buffer)| (id, buffer))
    }

    /// What a language server is busy with, if any says it is.
    pub fn progress(&self) -> Option<&str> {
        self.progress.values().next().map(String::as_str)
    }

    /// The segments of the status line, in the order declared.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The grammar that parses a file of this name, open or not, if it is loaded.
    pub(crate) fn grammar_for(
        &self,
        path: &std::path::Path,
    ) -> Option<&'static vyne_syntax::Language> {
        let name = path.file_name()?.to_str()?;
        let major = self.modes.for_name(name);
        vyne_syntax::language(self.locals.grammar_of(path, major)?)
    }

    /// Each language server declared, as `language-servers` gives them to Scheme, and
    /// what is said of the choice within each group.
    #[must_use]
    pub fn language_server_choice(&self) -> (Arc<Vec<Vec<String>>>, Arc<Vec<String>>) {
        let choice = self.languages.choice();
        (Arc::clone(&choice.servers), Arc::clone(&choice.lines))
    }

    /// The themes and settings clients are to draw with.
    /// The modes scripts have declared.
    pub fn modes(&self) -> &Modes {
        &self.modes
    }

    /// What there is to say of the function whose call is being typed at the cursor,
    /// if anything: its name and a line about it. Nothing while the session is asked
    /// something, searches or has a menu open, or if [`HINT_SETTING`] is off.
    pub fn hint(&self, session: SessionId) -> Option<(&str, &str)> {
        let state = self.sessions.get(&session)?;
        let shown = self.sessions.get(&session);
        let shown = shown.and_then(|state| self.buffers.get(&state.window.buffer));
        let own = shown.and_then(|open| self.locals.of(open).get(HINT_SETTING).copied());
        let value = own.or_else(|| self.style.setting(HINT_SETTING));
        let off = value == Some(&Setting::Bool(false));
        if off || state.prompt.is_some() || state.search.is_some() || state.menu.is_some() {
            return None;
        }
        let open = self.buffers.get(&state.window.buffer)?;
        let mode = open.modes.major.as_deref();
        // Most modes have nothing to show, and their text need not be read.
        let mode = mode.filter(|mode| self.hints.any(mode))?;
        let selection = open.buffer.selection(state.window.view)?;
        let head = selection.primary().head;
        let text = open.buffer.text();
        let from = text.floor_char_boundary(head.saturating_sub(REACH));
        self.hints.find(mode, &text.slice(from..head)?)
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    /// The first line a session's window shows, counted from zero.
    pub fn first_line(&self, session: SessionId) -> Option<usize> {
        self.first_line_of(&self.sessions.get(&session)?.window)
    }

    /// The first line one of a session's windows shows, counted from zero.
    pub fn first_line_of(&self, window: &Window) -> Option<usize> {
        let open = self.buffers.get(&window.buffer)?;
        let buffer = &open.buffer;
        let anchor = buffer.selection(window.anchor)?.primary().head;
        let line = buffer.text().line_of(anchor);
        Some(window.hidden_of(open).shown(line))
    }

    /// The offset in the text at which one of a session's windows starts: where its
    /// first line begins, or a later row of that line if lines are wrapped.
    pub fn top_of(&self, window: &Window) -> Option<usize> {
        let buffer = &self.buffers.get(&window.buffer)?.buffer;
        Some(buffer.selection(window.anchor)?.primary().head)
    }

    /// How many columns apart the tab stops of a window's buffer are.
    pub fn tab_width(&self, window: &Window) -> usize {
        let open = self.buffers.get(&window.buffer);
        open.map_or(TAB_WIDTH, |open| tab_width(&self.locals, &self.style, open))
    }

    /// What the rows after a wrapped line's first keep of its start, if they do: the
    /// buffer's comment string.
    pub fn wrap_keeps(&self, window: &Window) -> Option<&str> {
        let open = self.buffers.get(&window.buffer)?;
        keeps_indent(&self.locals, &self.style, open)
    }

    /// How many columns a window's rows are counted by, if its lines are not each a
    /// row in turn: those it wraps at, or no bound where it only folds lines away.
    pub fn wrapping(&self, window: &Window) -> Option<usize> {
        let open = self.buffers.get(&window.buffer)?;
        rows_of(&self.locals, &self.style, open, window).0
    }

    /// How far into the first line shown a session's window starts, in 65,536ths of a
    /// line's height. A client that cannot show part of a line ignores it.
    pub fn scroll_offset(&self, session: SessionId) -> Option<u16> {
        Some(self.sessions.get(&session)?.window.offset())
    }

    /// What can follow the keys a session has typed of a sequence not yet complete,
    /// by the next key: letters first, then digits, keys that have names, and
    /// punctuation. Each has the command it would run, or if more keys would still be
    /// wanted, the prefix's `+name` if it was given one and `None` if not. Empty
    /// without such keys.
    pub fn continuations(&self, session: SessionId) -> Vec<(Key, Option<&str>)> {
        let Some(state) = self.sessions.get(&session) else {
            return Vec::new();
        };
        let typed = state.pending.as_slice();
        // A menu shows its own keys.
        if typed.is_empty() || state.menu.is_some() {
            return Vec::new();
        }
        let mut found = BTreeMap::new();
        let open = self.buffers.get(&state.window.buffer);
        let maps: Vec<&Keymap> = keymaps_for(state, open, &self.keymaps, &self.keymap).collect();
        for map in &maps {
            for (sequence, command) in map.bindings() {
                let Some(rest) = sequence.strip_prefix(typed) else {
                    continue;
                };
                let Some((&next, after)) = rest.split_first() else {
                    continue;
                };
                // The first keymap that knows a key decides what it does.
                let command = after.is_empty().then_some(command);
                found.entry(next).or_insert(command);
            }
        }
        let mut sequence = typed.to_vec();
        let mut found: Vec<_> = found
            .into_iter()
            .map(|(key, command)| {
                sequence.push(key);
                let command =
                    command.or_else(|| maps.iter().find_map(|map| map.prefix_name(&sequence)));
                sequence.pop();
                (key, command)
            })
            .collect();
        found.sort_by_key(|&(key, _)| hint_order(key));
        found
    }

    /// Takes in an event and returns what the outside world now has to do. Events
    /// naming a session, buffer or request that does not exist are ignored.
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.recorded = 0;
        self.dispatch(event, &mut effects);
        self.want_history(&mut effects);
        self.sync_terminal_sizes(&mut effects);
        self.refresh_prompts(&mut effects);
        self.questions
            .retain(|_, question| self.sessions.contains_key(&question.session));
        self.settle_searches(&mut effects);
        self.settle_preview(&mut effects);
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        for session in sessions {
            self.settle_watches(session);
            self.settle_debug(session, &mut effects);
            self.settle_hooks(session, &mut effects);
            self.settle_tasks(session, &mut effects);
            self.settle_questions(session, &mut effects);
            self.settle_processes(session, &mut effects);
            self.settle_signature(session, &mut effects);
            self.settle_typed(session, &mut effects);
            self.settle_completion(session, &mut effects);
            self.settle_beside(session, &mut effects);
            self.settle_tabs(session);
            self.settle_workspace(session);
        }
        self.record_messages(&mut effects);
        self.settle_syntax(&mut effects);
        self.settle_git(&mut effects);
        self.settle_documents(&mut effects);
        self.settle_recent_keys(&mut effects);
        self.hold_writes(&mut effects);
        self.follow_decorations(&effects);
        self.follow_breakpoints(&effects);
        effects
    }

    /// Holds back the writing of a document until its language servers have had
    /// their say.
    fn hold_writes(&mut self, effects: &mut [Effect]) {
        for effect in effects {
            let Effect::WriteFile { request, .. } = effect else {
                continue;
            };
            let request = *request;
            let Some(write) = self.writes.get_mut(&request) else {
                continue;
            };
            // Servers know a document by the file it visits, not by another that it
            // is written to.
            let theirs = write.to.is_none() && self.languages.is_document(write.buffer);
            if write.asked || !theirs {
                continue;
            }
            let job = DocumentJob::Saving {
                request,
                buffer: write.buffer,
                version: write.snapshot.version,
            };
            write.asked = true;
            let asking = Effect::Document(Box::new(job));
            write.held_back = Some(Box::new(std::mem::replace(effect, asking)));
        }
    }

    /// What language servers say of a buffer, in the order of its text.
    pub fn diagnostics(&self, buffer: BufferId) -> Vec<Cow<'_, Diagnostic>> {
        let open = self.buffers.get(&buffer);
        open.map_or_else(Vec::new, |open| {
            self.languages.diagnostics(buffer, &open.buffer)
        })
    }

    /// What language servers say the parts within a stretch of a buffer are.
    pub fn semantic_tokens(
        &self,
        buffer: BufferId,
        within: Range<usize>,
    ) -> impl Iterator<Item = &Token> {
        let open = self.buffers.get(&buffer).into_iter();
        open.flat_map(move |open| self.languages.tokens(buffer, &open.buffer, within.clone()))
    }

    /// What language servers would write beside the lines of a buffer, if it is to
    /// be shown, in the order of its text.
    pub fn inlay_hints(&self, buffer: BufferId) -> Vec<Cow<'_, InlayHint>> {
        let open = self.buffers.get(&buffer);
        open.map_or_else(Vec::new, |open| self.languages.hints(buffer, &open.buffer))
    }

    /// What language servers offer in a buffer, in the order of its text.
    fn lenses(&self, buffer: BufferId) -> Vec<Cow<'_, Lens>> {
        let open = self.buffers.get(&buffer);
        open.map_or_else(Vec::new, |open| self.languages.lenses(buffer, &open.buffer))
    }

    /// Says which buffers have become documents of language servers, or are no
    /// longer, and brings what those said up to the text.
    fn settle_documents(&mut self, effects: &mut Vec<Effect>) {
        let buffers = &self.buffers;
        self.languages.retain(|id| buffers.contains_key(&id));
        // Working out a buffer's own settings costs more than this is worth where
        // none of them is this one.
        for group in self.languages.group_names() {
            let named = self.style.setting(&format!("{group}-language-server"));
            let named = match named {
                Some(Setting::Text(named)) => named.clone(),
                _ => String::new(),
            };
            let together = format!("{group}-language-servers-together");
            let together = matches!(self.style.setting(&together), Some(Setting::Bool(true)));
            self.languages.set_group(&group, &named, together);
        }
        let local = self.locals.names(LANGUAGE_SERVERS_SETTING);
        let hinting = self.locals.names(INLAY_HINTS_SETTING);
        for (&id, open) in buffers {
            let own = local.then(|| self.locals.of(open));
            let own = own.and_then(|own| own.get(LANGUAGE_SERVERS_SETTING).copied());
            let wanted = own.or_else(|| self.style.setting(LANGUAGE_SERVERS_SETTING));
            let enabled = !matches!(wanted, Some(Setting::Bool(false)));
            let mode = open.modes.major.as_deref();
            let path = open.path.as_deref();
            // As with the servers, a buffer's own setting is only worked out where
            // there is one.
            let own = hinting.then(|| self.locals.of(open));
            let own = own.and_then(|own| own.get(INLAY_HINTS_SETTING).copied());
            let hinted = own.or_else(|| self.style.setting(INLAY_HINTS_SETTING));
            let hinted = matches!(hinted, Some(Setting::Bool(true)));
            let jobs = self
                .languages
                .settle(id, &open.buffer, path, mode, enabled, hinted);
            effects.extend(jobs.map(|job| Effect::Document(Box::new(job))));
        }
    }

    /// Draws with the theme a prompt is on, for as long as it is.
    fn settle_preview(&mut self, effects: &mut Vec<Effect>) {
        let mut prompts = self.sessions.values().filter_map(Session::prompt);
        let tried = prompts.find_map(|prompt| prompt.themes.then(|| prompt.chosen())?);
        if self.style.preview(tried) {
            effects.push(Effect::Restyled);
        }
    }

    fn dispatch(&mut self, event: Event, effects: &mut Vec<Effect>) {
        match event {
            Event::SessionStarted { session, user } => {
                self.start(session, user, effects);
                if let Some(text) = self.notice.clone() {
                    self.greet(session, text, effects);
                }
            }
            Event::SessionEnded { session } => self.end(session, effects),
            Event::Debug { debug, heard } => self.debug_heard(debug, heard, effects),
            Event::TerminalKey {
                session,
                key,
                press,
            } => {
                if press.event == crate::terminal::KeyEvent::Release {
                    self.terminal_release(session, key, press, effects);
                } else {
                    self.key_press = press;
                    self.dispatch(Event::Key { session, key }, effects);
                    self.key_press = Default::default();
                }
            }
            Event::Key { session, key } => {
                // What is shown beside the cursor goes with the next key, and C-g
                // does no more than that.
                let beside = self.shown_at_cursor(session).is_some();
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.hover.beside = None;
                    state.keyed = Some(std::time::Instant::now());
                }
                if beside && key == quit_key() {
                    let text = "Quit".to_owned();
                    effects.push(Effect::Message { session, text });
                    return;
                }
                // C-g does not wait: it is the way out of a script that hangs,
                // and of a file that is slow to open.
                if key == quit_key() {
                    // With nothing else to cancel, it puts a popup away.
                    if self.only_popup_to_quit(session) {
                        self.hide_popup(session);
                        let text = "Quit".to_owned();
                        effects.push(Effect::Message { session, text });
                        return;
                    }
                    if let Some(state) = self.sessions.get_mut(&session) {
                        state.argument = None;
                    }
                    self.cancel_reads(session, effects);
                    let quit = self.quit_script(session, effects)
                        || self.quit_finding(session, effects)
                        || self.quit_pasting(session, effects)
                        || self.quit_listing(session, effects);
                    if quit {
                        return;
                    }
                    // Nor does it run a command to get out of a prompt.
                    if self.close_prompt(session, effects) {
                        if let Some(state) = self.sessions.get_mut(&session) {
                            state.pending.clear();
                            state.echo = None;
                            state.typing = None;
                            state.last = None;
                            state.window.mark_active = false;
                        }
                        effects.push(Effect::Message {
                            session,
                            text: "Quit".to_owned(),
                        });
                        return;
                    }
                    // Nor to get out of a search, which may be taking long.
                    if let Some(state) = self.sessions.get_mut(&session)
                        && state.search.is_some()
                    {
                        state.echo = None;
                        self.quit_search(session, effects);
                        return;
                    }
                }
                self.input(session, Input::Key(key), effects);
            }
            Event::Text { session, text } => {
                self.input(session, Input::Text(text), effects);
            }
            Event::Image { session, path } => self.input(session, Input::Image(path), effects),
            Event::Invoke { session, command } => {
                self.input(session, Input::Invoke(command), effects);
            }
            Event::OpenFile { session, path } => {
                self.input(session, Input::OpenFile(path), effects);
            }
            Event::FileRead { request, result } => self.file_read(request, result, effects),
            Event::DeclareLanguageServers {
                servers,
                forwards,
                settings,
                groups,
            } => {
                for server in servers {
                    self.languages.declare(server);
                }
                for (name, names) in groups {
                    self.languages.declare_group(name, names);
                }
                let mut unknown = Vec::new();
                for (name, forward) in forwards {
                    if !self.languages.forward(&name, forward) {
                        unknown.push(name);
                    }
                }
                for (name, settings) in settings {
                    if !self.languages.set(&name, settings) {
                        unknown.push(name);
                    }
                }
                for name in unknown {
                    let text = format!("there is no language server named {name}");
                    self.log_messages(&[text], effects);
                }
            }
            Event::ServerProgress { server, text } => {
                match text {
                    Some(text) => self.progress.insert(server, crate::status::text(&text)),
                    None => self.progress.remove(&server),
                };
            }
            Event::ProcessOutput {
                buffer,
                process,
                printed,
            } => self.process_output(buffer, process, printed, effects),
            Event::TerminalChanged { .. } => {}
            Event::TerminalPort { buffer, port } => self.terminal_port(buffer, port, effects),
            Event::TerminalCopied { buffer, text } => self.terminal_copied(buffer, text, effects),
            Event::TerminalLink { buffer, url } => self.terminal_link(buffer, url, effects),
            Event::ProcessEnded {
                buffer,
                process,
                end,
            } => self.process_ended(buffer, process, end, effects),
            Event::ServerLog { text } => self.log_of_server(text, effects),
            Event::ServerSaving { request, edit } => self.server_saving(request, edit, effects),
            Event::TypedFormat { session, edit } => self.typed_format(session, edit, effects),
            Event::FilesOperated {
                request,
                done,
                failed,
            } => self.files_operated(request, done, failed, effects),
            Event::ReopenDocument { buffer } => self.languages.decide_again(buffer),
            Event::ServerAnswered { request, answer } => self.answered(request, answer, effects),
            Event::ServerEdit {
                session,
                token,
                command,
                edit,
            } => self.server_edit(session, token, command, edit, effects),
            Event::ServerQuestion {
                session,
                token,
                text,
                titles,
            } => self.server_question(session, token, text, titles, effects),
            Event::CodeLenses {
                buffer,
                server,
                version,
                lenses,
            } => {
                if let Some(open) = self.buffers.get(&buffer) {
                    let text = &open.buffer;
                    self.languages
                        .report_lenses(buffer, text, server, version, lenses);
                }
            }
            Event::InlayHints {
                buffer,
                server,
                version,
                hints,
            } => {
                if let Some(open) = self.buffers.get(&buffer) {
                    let text = &open.buffer;
                    self.languages
                        .report_hints(buffer, text, server, version, hints);
                }
            }
            Event::SemanticTokens {
                buffer,
                server,
                version,
                tokens,
            } => {
                if let Some(open) = self.buffers.get(&buffer) {
                    let text = &open.buffer;
                    self.languages
                        .report_tokens(buffer, text, server, version, tokens);
                }
            }
            Event::SignatureHelp { request, help } => self.signed(request, help, effects),
            Event::Lens {
                session,
                window,
                line,
            } => self.input(session, Input::Lens(window, line), effects),
            Event::Click {
                session,
                window,
                line,
                column,
                add,
            } => self.input(session, Input::Click(window, line, column, add), effects),
            Event::TerminalMouse {
                session,
                window,
                line,
                column,
                action,
            } => self.terminal_mouse(session, window, (line, column), action, effects),
            Event::SurfaceTick => self.surface_tick(effects),
            Event::StatusItem { session, name } => {
                if self.segment_action(&name).is_some() {
                    self.run(session, "status-item-run", Asked::About(&[name]), effects);
                }
            }
            Event::ScriptRestarted => {
                for name in self.surfaces.stop_foreign() {
                    let text = format!("{name} was stopped: the script runtime was restarted");
                    let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
                    effects.extend(sessions.into_iter().map(|session| Effect::Message {
                        session,
                        text: text.clone(),
                    }));
                }
            }
            Event::Ui {
                session,
                window,
                surface,
                element,
                event,
                key,
            } => self.input(
                session,
                Input::Ui(window, surface, element, event, key),
                effects,
            ),
            Event::ClientFolder { session, folder } => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.folder = Some(folder);
                }
            }
            Event::UnopenedDiagnostics {
                server,
                path,
                found,
            } => {
                let of = (path, server);
                match found.is_empty() {
                    true => self.languages.unopened.remove(&of),
                    false => self.languages.unopened.insert(of, found),
                };
                self.diagnostics_changed(true);
            }
            Event::Diagnostics {
                buffer,
                server,
                version,
                diagnostics,
            } => {
                if let Some(open) = self.buffers.get(&buffer) {
                    let text = &open.buffer;
                    self.languages
                        .report(buffer, text, server, version, diagnostics);
                    self.diagnostics_changed(true);
                    // The status line counts them, with no key to ask it to.
                    let sessions = self.sessions.iter();
                    let shown = sessions.filter(|(_, state)| state.window.buffer == buffer);
                    let shown: Vec<SessionId> = shown.map(|(&session, _)| session).collect();
                    for session in shown {
                        self.owe_status(session);
                    }
                }
            }
            Event::FileWritten { request, result } => {
                self.file_written(request, result, effects);
            }
            Event::AutoSave => {
                self.keep_history(effects);
                let buffers: Vec<BufferId> = self.buffers.keys().copied().collect();
                for buffer in buffers {
                    self.keep_copy(buffer, effects);
                }
            }
            Event::Paused => {
                self.paused();
                self.ask_hovers(effects);
                self.ask_highlights(effects);
            }
            Event::DirectoryChanged { path } => self.directory_changed(&path),
            Event::AutoSaved { request, result } => self.auto_saved(request, result, effects),
            Event::HistoryLoaded { result } => self.history_loaded(result, effects),
            Event::DefaultsLoaded { result } => self.defaults_loaded(result, effects),
            Event::DefaultsKept { session, result } => {
                if let Err(error) = result {
                    let text = format!("cannot save the defaults of menus: {error}");
                    effects.push(Effect::Message { session, text });
                }
            }
            Event::DirectoryFound { request, path } => {
                self.directory_found(request, &path, effects);
            }
            Event::FileFound { request, result } => self.file_found(request, result, effects),
            Event::DirectoryMarked { request, changed } => {
                self.directory_marked(request, changed);
            }
            Event::DirectoryListed { request, result } => {
                self.directory_listed(request, result, effects);
            }
            Event::Viewport { session, rows } => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.height = rows.clamp(1, MAX_ROWS);
                    self.arrange(session);
                }
            }
            Event::Columns {
                session,
                window,
                columns,
                margin,
            } => {
                let columns = columns.min(MAX_COLUMNS);
                let state = self.sessions.get_mut(&session);
                let found =
                    state.and_then(|state| state.windows_mut().find(|found| found.id == window));
                if let Some(found) = found {
                    found.margin = margin.min(MAX_COLUMNS);
                    let awaited = found.awaited.take();
                    if found.columns != columns {
                        found.columns = columns;
                        self.in_window(session, window, |editor| editor.follow(session));
                    }
                    if let Some(columns) = awaited {
                        let asked = Some(Size::Cells {
                            lines: None,
                            columns: Some(columns),
                        });
                        self.size_now(session, window, &[Divide::Right], asked);
                    }
                }
            }
            Event::Scroll {
                session,
                window,
                lines,
                offset,
            } => {
                if !self.terminal_scroll(session, window, lines, effects)
                    && !self.surface_scroll(session, window, lines, effects)
                {
                    match window {
                        Some(window) => self.in_window(session, window, |editor| {
                            editor.scroll(session, lines, offset);
                        }),
                        None => self.scroll(session, lines, offset),
                    }
                }
            }
            Event::Choose {
                session,
                number,
                text,
            } => self.input(session, Input::Choose(number, text), effects),
            Event::Tab {
                session,
                window,
                buffer,
                close,
            } => {
                let clicked = Input::Tab(window, buffer, close);
                self.input(session, clicked, effects);
            }
            Event::SwitchWorkspace { session, workspace } => {
                self.input(session, Input::Workspace(workspace), effects);
            }
            Event::RestoreWorkspaces { stored } => self.restore_workspaces(stored, effects),
            Event::Focus { session, window } => {
                self.input(session, Input::Focus(window), effects);
            }
            Event::Divide {
                session,
                window,
                share,
            } => self.divide_windows(session, window, share),
            Event::Float {
                session,
                window,
                width,
                height,
            } => self.size_float(session, window, width, height),
            Event::Width { session, columns } => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.width = columns.min(MAX_COLUMNS);
                }
            }
            Event::Edit {
                buffer,
                transaction,
            } => {
                if let Some(open) = self.buffers.get_mut(&buffer) {
                    let applied = if open.read_only {
                        Err(ApplyError::ReadOnly)
                    } else {
                        open.buffer.apply(transaction)
                    };
                    match applied {
                        Ok(applied) => report(buffer, applied, effects),
                        Err(error) => effects.push(Effect::EditRejected { buffer, error }),
                    }
                }
            }
            Event::Define { definitions } => {
                for definition in definitions {
                    if let Err(error) = self.registry.define(definition) {
                        effects.push(Effect::NotDefined { error });
                    }
                }
            }
            Event::DeclareHints { hints } => {
                for hint in hints {
                    self.hints.declare(hint);
                }
            }
            Event::DeclarePasting { commands } => self.pasting.extend(commands),
            Event::DeclareCompletionSources => self.scripts_complete_words = true,
            Event::ClipboardRead {
                session,
                request,
                text,
            } => self.clipboard_read(session, request, text, effects),
            Event::Drawing {
                session,
                splits,
                floats,
                tabs,
                clipboard,
            } => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.attached = true;
                    state.clipboard = clipboard;
                    state.one_window = !splits;
                    state.floats = floats;
                    // Arranging scrolls to the cursor, so only where lines change.
                    let changed = std::mem::replace(&mut state.tab_lines, tabs) != tabs;
                    if !floats && state.floating().is_some() {
                        self.hide_popup(session);
                    }
                    if changed {
                        self.arrange(session);
                    }
                }
                self.tell_recovered(effects);
            }
            Event::Scaled { session, scaled } => {
                if let Some(state) = self.sessions.get_mut(&session)
                    && std::mem::replace(&mut state.scaled, scaled) != scaled
                {
                    self.arrange(session);
                }
            }
            Event::Advances { session, fonts } => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.fonts = measured(fonts);
                    self.follow(session);
                }
            }
            Event::Completed { request, result } => self.completed(request, result, effects),
            Event::ServerPlaces { session, places } => {
                self.show_places(session, places, effects);
            }
            Event::ProjectSymbols { request, symbols } => {
                self.project_searched(request, symbols);
            }
            Event::ServerCompletions { request, answer } => {
                self.server_completes(request, answer, effects);
            }
            Event::ServerExplained {
                request,
                documentation,
                also,
            } => self.explained(request, documentation, also),
            Event::TaskFinished {
                session,
                command,
                name,
                result,
            } => {
                self.owe_status(session);
                let Some(state) = self.sessions.get_mut(&session) else {
                    return;
                };
                match result {
                    // Run when the session is free: see `settle_tasks`.
                    Ok(data) => state.finished.push_back((command, data)),
                    Err(error) => {
                        let text = format!("task {name} failed: {error}");
                        effects.push(Effect::Message { session, text });
                    }
                }
            }
            Event::DeclareRules { changes } => {
                for change in changes {
                    self.rules.apply(change);
                }
            }
            Event::DeclareSegments { changes } => {
                for change in changes {
                    // What it read before is not what it reads now.
                    for open in self.buffers.values_mut() {
                        open.segments.remove(change.name());
                    }
                    crate::status::apply(&mut self.segments, change);
                }
                let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
                for session in sessions {
                    self.owe_status(session);
                }
            }
            Event::DeclareLocks { changes } => {
                for change in changes {
                    self.locks.apply(change);
                }
            }
            Event::MatchLines { name, lines } => {
                let request = RequestId(self.next_request + 1);
                if let Some(lines) = self.locks.ask(&name, lines, request) {
                    self.next_request = request.0;
                    effects.push(Effect::MatchLines {
                        request,
                        name,
                        lines,
                    });
                }
            }
            Event::Matched { request, result } => {
                let mut prompts = self.sessions.values();
                let styled = prompts.any(|state| {
                    let prompt = state.prompt.as_ref();
                    prompt.is_some_and(|prompt| prompt.asked_style(request))
                });
                if styled {
                    self.style_matched(request, result, effects);
                } else if let Some((name, why)) = self.locks.answered(request, result) {
                    let text = format!("removed the font lock rule {name}: {why}");
                    for &session in self.sessions.keys() {
                        let text = text.clone();
                        effects.push(Effect::Message { session, text });
                    }
                }
            }
            Event::DeclareLocals { changes } => {
                for change in changes {
                    self.locals.apply(change);
                }
            }
            Event::DeclareModes { changes } => {
                let mut rechoose = false;
                for change in changes {
                    rechoose |= self.modes.apply(change);
                }
                if rechoose {
                    let buffers: Vec<BufferId> = self.buffers.keys().copied().collect();
                    for buffer in buffers {
                        self.choose_mode(buffer);
                    }
                }
            }
            Event::Parsed {
                request,
                buffer,
                tree,
            } => {
                if let Some(open) = self.buffers.get_mut(&buffer) {
                    open.parsing.arrived(&open.buffer, request, tree);
                }
            }
            Event::GitRead {
                request,
                buffer,
                file,
            } => self.git_read(request, buffer, file),
            Event::Compared {
                request,
                buffer,
                changes,
            } => self.git_compared(request, buffer, changes),
            Event::GitChanged { path } => self.git_changed(&path),
            Event::Searched {
                session,
                request,
                report,
            } => self.searched(session, request, report, effects),
            Event::ProjectSearched { id, report } => self.project_found(id, report, effects),
            Event::Told { sessions, text } => {
                if sessions.is_empty() {
                    self.log_messages(std::slice::from_ref(&text), effects);
                }
                let told = sessions.into_iter().map(|session| Effect::Message {
                    session,
                    text: text.clone(),
                });
                effects.extend(told);
            }
            Event::Notice { text } => {
                let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
                for session in sessions {
                    self.greet(session, text.clone(), effects);
                }
                self.notice = Some(text);
            }
            Event::Restyle { changes } => {
                let tabbed = self.tab_lines_wanted();
                let mut restyled = false;
                for change in changes {
                    restyled |= self.style.apply(change);
                }
                if restyled {
                    effects.push(Effect::Restyled);
                }
                // A setting may give windows tab lines, or take them away.
                if self.tab_lines_wanted() != tabbed {
                    let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
                    for session in sessions {
                        self.arrange(session);
                    }
                }
            }
            Event::Undefine { names } => {
                for name in names {
                    self.registry.remove(&name);
                }
            }
            Event::Bind { bindings } => {
                for Binding {
                    keymap,
                    keys,
                    command,
                } in bindings
                {
                    let map = match keymap {
                        Some(name) => Arc::make_mut(&mut self.keymaps).entry(name).or_default(),
                        None => &mut self.keymap,
                    };
                    // No command takes the binding back.
                    let done = match command.is_empty() {
                        true => map.unbind(&keys),
                        false => map.bind(&keys, command),
                    };
                    if let Err(error) = done {
                        effects.push(Effect::NotBound { error });
                    }
                }
            }
            Event::ScriptDone { ticket, result } => {
                self.script_done(ticket, result, effects);
            }
        }
    }

    /// Puts each message among the effects not yet recorded in its session's message
    /// area and in the messages buffer, and each refused declaration in the buffer.
    fn record_messages(&mut self, effects: &mut Vec<Effect>) {
        let mut said = Vec::new();
        for effect in &mut effects[self.recorded..] {
            match effect {
                Effect::Message { session, text } => {
                    text.truncate(text.floor_char_boundary(MESSAGE_BYTES));
                    if let Some(state) = self.sessions.get_mut(session) {
                        state.echo = Some(text.clone());
                    }
                    said.push(text.clone());
                }
                Effect::NotDefined { error } => said.push(error.to_string()),
                Effect::NotBound { error } => said.push(error.to_string()),
                _ => {}
            }
        }
        // What several sessions are told at once is kept once.
        said.dedup();
        if !said.is_empty() {
            self.log_messages(&said, effects);
        }
        self.recorded = effects.len();
    }

    /// Adds lines to the messages buffer.
    fn log_messages(&mut self, said: &[String], effects: &mut Vec<Effect>) {
        self.log_to(self.messages, said, effects);
    }

    /// Adds a line to what language servers have logged, which is a buffer from the
    /// first one on.
    fn log_of_server(&mut self, mut text: String, effects: &mut Vec<Effect>) {
        text.truncate(text.floor_char_boundary(MESSAGE_BYTES));
        let mut all = self.buffers.iter();
        let found = all.find(|(_, open)| open.read_only && open.name == SERVER_LOG);
        let id = match found {
            Some((&id, _)) => id,
            None => self.add_log(SERVER_LOG),
        };
        self.log_to(id, &[text], effects);
    }

    /// Adds lines to a log, dropping the oldest beyond its limit. A window whose
    /// cursor is at the end stays there.
    fn log_to(&mut self, id: BufferId, said: &[String], effects: &mut Vec<Effect>) {
        let format = self.buffers[&id].buffer.format();
        let mut added = String::new();
        for text in said {
            added.push_str(&as_stored(text, format));
            added.push('\n');
        }
        let end = self.buffers[&id].buffer.text().len();
        // Every message ends its line, so the last line is empty.
        let too_many = |text: &Text| {
            let kept = text.line_count() - 1;
            match kept > MESSAGE_LINES {
                true => text.line_range(kept - MESSAGE_LINES).start,
                false => 0,
            }
        };
        self.extend_log(id, end, added, too_many, effects);
    }

    /// Puts more in a log in place of what it holds from `from` on, then takes from
    /// its start what `cut` says is too much, and returns how much that was. Which
    /// windows go to the end is the log's `following`.
    fn extend_log(
        &mut self,
        id: BufferId,
        from: usize,
        added: String,
        cut: impl FnOnce(&Text) -> usize,
        effects: &mut Vec<Effect>,
    ) -> usize {
        let open = self.buffers.get_mut(&id).expect("the log is there");
        let following = open.following;
        let buffer = &mut open.buffer;
        let end = buffer.text().len();
        // The windows to go to the end, and, where the log is not followed, those whose
        // cursor was at it, which adding there is not to carry along.
        let mut followers = Vec::new();
        let mut stayers = Vec::new();
        for (&session, state) in &self.sessions {
            for window in state.windows().filter(|window| window.buffer == id) {
                let selection = buffer.selection(window.view);
                let at_end = selection.is_some_and(|selection| selection.primary().head == end);
                match following {
                    Some(true) => followers.push((session, window.id, window.view)),
                    None if at_end => followers.push((session, window.id, window.view)),
                    Some(false) if at_end => stayers.push(window.view),
                    Some(false) | None => {}
                }
            }
        }

        let apply = |buffer: &mut Buffer, changes, effects: &mut Vec<Effect>| {
            let origin = Origin::from(Author::Task("messages".to_owned()));
            let transaction = Transaction::new(buffer.version(), changes, origin);
            let applied = buffer
                .apply(transaction)
                .expect("a change made for the text as it is fits");
            report(id, applied, effects);
        };
        // Where the old end is once what was added has replaced what was from `from`.
        let old_end = end.min(from + added.len());
        let changes = ChangeSet::replace(from..end, added).expect("within the text");
        apply(buffer, changes, effects);
        let cut = cut(buffer.text());
        if cut > 0 {
            let changes = ChangeSet::new([Edit::new(0..cut, "")]).expect("one edit");
            apply(buffer, changes, effects);
        }
        buffer.mark_saved(&buffer.snapshot());
        let stayed = buffer
            .text()
            .floor_char_boundary(old_end.saturating_sub(cut));
        for view in stayers {
            buffer
                .set_selection(view, buffer.version(), Selection::cursor(stayed))
                .expect("where it was is within the text");
        }
        // Other windows stay where they were scrolled to.
        self.put_at_end(id, followers);
        cut
    }

    /// Puts the cursor of these windows of a log at its end and keeps it in sight.
    fn put_at_end(&mut self, id: BufferId, windows: Vec<(SessionId, WindowId, ViewId)>) {
        let buffer = &mut self.buffers.get_mut(&id).expect("the log is there").buffer;
        let end = buffer.text().len();
        for &(_, _, view) in &windows {
            buffer
                .set_selection(view, buffer.version(), Selection::cursor(end))
                .expect("the end is within the text");
        }
        for (session, window, _) in windows {
            self.in_window(session, window, |editor| editor.follow(session));
        }
    }

    /// Turns follow mode of a log on or off, marks its status line while it is off, and
    /// says which it is now.
    fn toggle_following(&mut self, name: &str) -> Result<String, String> {
        let found = self
            .buffers
            .iter_mut()
            .find(|(_, open)| open.name == name && open.read_only && open.path.is_none());
        let Some((&id, open)) = found else {
            return Err(format!("{name} has no output to follow"));
        };
        let on = open.following != Some(true);
        open.following = Some(on);
        let mark = if on { "" } else { "not following" };
        open.set_segment("follow", &[(mark.to_owned(), "warning".to_owned())]);
        if !on {
            return Ok(format!("Not following the output of {name}"));
        }
        let windows = self.sessions.iter().flat_map(|(&session, state)| {
            state
                .windows()
                .filter(|window| window.buffer == id)
                .map(move |window| (session, window.id, window.view))
        });
        let windows = windows.collect();
        self.put_at_end(id, windows);
        Ok(format!("Following the output of {name}"))
    }

    /// Whether a key that nothing is bound to types its character: into a prompt,
    /// or into a buffer whose `self-insert` is not off.
    fn self_inserts(&self, session: SessionId) -> bool {
        self.sessions.get(&session).is_none_or(|state| {
            let open = self.buffers.get(&state.window.buffer);
            state.prompt.is_some()
                || open.is_none_or(|open| {
                    let own = self.locals.of(open);
                    let held = own.get(SELF_INSERT_SETTING).copied();
                    let held = held.or_else(|| self.style.setting(SELF_INSERT_SETTING));
                    !matches!(held, Some(&Setting::Bool(false)))
                })
        })
    }

    /// Takes a session's input now, or after the script it is waiting for.
    fn input(&mut self, session: SessionId, input: Input, effects: &mut Vec<Effect>) {
        // So that nothing said before this input outlasts it in the message area.
        self.record_messages(effects);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.blocked() {
            state.waiting.push_back(input);
            return;
        }
        // A character that came as text, as a dead key's does, is its key where
        // keys are commands, so that it does not type.
        let input = match input {
            Input::Text(text) if state.search.is_none() && !self.self_inserts(session) => {
                let mut characters = text.chars();
                match (characters.next(), characters.next()) {
                    (Some(c), None) => Input::Key(Key::new(KeyCode::Char(c))),
                    _ => Input::Text(text),
                }
            }
            other => other,
        };
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // What was said is over once the user goes on. A command still to run for an
        // earlier one is not the user going on, nor is a client opening the file it
        // was started with or showing the start screen, which would hide what a
        // session is told on attaching.
        let kept = match &input {
            Input::Next(..) | Input::Evaluate(..) | Input::Places(_) | Input::Question(..) => true,
            Input::OpenFile(_) => state.echo == state.greeting,
            Input::Invoke(command) if command == "start-screen-at-start" => {
                state.echo == state.greeting
            }
            Input::Key(_)
            | Input::Fed(_)
            | Input::Text(_)
            | Input::Invoke(_)
            | Input::Focus(_)
            | Input::Tab(..)
            | Input::Workspace(_)
            | Input::Lens(..)
            | Input::Click(..)
            | Input::Ui(..)
            | Input::Choose(..)
            | Input::Image(_) => false,
        };
        if !kept {
            state.echo = None;
        }
        // The user, not the editor or a script, is doing something.
        if !matches!(
            input,
            Input::Next(..) | Input::Evaluate(..) | Input::Places(_) | Input::Question(..)
        ) {
            state.hook_runs = 0;
            state.typed = true;
            state.keys.replaying = matches!(input, Input::Fed(_));
            if !matches!(input, Input::Key(_) | Input::Fed(_)) {
                state.offered = None;
            }
            if !state.keys.replaying {
                state.fed = 0;
            }
        }
        // A search takes typed text, and ends for anything else that is not its own.
        if state.search.is_some() {
            match &input {
                // What a server says does not end a search, and is dropped for one.
                Input::Key(_) | Input::Fed(_) | Input::Places(_) | Input::Question(..) => {}
                Input::Text(text) => {
                    state.pending.clear();
                    self.search_for(session, text, effects);
                    return;
                }
                Input::Invoke(command) | Input::Next(command, _)
                    if self.registry.searching(command) => {}
                Input::Invoke(_)
                | Input::Next(..)
                | Input::Evaluate(..)
                | Input::OpenFile(_)
                | Input::Focus(_)
                | Input::Tab(..)
                | Input::Workspace(_)
                | Input::Lens(..)
                | Input::Click(..)
                | Input::Ui(..)
                | Input::Choose(..)
                | Input::Image(_) => {
                    self.finish_search(session, effects);
                }
            }
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        match input {
            Input::Key(key) => {
                state.keys.count += 1;
                state.keys.recent.push_back(key);
                if state.keys.recent.len() > KEPT_KEYS {
                    state.keys.recent.pop_front();
                }
                self.key(session, key, effects);
            }
            Input::Fed(key) => self.key(session, key, effects),
            Input::Focus(window) => self.focus_window(session, window),
            Input::Places(places) => self.go_to_places(session, places, effects),
            Input::Question(token, text, titles) => {
                self.put_question(session, token, text, titles, effects);
            }
            Input::Lens(window, line) => {
                self.focus_window(session, window);
                // A prompt keeps the keyboard, and a window gone takes no click.
                let state = self.sessions.get_mut(&session);
                let there =
                    |state: &&mut Session| state.window.id == window && state.prompt.is_none();
                let Some(state) = state.filter(there) else {
                    return;
                };
                state.menu = None;
                state.pending.clear();
                state.reading = None;
                let buffer = state.window.buffer;
                // A row a plugin put above the line, with a command, unless a language
                // server offers something there.
                let above = self.decorations(buffer).iter().find(|one| {
                    one.kind == crate::decorate::Kind::Above
                        && one.line == line as usize
                        && !one.command.is_empty()
                });
                if let Some(command) = above.map(|one| one.command.clone())
                    && !self.lenses_shown(buffer).iter().any(|one| {
                        self.buffer(buffer).is_some_and(|open| {
                            open.buffer().text().line_of(one.offset) == line as usize
                        })
                    })
                {
                    self.run(session, &command, Asked::Nothing, effects);
                    return;
                }
                let line = [line.to_string()];
                self.run(session, RUN_LENS, Asked::About(&line), effects);
            }
            Input::Click(window, line, column, add) => {
                self.focus_window(session, window);
                // In a terminal the place is a row and a column of cells.
                if self.terminal_click(session, line, column, effects) {
                    return;
                }
                self.click_text(session, window, (line, column), add);
                if add {
                    return;
                }
                let shown = self
                    .sessions
                    .get(&session)
                    .filter(|state| state.window.id == window);
                let open = shown.and_then(|state| self.buffers.get(&state.window.buffer));
                // A link the editor wrote runs the command it was given.
                let read_only = open.is_some_and(|open| open.read_only);
                if !self.follow_link(session, effects)
                    && read_only
                    && self.registry.get(CLICK_LINK).is_some()
                {
                    self.run(session, CLICK_LINK, Asked::Nothing, effects);
                }
            }
            Input::Ui(window, surface, element, event, key) => {
                self.focus_window(session, window);
                self.surface_used(session, surface, element, &event, &key, effects);
            }
            Input::Tab(window, buffer, close) => {
                self.click_tab(session, window, buffer, close, effects);
            }
            Input::Workspace(id) => {
                // A question asked in one workspace is not left open over another.
                self.close_prompt(session, effects);
                self.switch_workspace(session, id, effects);
            }
            Input::Image(path) => self.surface_image(session, path, effects),
            Input::Choose(number, text) => {
                // Against the input as it is, which may have changed while this
                // waited.
                self.refresh_prompts(effects);
                let Some(state) = self.sessions.get_mut(&session) else {
                    return;
                };
                let prompt = state.prompt.as_mut();
                if !prompt.is_some_and(|prompt| prompt.select_shown(number, &text)) {
                    return;
                }
                state.menu = None;
                state.pending.clear();
                state.reading = None;
                // As RET would, so that what a user has made of that command counts.
                self.run(session, MINIBUFFER_ACCEPT, Asked::Nothing, effects);
            }
            Input::Text(text) => {
                // A menu takes a character that came as text for its key.
                let mut characters = text.chars();
                if state.menu.is_some()
                    && let (Some(c), None) = (characters.next(), characters.next())
                {
                    self.key(session, Key::new(KeyCode::Char(c)), effects);
                    return;
                }
                state.menu = None;
                state.pending.clear();
                state.reading = None;
                // Text pasted or entered as a whole goes in a focused field of a form.
                if state.search.is_none() && self.surface_paste(session, &text, effects) {
                    return;
                }
                let Some(state) = self.sessions.get_mut(&session) else {
                    return;
                };
                // Text an input method made, for the program of a terminal.
                if state.prompt.is_none() && state.search.is_none() {
                    let buffer = state.window.buffer;
                    let live = self
                        .processes
                        .get(&buffer)
                        .is_some_and(|r| r.terminal.is_some() && !r.ended);
                    if live {
                        effects.push(Effect::Terminal(TerminalJob::Type { buffer, text }));
                        return;
                    }
                }
                let Some(state) = self.sessions.get(&session) else {
                    return;
                };
                // A prompt's input is one line.
                let text = match state.prompt {
                    Some(_) => text.replace("\r\n", " ").replace(['\r', '\n'], " "),
                    None => text,
                };
                self.run(session, SELF_INSERT, Asked::Typed(&text), effects);
            }
            Input::Invoke(command) => {
                state.menu = None;
                state.pending.clear();
                state.reading = None;
                self.run(session, &command, Asked::Nothing, effects);
            }
            Input::Next(command, argument) => {
                state.pending.clear();
                state.argument = argument;
                self.run(session, &command, Asked::Nothing, effects);
            }
            Input::Evaluate(command, code) => {
                state.pending.clear();
                self.run(session, &command, Asked::Evaluate(&code), effects);
            }
            Input::OpenFile(path) => {
                state.menu = None;
                state.last = None;
                state.argument = None;
                self.open(session, path, (false, None, false), effects);
            }
        }
    }

    /// Has keys taken next, as if typed, unless scripts have fed too many since the
    /// user typed one: keys that feed themselves would never end.
    fn feed(&mut self, session: SessionId, keys: Vec<Key>, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.fed = state.fed.saturating_add(keys.len());
        if state.fed > FED_KEYS {
            state
                .waiting
                .retain(|input| !matches!(input, Input::Fed(_)));
            let text = "Stopped replaying keys, which went on too long".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        }
        for key in keys.into_iter().rev() {
            state.waiting.push_front(Input::Fed(key));
        }
    }

    /// Gives up on a session's script, if it has one, along with what waited for it.
    fn quit_script(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> bool {
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        let Some(running) = state.running.take() else {
            return false;
        };
        state.waiting.clear();
        // Quitting ends selecting, here as when it runs a command.
        state.window.mark_active = false;
        if let Some(prompt) = &mut state.prompt {
            prompt.window.mark_active = false;
        }
        effects.push(Effect::InterruptScript {
            ticket: running.ticket,
        });
        effects.push(Effect::Message {
            session,
            text: "Quit".to_owned(),
        });
        true
    }

    fn script_done(
        &mut self,
        ticket: Ticket,
        result: Result<ScriptOutcome, String>,
        effects: &mut Vec<Effect>,
    ) {
        if self.beside_done(ticket, &result, effects) {
            return;
        }
        let found = self.sessions.iter_mut().find(|(_, state)| {
            state
                .running
                .as_ref()
                .is_some_and(|running| running.ticket == ticket)
        });
        let Some((&session, state)) = found else {
            return;
        };
        let running = state.running.take().expect("it was just found");
        let save = running.save.map(|overwrite| (running.buffer, overwrite));
        // What hooks have the editor do runs none before saving, or it might go
        // round without end.
        self.in_hooks = running.from_hooks || running.command == RUN_HOOKS;
        // Neither hooks nor what tasks bring back are commands the user gave.
        let asked = (!self.in_hooks && !running.background).then(|| running.command.clone());
        match result {
            Ok(outcome) => self.finish_script(session, running, outcome, effects),
            Err(text) => effects.push(Effect::Message { session, text }),
        }
        self.in_hooks = false;
        if let Some(command) = asked {
            self.note_command(session, &command);
        }
        // Whether or not they succeeded: what failed has changed nothing.
        if let Some((buffer, overwrite)) = save {
            self.save_buffer(session, buffer, overwrite, effects);
        }
        self.take_waiting(session, effects);
    }

    /// Runs the hook due before a save of a buffer and saves it once that has run. If
    /// the session has gone on to something else, or the buffer is not the one it is
    /// looking at, the buffer is saved at once.
    fn save_after_hooks(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        overwrite: bool,
        effects: &mut Vec<Effect>,
    ) {
        let free = self.sessions.get(&session).is_some_and(|state| {
            !state.blocked() && state.prompt.is_none() && state.window.buffer == buffer
        });
        if !free {
            self.save_buffer(session, buffer, overwrite, effects);
            return;
        }
        let hooks = [DueHook::plain(BEFORE_SAVE_HOOK)];
        self.run(session, RUN_HOOKS, Asked::Hooks(&hooks), effects);
        let state = self.sessions.get_mut(&session);
        match state.and_then(|state| state.running.as_mut()) {
            Some(running) => running.save = Some(overwrite),
            _ => self.save_buffer(session, buffer, overwrite, effects),
        }
    }

    /// Takes up what waited, until something has to be waited for again.
    pub(crate) fn take_waiting(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        loop {
            // Before the input, which may be meant for what the hooks set up.
            self.settle_hooks(session, effects);
            let Some(state) = self.sessions.get_mut(&session) else {
                return;
            };
            if state.blocked() {
                return;
            }
            let Some(input) = state.waiting.pop_front() else {
                return;
            };
            self.input(session, input, effects);
        }
    }

    /// Brings the syntax trees of the buffers in sight up to their text, and asks
    /// for them to be parsed again where it has changed.
    fn settle_syntax(&mut self, effects: &mut Vec<Effect>) {
        let windows = self.sessions.values().flat_map(Session::windows);
        let shown: BTreeSet<BufferId> = windows.map(|window| window.buffer).collect();
        for id in shown {
            let Some(open) = self.buffers.get_mut(&id) else {
                continue;
            };
            let language = grammar(&self.locals, &self.style, open);
            let request = RequestId(self.next_request + 1);
            let job = open.parsing.settle(&open.buffer, language, request, id);
            if let Some(job) = job {
                self.next_request += 1;
                effects.push(Effect::Parse(Box::new(job)));
            }
        }
    }

    /// Ends the searches of windows that have turned to other buffers, and brings the
    /// rest up to date with their text.
    fn settle_searches(&mut self, effects: &mut Vec<Effect>) {
        let left: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| {
                let search = state.search.as_ref();
                search.is_some_and(|search| search.buffer != state.window.buffer)
            })
            .map(|(&session, _)| session)
            .collect();
        for session in left {
            self.end_search(session, effects);
            self.take_waiting(session, effects);
        }
        self.refresh_searches(effects);
    }

    /// Makes a script's changes, as the session's user, and does what it asked.
    fn finish_script(
        &mut self,
        session: SessionId,
        running: Running,
        outcome: ScriptOutcome,
        effects: &mut Vec<Effect>,
    ) {
        let Running {
            ticket: _,
            command,
            buffer: buffer_id,
            base,
            group,
            argument,
            killed,
            background: running_in_background,
            save: _,
            from_hooks: _,
            started: _,
            limited: _,
        } = running;
        let state = self
            .sessions
            .get_mut(&session)
            .expect("the session was found by its script");
        // The command ran in the prompt's input, or in a buffer.
        let log = self.messages;
        let (open, window) = match &mut state.prompt {
            Some(prompt) if prompt.window.buffer == buffer_id => {
                (&mut prompt.open, &mut prompt.window)
            }
            _ => match self.buffers.get_mut(&buffer_id) {
                Some(open) => (open, &mut state.window),
                None => {
                    let gone = if killed {
                        "its buffer was killed"
                    } else {
                        "its prompt has closed"
                    };
                    let text = format!("{command} did nothing: {gone}");
                    effects.push(Effect::Message { session, text });
                    return;
                }
            },
        };
        let prompting = open.private;
        let mut group = group;
        let ScriptOutcome {
            changes,
            selection,
            mark,
            mark_active,
            push_mark,
            messages,
            actions,
            edit_read_only,
        } = outcome;
        let allowed = edit_read_only && !prompting && buffer_id != log;
        // Hooks that did no more than say something leave the window where it was
        // scrolled to meanwhile.
        let untouched =
            self.in_hooks && changes.is_empty() && selection.is_none() && actions.is_empty();
        if open.read_only && !allowed && !changes.is_empty() {
            effects.push(Effect::Message {
                session,
                text: format!("{command} did nothing: {}", ApplyError::ReadOnly),
            });
            return;
        }
        // Whether the command opens an undo step to be held, or ends one.
        let join = actions.iter().rev().find_map(|action| match action {
            Action::JoinUndo(on) => Some(*on),
            _ => None,
        });
        if join == Some(true) && state.joined.is_none_or(|(at, _)| at != buffer_id) {
            group |= HELD;
            state.joined = Some((buffer_id, group));
        }
        if join == Some(false) {
            state.joined = None;
        }
        if !changes.is_empty() || selection.is_some() || mark.is_some() {
            // Changing the text ends selecting from the mark, unless the command
            // says otherwise below.
            let changed = !changes.is_empty();
            // The buffer learns of the view of the marks with the first of them.
            let unmarked = open.buffer.selection(window.mark).is_none();
            let kept = (push_mark && mark.is_some())
                .then(|| open.buffer.selection(window.mark).cloned())
                .flatten();
            if mark.is_some() {
                open.buffer.attach_view(window.mark);
            }
            // Others may have changed the buffer since the script was given it.
            let transaction = Transaction {
                view: Some(window.view),
                selection,
                mark: mark.map(|mark| (window.mark, mark)),
                group: Some(group),
                ..Transaction::new(
                    base,
                    changes,
                    Origin::from(Author::User(state.user)).via(command.clone()),
                )
            };
            match open.buffer.apply(transaction) {
                Ok(applied) => {
                    // What the user may not type in is never left to be saved.
                    if open.read_only && changed {
                        open.buffer.mark_saved(&open.buffer.snapshot());
                    }
                    // The window may have turned to another buffer, where selecting
                    // is its own affair.
                    if changed && window.buffer == buffer_id {
                        window.mark_active = false;
                    }
                    if let Some(kept) = kept {
                        let kept = kept.map(&applied.changes, Assoc::Before);
                        window.keep_mark(buffer_id, &mut open.buffer, kept, &mut self.next_view);
                    }
                    if !prompting {
                        report(buffer_id, applied, effects);
                    }
                }
                Err(error) => {
                    if unmarked {
                        open.buffer.detach_view(window.mark);
                    }
                    effects.push(Effect::Message {
                        session,
                        text: format!("{command} did nothing: {error}"),
                    });
                    return;
                }
            }
        }
        if let Some(active) = mark_active
            && window.buffer == buffer_id
        {
            window.mark_active = active;
        }
        for text in messages {
            effects.push(Effect::Message { session, text });
        }
        // The buffer may no longer be the one the window shows.
        // What needs the whole editor comes after the rest.
        let (mut shown, mut asked, mut opened, mut next) = (None, None, None, None);
        let mut folding = Vec::new();
        let mut revert = false;
        let mut at_line = None;
        let mut question = None;
        let mut signature = false;
        let mut at_cursor = None;
        let mut follow = false;
        let mut rewriting = None;
        let mut preview = false;
        let mut evaluate = None;
        let mut cursor_row = None;
        let (mut texts, mut back, mut reading) = (Vec::new(), false, None);
        let mut offered = None;
        let mut surfaces = Vec::new();
        let mut watches = Vec::new();
        let (mut programs, mut signals) = (Vec::new(), Vec::new());
        let mut debugging = Vec::new();
        let mut toggles = Vec::new();
        let mut panels = Vec::new();
        let mut beside = false;
        let mut writes = Vec::new();
        let mut prompts = Vec::new();
        let mut menu = None;
        let mut windows = Vec::new();
        let mut tabbed = Vec::new();
        let mut spaces = Vec::new();
        let mut matched = Vec::new();
        let (mut of_buffers, mut kept) = (Vec::new(), Vec::new());
        let mut target = None;
        let (mut choice, mut ending) = (None, None);
        let (mut matching_style, mut history_order) = (None, None);
        let mut preview_themes = false;
        let mut count_matches = None;
        let (mut any_input, mut suggests) = (false, false);
        let mut searching = false;
        let mut marked = None;
        let mut forget = false;
        // Whether text has been killed or copied, for the clipboard to have.
        let mut copied = false;
        let (mut remembered, mut saved) = (Vec::new(), Vec::new());
        // Minor modes of other buffers, and keys to be taken next.
        let (mut modes_of, mut states_of, mut feed) = (Vec::new(), Vec::new(), Vec::new());
        let mut after_keys = None;
        let mut renamed = Vec::new();
        let mut projecting = Vec::new();
        // Whether the buffer is to be saved after what runs before saving.
        let mut save_later = None;
        let mut refused = false;
        // Requests numbered after this are made for this outcome.
        let earlier = self.next_request;
        for action in actions {
            // What would take the keyboard is not for a task's command to do.
            if running_in_background && takes_over(&action) {
                if !refused {
                    let text = format!(
                        "{command}: a task's command cannot ask, open, move between windows or run another command"
                    );
                    effects.push(Effect::Message { session, text });
                    refused = true;
                }
                continue;
            }
            let action = match action {
                Action::SaveBuffer(_) | Action::RevertBuffer(_) | Action::KillBuffer { .. } => {
                    of_buffers.push(action);
                    continue;
                }
                Action::PromptData(data) => {
                    kept = data;
                    continue;
                }
                Action::SetText {
                    name,
                    text,
                    links,
                    follows,
                    faces,
                    keep_lines,
                    line,
                } => {
                    texts.push((name, text, (links, follows, faces), keep_lines, line));
                    continue;
                }
                Action::Watch { name, paths } => {
                    watches.push((name, paths));
                    continue;
                }
                Action::StartProcess(program) => {
                    programs.push(program);
                    continue;
                }
                Action::SignalProcess { buffer, signal } => {
                    signals.push((buffer, signal));
                    continue;
                }
                Action::WriteProcess { buffer, text, echo } => {
                    writes.push((buffer, text, echo));
                    continue;
                }
                Action::TerminalPrompt { buffer, forward } => {
                    prompts.push((buffer, forward));
                    continue;
                }
                Action::SetSegment { name, spans } => {
                    open.set_segment(&name, &spans);
                    continue;
                }
                Action::SetKeyRow(keys) => {
                    open.set_key_row(&keys);
                    continue;
                }
                Action::ToggleFollow(name) => {
                    toggles.push(name);
                    continue;
                }
                Action::ToggleBottomPanel(names) => {
                    panels.push(names);
                    continue;
                }
                Action::Ui(action) => {
                    surfaces.push(action);
                    continue;
                }
                Action::SetMarker { name, position } => {
                    if let Err(text) = open.set_marker(name, position, &mut self.next_view) {
                        effects.push(Effect::Message { session, text });
                    }
                    continue;
                }
                Action::SetReadOnly(on) => {
                    if prompting || buffer_id == log {
                        let text = format!("{command} cannot change that for this buffer");
                        effects.push(Effect::Message { session, text });
                    } else {
                        open.read_only = on;
                    }
                    continue;
                }
                Action::ShowPrevious => {
                    back = true;
                    continue;
                }
                Action::Window(action) => {
                    windows.push(action);
                    continue;
                }
                Action::Tab(action) => {
                    tabbed.push(action);
                    continue;
                }
                Action::Workspace(action) => {
                    spaces.push(action);
                    continue;
                }
                Action::FollowLink => {
                    follow = true;
                    continue;
                }
                Action::ShowSignature => {
                    signature = true;
                    continue;
                }
                Action::ShowAtCursor(source) => {
                    at_cursor = Some(source);
                    continue;
                }
                action @ (Action::Rename { .. } | Action::Format { .. }) => {
                    rewriting = Some(action);
                    continue;
                }
                Action::RunAction { key } => {
                    let job = DocumentJob::RunAction {
                        session,
                        buffer: buffer_id,
                        key,
                    };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::AnswerServer { token, title } => {
                    let title = Some(title);
                    let job = DocumentJob::Chosen { token, title };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::AskWaiting => {
                    let job = DocumentJob::Waiting { session };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::RunLens { key } => {
                    let job = DocumentJob::RunLens {
                        session,
                        buffer: buffer_id,
                        key,
                    };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::FilesChanged(changes) => {
                    let both = changes
                        .iter()
                        .filter_map(|(was, is)| was.clone().zip(is.clone()));
                    renamed.extend(both);
                    let job = DocumentJob::FilesChanged(changes);
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::Project(action) => {
                    projecting.push(action);
                    continue;
                }
                Action::FilesChanging {
                    changes,
                    command,
                    data,
                } => {
                    let job = DocumentJob::FilesWillChange {
                        session,
                        changes,
                        command,
                        data,
                    };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::Debug(action) => {
                    debugging.push(action);
                    continue;
                }
                Action::RestartServers => {
                    let job = DocumentJob::Restart { buffer: buffer_id };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::ProjectDiagnostics => {
                    let job = DocumentJob::WorkspaceDiagnostics { buffer: buffer_id };
                    effects.push(Effect::Document(Box::new(job)));
                    continue;
                }
                Action::Matched(rules) => {
                    matched = rules;
                    continue;
                }
                Action::Menu(shown) => {
                    menu = Some(shown);
                    continue;
                }
                Action::ReadKey(command, one) => {
                    reading = Some((command, one));
                    continue;
                }
                Action::OfferKey(key, command) => {
                    offered = Some((key, command));
                    continue;
                }
                Action::SetMajorMode(mode) => {
                    let set = match prompting {
                        true => Err("a prompt has no modes".to_owned()),
                        false => self.modes.set_major(&mut open.modes, &mode),
                    };
                    match set {
                        Ok(left) => {
                            open.chose_major = true;
                            if let Some(left) = left {
                                open.left_mode(&left);
                            }
                            open.came_into(&mode);
                        }
                        Err(text) => effects.push(Effect::Message { session, text }),
                    }
                    continue;
                }
                Action::SetMinorModeOf { buffer, name, on } => {
                    modes_of.push((buffer, name, on));
                    continue;
                }
                Action::SetStateOf {
                    buffer,
                    read_only,
                    major,
                } => {
                    states_of.push((buffer, read_only, major));
                    continue;
                }
                Action::FeedKeys(keys) => {
                    feed.extend(keys);
                    continue;
                }
                Action::AfterKeys(command) => {
                    after_keys = Some(command);
                    continue;
                }
                Action::JoinUndo(_) => continue,
                Action::SetMinorMode { name, on } => {
                    let set = match prompting {
                        true => Err("a prompt has no modes".to_owned()),
                        false => self.modes.set_minor(&mut open.modes, &name, on),
                    };
                    match set {
                        Ok(Some(true)) => open.came_into(&name),
                        Ok(Some(false)) => open.left_mode(&name),
                        Ok(None) => {}
                        Err(text) => effects.push(Effect::Message { session, text }),
                    }
                    continue;
                }
                Action::Show(name) => {
                    shown = Some(name);
                    continue;
                }
                Action::Prompt(request) => {
                    asked = Some(*request);
                    continue;
                }
                Action::Open(path) => {
                    opened = Some(path);
                    beside = false;
                    continue;
                }
                Action::OpenBeside(path) => {
                    opened = Some(path);
                    beside = true;
                    continue;
                }
                Action::Revert => {
                    revert = true;
                    continue;
                }
                Action::Preview => {
                    preview = true;
                    continue;
                }
                Action::ShowAtLine(line) => {
                    at_line = Some((line, 0, String::new()));
                    continue;
                }
                Action::ShowAtPlace {
                    line,
                    column,
                    around,
                } => {
                    at_line = Some((line, column, around));
                    continue;
                }
                Action::AskServer { query, then } => {
                    question = Some((query, then));
                    continue;
                }
                Action::Run(name) => {
                    next = Some(name);
                    continue;
                }
                Action::Evaluate(code) => {
                    evaluate = Some(code);
                    continue;
                }
                Action::WriteTo { path, ask } => {
                    target = Some((path, ask));
                    continue;
                }
                Action::Kill { pieces, join } => {
                    // Killing nothing keeps nothing for the next kill to join.
                    if pieces.iter().any(|piece| !piece.is_empty()) {
                        state.last = Some(Previous::Kill);
                    }
                    copied |= !running_in_background;
                    state.kills.push(pieces, join);
                    continue;
                }
                Action::Copy(pieces) => {
                    state.last.take_if(|last| *last == Previous::Kill);
                    copied |= !running_in_background && pieces.iter().any(|p| !p.is_empty());
                    state.kills.push(pieces, Join::New);
                    continue;
                }
                Action::Yanked(back) => {
                    state.last = Some(Previous::Yank(back));
                    continue;
                }
                Action::Recentered(step) => {
                    state.last = Some(Previous::Recenter(step));
                    continue;
                }
                Action::ShowCursorAt(row) => {
                    cursor_row = Some(row);
                    continue;
                }
                Action::Fold(_) | Action::MakeFolds(_) | Action::ForgetFolds(_) => {
                    if prompting || window.buffer != buffer_id {
                        let text = format!("{command} cannot fold this buffer");
                        effects.push(Effect::Message { session, text });
                    } else {
                        folding.push(action);
                    }
                    continue;
                }
                Action::SelectCandidate(chosen) => {
                    choice = Some(chosen);
                    continue;
                }
                Action::Accept { input } => {
                    ending = Some(Ending::Accept { input });
                    continue;
                }
                Action::ClosePrompt => {
                    ending = Some(Ending::Close);
                    continue;
                }
                Action::SetMatching(style) => {
                    matching_style = Some(style);
                    continue;
                }
                Action::SetHistoryOrder(recent) => {
                    history_order = Some(recent);
                    continue;
                }
                Action::PromptSearch => {
                    searching = true;
                    continue;
                }
                Action::PromptMarks(directory) => {
                    marked = Some(directory);
                    continue;
                }
                Action::PreviewThemes => {
                    preview_themes = true;
                    continue;
                }
                Action::CountMatches(forward) => {
                    count_matches = Some(forward);
                    continue;
                }
                Action::AcceptAnyInput => {
                    any_input = true;
                    continue;
                }
                Action::SuggestOnly => {
                    suggests = true;
                    continue;
                }
                Action::ForgetHistory => {
                    forget = true;
                    continue;
                }
                Action::Remember { name, answer } => {
                    remembered.push((name, answer));
                    continue;
                }
                Action::SaveDefaults { menu, values } => {
                    saved.push((menu, values));
                    continue;
                }
                action => action,
            };
            let margin = scroll_margin(&self.locals, &self.style, open, window.rows);
            let (wrap, hidden) = rows_of(&self.locals, &self.style, open, window);
            let indent_unit = indent_unit(&self.locals, &self.style, open);
            let (pairs, smart_indent) = typing_help(&self.locals, &self.style, open);
            let tab_width = tab_width(&self.locals, &self.style, open);
            let mut context = Context {
                indent_unit,
                tab_width,
                keep: keeps_indent(&self.locals, &self.style, open).map(str::to_owned),
                pairs,
                smart_indent,
                margin,
                wrap,
                hidden,
                spans: None,
                session,
                author: Author::User(state.user),
                command: &command,
                input: None,
                buffer_id,
                open: &mut *open,
                window: &mut *window,
                group,
                prompting,
                files: false,
                home: None,
                then: None,
                chosen: None,
                before_save: self.modes.is_hooked(BEFORE_SAVE_HOOK) && !self.in_hooks,
                previous_goal: None,
                argument,
                key: None,
                next_view: &mut self.next_view,
                writes: &mut self.writes,
                next_request: &mut self.next_request,
                effects,
            };
            let done = match action {
                Action::Save => save(&mut context, false),
                Action::Overwrite => save(&mut context, true),
                Action::Undo => commands::undo(&mut context),
                Action::Redo => commands::redo(&mut context),
                Action::UndoTo(target) => commands::undo_to(&mut context, target),
                Action::Disconnect(leave) => {
                    context.effects.push(Effect::Disconnect { session, leave });
                    Ok(())
                }
                Action::OpenBoard(project) => {
                    context.effects.push(Effect::OpenBoard { session, project });
                    Ok(())
                }
                Action::Recover => recover(&mut context),
                Action::PopMark => commands::pop_mark(&mut context),
                Action::DiscardRecovery => discard_recovery(&mut context),
                Action::Show(_)
                | Action::Prompt(_)
                | Action::Open(_)
                | Action::ToggleBottomPanel(_)
                | Action::OpenBeside(_)
                | Action::Revert
                | Action::ShowAtLine(_)
                | Action::ShowAtPlace { .. }
                | Action::AskServer { .. }
                | Action::Run(_)
                | Action::Evaluate(_)
                | Action::SetText { .. }
                | Action::ShowPrevious
                | Action::Window(_)
                | Action::Tab(_)
                | Action::Workspace(_)
                | Action::RestartServers
                | Action::ProjectDiagnostics
                | Action::Debug(_)
                | Action::FilesChanged(_)
                | Action::Project(_)
                | Action::FilesChanging { .. }
                | Action::StartProcess(_)
                | Action::SignalProcess { .. }
                | Action::WriteProcess { .. }
                | Action::TerminalPrompt { .. }
                | Action::RunLens { .. }
                | Action::AnswerServer { .. }
                | Action::AskWaiting
                | Action::Rename { .. }
                | Action::Format { .. }
                | Action::RunAction { .. }
                | Action::ShowSignature
                | Action::FollowLink
                | Action::ShowAtCursor(_)
                | Action::Preview
                | Action::Matched(_)
                | Action::ReadKey(..)
                | Action::Menu(_)
                | Action::SetMajorMode(_)
                | Action::SetReadOnly(_)
                | Action::SetSegment { .. }
                | Action::SetKeyRow(_)
                | Action::ToggleFollow(_)
                | Action::Ui(_)
                | Action::SetMarker { .. }
                | Action::Watch { .. }
                | Action::SetMinorMode { .. }
                | Action::SetMinorModeOf { .. }
                | Action::SetStateOf { .. }
                | Action::FeedKeys(_)
                | Action::OfferKey(..)
                | Action::AfterKeys(_)
                | Action::JoinUndo(_)
                | Action::WriteTo { .. }
                | Action::Kill { .. }
                | Action::Copy(_)
                | Action::Yanked(_)
                | Action::Recentered(_)
                | Action::ShowCursorAt(_)
                | Action::Fold(_)
                | Action::MakeFolds(_)
                | Action::ForgetFolds(_)
                | Action::SaveBuffer(_)
                | Action::RevertBuffer(_)
                | Action::KillBuffer { .. }
                | Action::PromptData(_)
                | Action::SelectCandidate(_)
                | Action::Accept { .. }
                | Action::ClosePrompt
                | Action::SetMatching(_)
                | Action::SetHistoryOrder(_)
                | Action::PreviewThemes
                | Action::CountMatches(_)
                | Action::AcceptAnyInput
                | Action::SuggestOnly
                | Action::PromptSearch
                | Action::PromptMarks(_)
                | Action::ForgetHistory
                | Action::Remember { .. }
                | Action::SaveDefaults { .. } => unreachable!("taken above"),
            };
            if let Err(error) = done {
                context.message(error.0);
            }
            if let Some(Then::Save { overwrite }) = context.then.take() {
                save_later = Some(save_later.unwrap_or(false) || overwrite);
            }
        }
        if !renamed.is_empty() {
            self.follow_renames(session, &renamed, effects);
        }
        if !projecting.is_empty() {
            self.project_actions(session, projecting, effects);
        }
        for (buffer, name, on) in modes_of {
            let Some(open) = self.buffers.get_mut(&buffer) else {
                continue;
            };
            match self.modes.set_minor(&mut open.modes, &name, Some(on)) {
                Ok(Some(true)) => open.came_into(&name),
                Ok(Some(false)) => open.left_mode(&name),
                Ok(None) => {}
                Err(text) => effects.push(Effect::Message { session, text }),
            }
        }
        for (buffer, read_only, major) in states_of {
            let messages = buffer == self.messages;
            let Some(open) = self.buffers.get_mut(&buffer) else {
                continue;
            };
            if messages {
                let text = "a script cannot change *messages*".to_owned();
                effects.push(Effect::Message { session, text });
                continue;
            }
            if let Some(on) = read_only {
                open.read_only = on;
            }
            let Some(mode) = major else { continue };
            match self.modes.set_major(&mut open.modes, &mode) {
                Ok(left) => {
                    open.chose_major = true;
                    if let Some(left) = left {
                        open.left_mode(&left);
                    }
                    open.came_into(&mode);
                }
                Err(text) => effects.push(Effect::Message { session, text }),
            }
        }
        if let Some((command, state)) = after_keys.zip(self.sessions.get_mut(&session)) {
            state.waiting.push_front(Input::Next(command, None));
        }
        if !feed.is_empty() {
            self.feed(session, feed, effects);
        }
        if forget {
            self.forget_history(effects);
        }
        for (name, answer) in remembered {
            self.remember(&name, &answer);
        }
        for (menu, values) in saved {
            self.save_defaults(session, menu, values, effects);
        }
        // A buffer that is to be killed as well is saved at once, or there would be
        // nothing yet for the kill to wait for.
        let killed = |action: &Action| matches!(action, Action::KillBuffer { buffer, .. } if *buffer == buffer_id);
        if of_buffers.iter().any(killed)
            && let Some(overwrite) = save_later.take()
        {
            self.save_buffer(session, buffer_id, overwrite, effects);
        }
        // In the order asked, so that a buffer can be saved and then killed.
        for action in of_buffers {
            match action {
                Action::SaveBuffer(id) => self.save_buffer(session, id, false, effects),
                Action::RevertBuffer(id) => self.revert_file(session, id, effects),
                Action::KillBuffer { buffer, discard } => {
                    self.kill_buffer(session, buffer, discard, effects);
                }
                _ => unreachable!("only these are kept for here"),
            }
        }
        // After the command's own edits.
        if revert {
            self.revert_file(session, buffer_id, effects);
        }
        if copied {
            self.offer_clipboard(session, effects);
        }
        // The writes begun for hooks run none once done.
        if command == RUN_HOOKS {
            for (request, write) in &mut self.writes {
                write.quiet |= request.0 > earlier;
            }
        }
        if offered.is_some()
            && let Some(state) = self.sessions.get_mut(&session)
        {
            state.offered = offered;
        }
        if reading.is_some()
            && let Some(state) = self.sessions.get_mut(&session)
        {
            state.reading = reading;
        }
        if menu.is_some()
            && let Some(state) = self.sessions.get_mut(&session)
        {
            let mut menu = menu;
            if let Some(shown) = menu.as_mut() {
                // Shown again after a switch was set, the menu keeps its chosen row; shown
                // first, it begins on the entry that RET is the key of, so that RET does what that
                // says until another row is chosen, else on the first of the actions, below the
                // arguments.
                let last = shown.entries.len().saturating_sub(1);
                shown.selected = match state.menu.as_ref().filter(|old| old.title == shown.title) {
                    Some(old) => old.selected.min(last),
                    None => shown
                        .entries
                        .iter()
                        .position(|entry| entry.keys == [Key::new(KeyCode::Enter)])
                        .or_else(|| {
                            shown.entries.iter().position(|entry| {
                                !matches!(entry.group.as_str(), "Arguments" | "Menu")
                            })
                        })
                        .unwrap_or(0),
                };
            }
            state.menu = menu;
            state.pending.clear();
        }
        for (name, text, marks, keep_lines, line) in texts {
            if let Err(text) = self.set_text(&name, &text, marks, keep_lines, line, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        // After the texts, which make the buffers the surfaces are held by.
        for action in surfaces {
            if let Err(text) = self.apply_surface(action) {
                effects.push(Effect::Message { session, text });
            }
        }
        // After the texts, which may head the output.
        for (name, signal) in signals {
            if let Err(text) = self.signal_process(&name, signal, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        for (name, forward) in prompts {
            if let Err(text) = self.terminal_prompt(&name, forward, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        for program in programs {
            if let Err(text) = self.start_process(session, program, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        for action in debugging {
            if let Err(text) = self.debug_action(session, action, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        for name in toggles {
            let text = match self.toggle_following(&name) {
                Ok(said) => said,
                Err(why) => why,
            };
            effects.push(Effect::Message { session, text });
        }
        for names in panels {
            if let Err(why) = self.toggle_bottom_panel(session, &names) {
                let text = why.to_owned();
                effects.push(Effect::Message { session, text });
            }
        }
        // After the programs, which may be what is to read it.
        for (name, text, echo) in writes {
            if let Err(text) = self.write_process(&name, text, echo, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        // After the texts, which may be what make the buffers.
        for (name, paths) in watches {
            if let Err(text) = self.watch(&name, paths, effects) {
                effects.push(Effect::Message { session, text });
            }
        }
        // What is to be shown in another window finds one as it is shown, so that
        // the display rules say which, and none is made twice.
        let elsewhere =
            (shown.is_some() || opened.is_some()) && windows.contains(&WindowAction::UseOther);
        if elsewhere {
            windows.retain(|&action| action != WindowAction::UseOther);
        }
        // What follows is done in the workspace the command goes to.
        for action in spaces {
            self.change_workspaces(session, action, effects);
        }
        // Before showing anything, which is to be in the window they leave focused.
        for action in windows {
            self.change_windows(session, action, effects);
        }
        for action in tabbed {
            self.change_tabs(session, action, effects);
        }
        if back {
            self.show_previous(session);
        }
        if let Some(name) = shown {
            let found = self.buffers.iter().find(|(_, open)| open.name == name);
            match found.map(|(&id, _)| id) {
                Some(id) => {
                    let how = Showing {
                        matched: &matched,
                        elsewhere,
                        background: running_in_background,
                        ..Showing::default()
                    };
                    if self.display(session, id, how, effects) {
                        let text = format!("{name} is ready: C-x b shows it");
                        effects.push(Effect::Message { session, text });
                    }
                    if let Some(line) = at_line.clone() {
                        self.go_to_line(session, id, line);
                    }
                }
                None => effects.push(Effect::Message {
                    session,
                    text: format!("no buffer named {name}"),
                }),
            }
        }
        if let Some(path) = opened {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.beside = beside;
                }
                self.open(session, path, (elsewhere, at_line, preview), effects);
            } else {
                let text = format!("{} is not an absolute path", path.display());
                effects.push(Effect::Message { session, text });
            }
        }
        // Once the cursor is where the command leaves it.
        if let Some((query, then)) = question {
            self.ask_server(session, buffer_id, query, then, argument, effects);
        }
        if follow {
            self.follow_link(session, effects);
        }
        if signature {
            self.ask_signature_now(session, effects);
        }
        if let Some(source) = at_cursor {
            self.show_at_cursor(session, &source);
        }
        if let Some(action) = rewriting {
            let command = command.clone();
            self.ask_rewrite(session, buffer_id, command, action, effects);
        }
        // For the prompt the command asks, or else the one it runs in.
        if matching_style.is_some() || history_order.is_some() || preview_themes {
            let state = self.sessions.get_mut(&session);
            let prompt = state.and_then(|state| state.prompt.as_mut());
            match prompt.filter(|_| prompting && asked.is_none()) {
                Some(prompt) => {
                    prompt.chosen_style = matching_style.clone().or(prompt.chosen_style.take());
                    prompt.chosen_recent = history_order.or(prompt.chosen_recent);
                    prompt.themes |= preview_themes;
                    prompt.filtered = None;
                }
                None if asked.is_some() => {}
                None => {
                    let text = format!("{command}: there is no prompt");
                    effects.push(Effect::Message { session, text });
                }
            }
        }
        if count_matches.is_some() && asked.is_none() {
            let text = format!("{command}: there is no prompt");
            effects.push(Effect::Message { session, text });
        }
        if let Some(request) = asked {
            match self.open_prompt(session, request, argument) {
                Ok(()) => {
                    let state = self.sessions.get_mut(&session);
                    if let Some(prompt) = state.and_then(|state| state.prompt.as_mut()) {
                        prompt.data = kept;
                        prompt.chosen_style = matching_style.clone();
                        prompt.chosen_recent = history_order;
                        prompt.themes = preview_themes;
                        prompt.free |= any_input || suggests;
                        prompt.suggests = suggests;
                        let listed = prompt.candidates.len();
                        let search = ProjectSearch::new(buffer_id, listed);
                        prompt.search = searching.then_some(search);
                        let marked = marked.take();
                        let git = self.style.setting(GIT_SETTING) == Some(&Setting::Bool(true));
                        let marked = marked.filter(|_| git);
                        prompt.marks = marked.map(|directory| Marks::new(directory, true));
                    }
                    if let Some(forward) = count_matches {
                        self.count_prompt_matches(session, buffer_id, forward);
                    }
                }
                Err(text) => effects.push(Effect::Message { session, text }),
            }
        }
        // After the edits, whose lines these are.
        if !folding.is_empty()
            && self
                .sessions
                .get(&session)
                .is_some_and(|state| state.window.buffer == buffer_id)
        {
            for action in folding {
                match action {
                    Action::Fold(folds) => self.set_folds(session, &folds),
                    Action::MakeFolds(folds) => self.make_folds(session, &folds),
                    Action::ForgetFolds(folds) => self.forget_folds(session, &folds),
                    _ => unreachable!("only these are kept"),
                }
            }
        }
        match cursor_row {
            Some(row) => self.show_cursor_at(session, row),
            None if untouched => {}
            None => self.follow(session),
        }
        if let Some((path, ask)) = target {
            self.find_target(session, buffer_id, command.clone(), path, ask, effects);
        }
        // Answering closes the prompt, so it comes after all that was done to it.
        if choice.is_some() || ending.is_some() {
            if prompting {
                let by = Step {
                    command: &command,
                    group,
                };
                self.answer_prompt(session, choice, ending, by, effects);
            } else {
                let text = format!("{command}: there is no prompt");
                effects.push(Effect::Message { session, text });
            }
        }
        if let Some(code) = evaluate {
            match self.sessions.get_mut(&session) {
                Some(state) if state.blocked() => {
                    let input = Input::Evaluate(command.clone(), code);
                    state.waiting.push_front(input);
                }
                _ => self.run(session, &command, Asked::Evaluate(&code), effects),
            }
        }
        if let Some(name) = next {
            match self.sessions.get_mut(&session) {
                // What is run next waits until the path has been looked at, or the
                // command given the answer has finished.
                Some(state) if state.blocked() => {
                    state.waiting.push_front(Input::Next(name, argument));
                }
                state => {
                    if let Some(state) = state {
                        state.argument = argument;
                    }
                    self.run(session, &name, Asked::Nothing, effects);
                }
            }
        }
        if let Some(overwrite) = save_later {
            self.save_after_hooks(session, buffer_id, overwrite, effects);
        }
    }

    /// Selects and answers as a script that ran in the session's prompt asked, now
    /// that the rest of what it did is done.
    fn answer_prompt(
        &mut self,
        session: SessionId,
        choice: Option<Choice>,
        mut ending: Option<Ending>,
        by: Step<'_>,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(choice) = choice {
            // The command may have edited the input.
            self.refresh_prompts(effects);
            let state = self.sessions.get_mut(&session);
            let prompt = state.and_then(|state| state.prompt.as_mut());
            if !prompt.is_some_and(|prompt| prompt.select(&choice)) {
                // Another candidate is selected, which is not what is to be accepted.
                let wanted = Ending::Accept { input: false };
                let refused = ending.take_if(|ending| *ending == wanted).is_some();
                let so = if refused {
                    ", so nothing was accepted"
                } else {
                    ""
                };
                let text = format!("{} is no longer offered{so}", choice.answer());
                effects.push(Effect::Message { session, text });
            }
        }
        match ending {
            Some(Ending::Accept { input }) => {
                self.act_on_prompt(session, Then::Accept { input }, by, effects);
            }
            Some(Ending::Close) => {
                self.close_prompt(session, effects);
            }
            None => {}
        }
    }

    fn start(&mut self, session: SessionId, user: u64, effects: &mut Vec<Effect>) {
        if self.sessions.contains_key(&session) {
            return;
        }
        self.next_window += 1;
        let window = Window {
            id: WindowId(self.next_window),
            view: ViewId(self.next_view + 1),
            anchor: ViewId(self.next_view + 2),
            mark: ViewId(self.next_view + 3),
            buffer: self.scratch,
            rows: DEFAULT_ROWS,
            columns: 0,
            margin: 0,
            awaited: None,
            offsets: BTreeMap::new(),
            goal: None,
            mark_active: false,
            snippet: None,
            rings: BTreeMap::new(),
            folds: BTreeMap::new(),
            made_folds: BTreeMap::new(),
            previous: Vec::new(),
            tabs: Vec::new(),
            preview: None,
            tab_line: false,
            made: None,
        };
        self.next_view += 3;
        let scratch = &mut self
            .buffers
            .get_mut(&self.scratch)
            .expect("the scratch buffer stays")
            .buffer;
        scratch.attach_view(window.view);
        scratch.attach_view(window.anchor);
        self.sessions.insert(
            session,
            Session {
                attached: false,
                keyed: None,
                folder: None,
                user,
                layout: Layout::Window(window.id),
                workspace: self.last_workspace,
                awaited: BTreeMap::new(),
                panels: BTreeMap::new(),
                popups: popups::Popups::default(),
                floats: true,
                tab_lines: false,
                scaled: false,
                fonts: BTreeMap::new(),
                preview: false,
                previewing: None,
                others: Vec::new(),
                height: DEFAULT_ROWS,
                width: 0,
                one_window: false,
                elsewhere: false,
                beside: false,
                shut: None,
                line: None,
                finished: VecDeque::new(),
                window,
                pending: Vec::new(),
                invoked: None,
                argument: None,
                inputs: Default::default(),
                entered: Vec::new(),
                later: Vec::new(),
                shown_buffer: self.scratch,
                hook_runs: 0,
                completing: completion::Completer::default(),
                hover: hover::Hovered::default(),
                cursor_seen: None,
                typed: false,
                clipboard: false,
                pasting: None,
                pasted: false,
                listing: None,
                typing: None,
                keys: KeyLog::default(),
                fed: 0,
                joined: None,
                signing: signature::Signing::default(),
                formatting: None,
                running: None,
                finding: None,
                waiting: VecDeque::new(),
                search: None,
                searches: Vec::new(),
                menu: None,
                reading: None,
                offered: None,
                repeating: None,
                echo: None,
                greeting: None,
                prompt: None,
                kills: KillRing::default(),
                last: None,
            },
        );
        // As the workspace was last left, if it has been.
        if self.workspace_left(self.last_workspace) {
            self.enter_workspace(session, self.last_workspace, effects);
        }
        self.owe_session(session, DueHook::plain(SESSION_STARTED_HOOK));
        self.owe_status(session);
    }

    fn end(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        self.end_signature(session, effects);
        self.end_completion(session, effects);
        self.end_rewrites(session, effects);
        self.end_replacements(session, effects);
        self.close_prompt(session, effects);
        self.end_search(session, effects);
        self.settle_workspace(session);
        self.leave_workspace(session);
        let Some(state) = self.sessions.remove(&session) else {
            return;
        };
        // A run still going reports to nobody.
        self.beside.retain(|key, _| key.1 != session);
        if let Some(running) = state.running {
            effects.push(Effect::InterruptScript {
                ticket: running.ticket,
            });
        }
        if let Some(finding) = state.finding {
            effects.push(Effect::CancelRead {
                request: finding.request,
            });
        }
        for window in std::iter::once(&state.window).chain(&state.others) {
            self.close_window(window);
        }
        self.cancel_reads(session, effects);
    }

    fn open_prompt(
        &mut self,
        session: SessionId,
        request: PromptRequest,
        argument: Option<Argument>,
    ) -> Result<(), String> {
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        if state.prompt.is_some() {
            return Err("There is already a prompt".to_owned());
        }
        let PromptRequest {
            label,
            command,
            initial,
            candidates,
        } = request;
        self.next_buffer += 1;
        // Not one of the session's windows, which have numbers from one.
        let window = Window {
            id: WindowId::default(),
            view: ViewId(self.next_view + 1),
            anchor: ViewId(self.next_view + 2),
            mark: ViewId(self.next_view + 3),
            buffer: BufferId(self.next_buffer),
            rows: 1,
            columns: 0,
            margin: 0,
            awaited: None,
            offsets: BTreeMap::new(),
            goal: None,
            mark_active: false,
            snippet: None,
            rings: BTreeMap::new(),
            folds: BTreeMap::new(),
            made_folds: BTreeMap::new(),
            previous: Vec::new(),
            tabs: Vec::new(),
            preview: None,
            tab_line: false,
            made: None,
        };
        self.next_view += 3;
        let mut buffer = Buffer::new(Text::from(initial.as_str()), FileFormat::default());
        buffer.attach_view(window.view);
        buffer.attach_view(window.anchor);
        let end = Selection::cursor(initial.len());
        buffer
            .set_selection(window.view, buffer.version(), end)
            .expect("the end is within the text");
        let mut source = None;
        let secret_prompt = candidates == Candidates::Secret;
        let (files, free, mut candidates) = match candidates {
            Candidates::Listed(candidates) => (false, false, candidates),
            Candidates::Files => (true, false, Vec::new()),
            Candidates::Text | Candidates::Secret => (false, true, Vec::new()),
            Candidates::Source(number) => {
                source = Some(Source {
                    number,
                    asked: None,
                    answered: None,
                });
                (false, false, Vec::new())
            }
        };
        candidates.truncate(CANDIDATES);
        state.typing = None;
        state.prompt = Some(Prompt {
            label,
            command,
            argument,
            open: OpenBuffer {
                buffer,
                name: " *minibuffer*".to_owned(),
                path: None,
                stamp: None,
                writing: None,
                doomed: None,
                read_only: false,
                parsing: Parsing::default(),
                recovery: None,
                recovered: false,
                untold: false,
                copy: RecoveryCopy::default(),
                private: true,
                modes: BufferModes::default(),
                chose_major: false,
                due: Vec::new(),
                seen: None,
                links: Vec::new(),
                follows: Vec::new(),
                faces: None,
                watched: Vec::new(),
                following: None,
                segments: BTreeMap::new(),
                said: BTreeMap::new(),
                key_row: Vec::new(),
                markers: BTreeMap::new(),
                git: git::Tracking::default(),
                file_settings: Vec::new(),
                changed: BTreeSet::new(),
            },
            window,
            files,
            data: Vec::new(),
            free,
            suggests: false,
            secret: secret_prompt,
            listing: None,
            marks: None,
            source,
            candidates: candidates.into(),
            matching: Vec::new(),
            selected: Some(0),
            filtered: None,
            chosen_style: None,
            chosen_recent: None,
            themes: false,
            search: None,
            counting: None,
            recent: false,
            style: MatchStyle::default(),
            styled: None,
        });
        Ok(())
    }

    /// Ends a session's prompt, if it has one, unanswered or not.
    fn close_prompt(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> bool {
        let state = self.sessions.get_mut(&session);
        let Some(prompt) = state.and_then(|state| state.prompt.take()) else {
            return false;
        };
        if let Some(request) = prompt.listing.and_then(|listing| listing.pending) {
            effects.push(Effect::CancelRead { request });
        }
        if let Some(request) = prompt.marks.and_then(|marks| marks.pending()) {
            effects.push(Effect::CancelRead { request });
        }
        if let Some((request, _)) = prompt.search.and_then(|search| search.asked) {
            let job = DocumentJob::Forget { request };
            effects.push(Effect::Document(Box::new(job)));
        }
        if let Some(source) = prompt.source {
            effects.push(Effect::EndSource {
                source: source.number,
                pending: source.asked.map(|(request, _)| request),
            });
        }
        true
    }

    /// Brings each prompt's candidates up to date with its input, asking for the
    /// directory a file prompt's input has come to name.
    fn refresh_prompts(&mut self, effects: &mut Vec<Effect>) {
        self.search_projects(effects);
        self.count_matches(effects);
        let usual = self.usual();
        let git = self.style.setting(GIT_SETTING) == Some(&Setting::Bool(true));
        for state in self.sessions.values_mut() {
            let Some(prompt) = &mut state.prompt else {
                continue;
            };
            let version = prompt.open.buffer.version();
            let wanted = prompt.awaits_source();
            // One question at a time: once it is answered, the input as it has
            // become by then is asked about.
            if let Some(source) = &mut prompt.source
                && wanted
                && source.asked.is_none()
            {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                source.asked = Some((request, version));
                effects.push(Effect::Complete {
                    request,
                    source: source.number,
                    input: prompt.open.buffer.text().to_string(),
                });
            }
            if prompt.filtered == Some(version) {
                continue;
            }
            if prompt.files {
                let input = prompt.input();
                let named = input.rfind('/').map(|slash| &input[..=slash]);
                // A relative path would depend on where the server runs.
                let named = named.filter(|directory| directory.starts_with('/'));
                let listed = prompt.listing.as_ref();
                if named != listed.map(|listing| listing.directory.as_str()) {
                    if let Some(request) = listed.and_then(|listing| listing.pending) {
                        effects.push(Effect::CancelRead { request });
                    }
                    prompt.candidates = Arc::default();
                    if let Some(request) = prompt.marks.as_ref().and_then(Marks::pending) {
                        effects.push(Effect::CancelRead { request });
                    }
                    prompt.marks = named
                        .filter(|_| git)
                        .map(|directory| Marks::new(directory.to_owned(), false));
                    prompt.listing = named.map(|directory| {
                        self.next_request += 1;
                        let request = RequestId(self.next_request);
                        effects.push(Effect::ListDirectory {
                            request,
                            path: directory.into(),
                        });
                        Listing {
                            directory: directory.to_owned(),
                            pending: Some(request),
                        }
                    });
                }
            }
            prompt.filter(&usual, self.answers.of(&prompt.command));
        }
        // Asked once for the directory, after what lists it.
        for state in self.sessions.values_mut() {
            let marks = state.prompt.as_mut().and_then(|p| p.marks.as_mut());
            if let Some(marks) = marks.filter(|marks| marks.request.is_none()) {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                marks.request = Some(request);
                effects.push(Effect::MarkDirectory {
                    request,
                    path: marks.directory.clone().into(),
                    deep: marks.deep,
                });
            }
        }
        // A matching style of a script's is asked once there is something to match,
        // and again when it has answered for an input that has changed since.
        for state in self.sessions.values_mut() {
            let Some(prompt) = &mut state.prompt else {
                continue;
            };
            let request = RequestId(self.next_request + 1);
            if let Some((name, query, candidates)) = prompt.style_question(request) {
                self.next_request = request.0;
                effects.push(Effect::MatchStyle {
                    request,
                    name,
                    query,
                    candidates,
                });
            }
        }
    }

    /// Takes in what a source gave. The candidates may be for an earlier input than
    /// there is now: they are shown until those for it come.
    fn completed(
        &mut self,
        request: RequestId,
        result: Result<Vec<Candidate>, String>,
        effects: &mut Vec<Effect>,
    ) {
        if self.scripts_complete(request, &result, effects) {
            return;
        }
        let usual = self.usual();
        let found = self.sessions.iter_mut().find_map(|(&session, state)| {
            let prompt = state.prompt.as_mut()?;
            let (pending, version) = prompt.source.as_ref()?.asked?;
            (pending == request).then_some((session, prompt, version))
        });
        let Some((session, prompt, version)) = found else {
            return;
        };
        // A candidate the user moved to stays selected, if it is still offered.
        let moved = prompt.selected.filter(|&at| at > 0);
        let moved = moved.and_then(|at| prompt.snapshot().choice(at));
        let source = prompt.source.as_mut().expect("it was found by it");
        source.asked = None;
        source.answered = Some(version);
        let mut candidates = result.unwrap_or_else(|error| {
            let text = format!("cannot find candidates: {error}");
            effects.push(Effect::Message { session, text });
            Vec::new()
        });
        candidates.truncate(CANDIDATES);
        if let Some(marks) = &prompt.marks {
            marks.mark(&mut candidates);
        }
        prompt.candidates = candidates.into();
        prompt.filter(&usual, self.answers.of(&prompt.command));
        if let Some(choice) = moved {
            prompt.select(&choice);
        }
    }

    /// Takes in what a matching style of a script's found for a prompt.
    fn style_matched(
        &mut self,
        request: RequestId,
        result: Result<Vec<String>, String>,
        effects: &mut Vec<Effect>,
    ) {
        let usual = self.usual();
        let found = self.sessions.iter_mut().find_map(|(&session, state)| {
            let prompt = state.prompt.as_mut()?;
            prompt.asked_style(request).then_some((session, prompt))
        });
        let Some((session, prompt)) = found else {
            return;
        };
        // A candidate the user moved to stays selected, if it is still offered.
        let moved = prompt.selected.filter(|&at| at > 0);
        let moved = moved.and_then(|at| prompt.snapshot().choice(at));
        if let Err(text) = prompt.style_answered(result) {
            effects.push(Effect::Message { session, text });
        }
        prompt.filter(&usual, self.answers.of(&prompt.command));
        if let Some(choice) = moved {
            prompt.select(&choice);
        }
    }

    /// How prompts match and order unless a command says otherwise.
    fn usual(&self) -> Usual {
        let matching = match self.style.setting(MATCHING_SETTING) {
            Some(Setting::Text(name)) => Some(MatchStyle::named(name)),
            _ => None,
        };
        let recent = self.style.setting(HISTORY_ORDER_SETTING);
        Usual {
            matching: matching.unwrap_or_default(),
            recent: matches!(recent, Some(Setting::Bool(true))),
        }
    }

    fn directory_listed(
        &mut self,
        request: RequestId,
        result: Result<Vec<DirEntry>, String>,
        effects: &mut Vec<Effect>,
    ) {
        if self.listing_completes(request, &result, effects) {
            return;
        }
        let usual = self.usual();
        let found = self.sessions.iter_mut().find_map(|(&session, state)| {
            let prompt = state.prompt.as_mut()?;
            let pending = prompt.listing.as_ref()?.pending;
            (pending == Some(request)).then_some((session, prompt))
        });
        let Some((session, prompt)) = found else {
            return;
        };
        let listing = prompt.listing.as_mut().expect("it was found by it");
        listing.pending = None;
        match result {
            Ok(mut entries) => {
                entries.sort_by(|a, b| a.name.cmp(&b.name));
                entries.truncate(CANDIDATES);
                let candidates = entries.into_iter().map(|entry| {
                    let slash = if entry.directory { "/" } else { "" };
                    let kind = if entry.directory { "directory" } else { "file" };
                    Candidate {
                        text: entry.name + slash,
                        note: entry.note,
                        kind: kind.to_owned(),
                        ..Candidate::default()
                    }
                });
                let mut candidates: Vec<_> = candidates.collect();
                if let Some(marks) = &prompt.marks {
                    marks.mark(&mut candidates);
                }
                prompt.candidates = candidates.into();
            }
            Err(error) => {
                let text = format!("cannot list {}: {error}", listing.directory);
                effects.push(Effect::Message { session, text });
            }
        }
        prompt.filter(&usual, self.answers.of(&prompt.command));
    }

    /// Takes in what Git says has changed of the paths a prompt offers. It is dropped
    /// if no prompt asks about them any more.
    fn directory_marked(&mut self, request: RequestId, changed: BTreeMap<String, String>) {
        let prompts = self.sessions.values_mut().filter_map(|s| s.prompt.as_mut());
        for prompt in prompts {
            let Some(marks) = &mut prompt.marks else {
                continue;
            };
            if marks.pending() != Some(request) {
                continue;
            }
            marks.answered = true;
            marks.changed = changed;
            // Those there already; any that come later are marked as they come. What
            // matches does not change, as notes are not matched.
            let mut candidates = prompt.candidates.to_vec();
            marks.mark(&mut candidates);
            prompt.candidates = candidates.into();
            return;
        }
    }

    /// Does what a command asked of the session's prompt.
    fn act_on_prompt(
        &mut self,
        session: SessionId,
        then: Then,
        by: Step<'_>,
        effects: &mut Vec<Effect>,
    ) {
        if let Then::Search(op) = then {
            self.search_command(session, op, effects);
            return;
        }
        if let Then::Completion(op) = then {
            self.completion_command(session, op, effects);
            return;
        }
        if let Then::Changes { make } = then {
            self.held_changes(session, make, effects);
            return;
        }
        // The same event may have changed the input since it was last matched.
        self.refresh_prompts(effects);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let user = state.user;
        let Some(prompt) = state.prompt.as_mut() else {
            return;
        };
        let count = prompt.matches();
        let chosen = prompt.chosen();
        match then {
            Then::Search(_)
            | Then::Argument(_)
            | Then::Save { .. }
            | Then::Completion(_)
            | Then::Changes { .. } => {
                unreachable!("taken before")
            }
            Then::Select(by) => {
                if count > 0 {
                    // At most a few thousand, so neither conversion can fail.
                    // With none selected, down begins at the first and up at the
                    // last.
                    let from = prompt.selected.map(usize::cast_signed);
                    let at = from.unwrap_or(if by > 0 { -1 } else { 0 }) + by;
                    prompt.selected = Some(at.rem_euclid(count.cast_signed()).cast_unsigned());
                }
            }
            // With none selected, the first is what completes the input.
            Then::Insert => match chosen.or_else(|| prompt.first()) {
                Some(chosen) => set_input(prompt, &chosen, user, by),
                None => effects.push(no_match(session)),
            },
            Then::Accept { input } => {
                // What is selected was found for another input than this. A prompt
                // that takes any text is answered with the text, then.
                let stale = prompt.awaits_source();
                if !input && stale && !prompt.free {
                    let text = "Still looking for candidates".to_owned();
                    effects.push(Effect::Message { session, text });
                    return;
                }
                let typed = prompt.input();
                let value = match chosen.filter(|_| !input && !stale) {
                    // Choosing a directory goes into it.
                    Some(chosen) if prompt.files && chosen.ends_with('/') => {
                        set_input(prompt, &chosen, user, by);
                        return;
                    }
                    Some(chosen) => chosen,
                    None if prompt.files
                        || prompt.free
                        || prompt.candidates.iter().any(|c| c.text == typed)
                        || crate::remote::hosts::takes_place(&prompt.command, &typed) =>
                    {
                        typed
                    }
                    None => {
                        effects.push(no_match(session));
                        return;
                    }
                };
                let command = prompt.command.clone();
                let argument = prompt.argument;
                let secret = prompt.secret;
                let data = std::mem::take(&mut prompt.data);
                self.close_prompt(session, effects);
                if !secret {
                    self.answers.remember(&command, &value);
                }
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.argument = argument;
                }
                self.run(session, &command, Asked::Answer(&value, &data), effects);
            }
        }
    }

    /// Stops waiting for a session's files, and for reads nobody else wants.
    fn cancel_reads(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        self.reads.retain(|&request, read| {
            let before = read.waiting.len();
            read.waiting.retain(|&waiting| waiting != session);
            let unwanted = read.waiting.is_empty() && before > 0;
            // A read held back by a write has been answered: there is nothing to stop.
            let mut held = self.writes.values().flat_map(|write| &write.held);
            if unwanted && !held.any(|&(held, _)| held == request) {
                effects.push(Effect::CancelRead { request });
            }
            !unwanted
        });
    }

    /// What is drawn larger of the lines within `reach` of the cursor, for a script
    /// that asks where wrapped lines part: nothing for a client that draws no larger.
    fn script_spans(&self, session: SessionId) -> Spans {
        let Some(state) = self.sessions.get(&session) else {
            return Spans::new();
        };
        let window = &state.window;
        let open = &self.buffers[&window.buffer];
        let wraps = rows_of(&self.locals, &self.style, open, window).0.is_some();
        if !state.scaled || !wraps || state.prompt.is_some() {
            return Spans::new();
        }
        let head = open.buffer.selection(window.view);
        let head = head.map_or(0, |selection| selection.primary().head);
        let line = open.buffer.text().line_of(head);
        let reach = window.rows;
        self.line_spans(
            Some(session),
            window.buffer,
            line.saturating_sub(reach)..line + reach + 1,
        )
    }

    /// What is drawn larger of the lines a command that moves by what is drawn may
    /// reach: those about the cursors and the top. None for any other command, and for
    /// a client that draws no larger.
    fn command_spans(&self, session: SessionId, name: &str) -> Option<Spans> {
        let state = self.sessions.get(&session)?;
        let pages = matches!(name, "scroll-up-command" | "scroll-down-command");
        let moves = pages || matches!(name, "next-line" | "previous-line");
        let window = &state.window;
        if !moves || !self.draws_spans(state) || state.prompt.is_some() {
            return None;
        }
        let open = &self.buffers[&window.buffer];
        let argument = state.argument.map_or(1, |argument| argument.value());
        let count = usize::try_from(argument.unsigned_abs()).map_or(1000, |n| n.min(1000));
        // A page reaches a window or two off; a line move only as many lines as asked.
        // shortcut: beyond that, as past a fold or an argument of over 1,000, lines
        // are taken to be of the base size.
        let reach = match pages {
            true => 2 * window.rows + count,
            false => count + 1,
        };
        let heads = open.buffer.selection(window.view)?.ranges().iter();
        // Only paging reads the top.
        let top = self.top_of(window).filter(|_| pages);
        let mut lines: Vec<usize> = heads
            .map(|range| range.head)
            .chain(top)
            .map(|at| open.buffer.text().line_of(at))
            .collect();
        lines.sort_unstable();
        let mut spans = Spans::new();
        let mut done = 0;
        for line in lines {
            let (from, to) = (line.saturating_sub(reach).max(done), line + reach + 1);
            if from < to {
                spans.extend(self.line_spans(Some(session), window.buffer, from..to));
                done = to;
            }
        }
        Some(spans)
    }

    /// Moves what a window shows as little as brings the cursor wholly into view, with
    /// the lines [`SCROLL_MARGIN_SETTING`] asks for around it, as far as the text goes.
    pub(crate) fn follow(&mut self, session: SessionId) {
        // A cursor is never left out of sight.
        self.reveal(session);
        // One question of what is drawn larger serves both.
        let spans = self.spans_about(session);
        self.follow_rows(session, spans.as_ref());
        let scaled = self
            .sessions
            .get(&session)
            .is_some_and(|state| state.scaled);
        if let Some(spans) = spans.filter(|_| scaled) {
            self.follow_scaled(session, &spans);
        }
    }

    /// For a client that draws scaled faces, what is drawn larger of the lines a
    /// window may show with the cursor.
    fn spans_about(&self, session: SessionId) -> Option<Spans> {
        let state = self.sessions.get(&session)?;
        let window = &state.window;
        let buffer = &self.buffers.get(&window.buffer)?.buffer;
        let head = buffer.selection(window.view)?.primary().head;
        let line = buffer.text().line_of(head);
        let low = line.saturating_sub(window.rows);
        // After it, as far as a scroll margin goes.
        let lines = low..line + window.rows / 2 + 2;
        self.draws_spans(state)
            .then(|| self.line_spans(Some(session), window.buffer, lines))
    }

    /// Whether what a session's window shows is measured by what is drawn: its client
    /// draws scaled faces, or the buffer has text drawn as other text.
    fn draws_spans(&self, state: &Session) -> bool {
        state.scaled || self.markdown_live(state.window.buffer).is_some()
    }

    /// Moves the top on until the cursor's line, with the lines before it, fits the
    /// rows of the window by their weights.
    fn follow_scaled(&mut self, session: SessionId, spans: &Spans) {
        let Some(window) = self.sessions.get(&session).map(|state| &state.window) else {
            return;
        };
        let open = &self.buffers[&window.buffer];
        let buffer = &open.buffer;
        let text = buffer.text();
        let head = buffer
            .selection(window.view)
            .expect("a window's view is attached to its buffer")
            .primary()
            .head;
        let budget = window.rows * 100;
        let (columns, hidden) = rows_of(&self.locals, &self.style, open, window);
        let mut top = buffer
            .selection(window.anchor)
            .expect("a window's view is attached to its buffer")
            .primary()
            .head;
        // A line more than the window's rows before the cursor's can't be on show with
        // it, as each is at least a row: only the lines after it are weighed.
        let line = text.line_of(head);
        let low = line.saturating_sub(window.rows);
        let start = top;
        if text.line_of(top) < low {
            top = text.line_range(low).start;
        }
        let by_line = |at: usize| match at >= low && at <= line {
            true => weight_of(spans, at),
            false => self.line_weight(window.buffer, at),
        };
        let weight = |at: usize| usize::from(by_line(at));
        let to = if let Some(columns) = columns {
            let wrapped = Rows {
                text,
                columns,
                hidden: &hidden,
                tab: tab_width(&self.locals, &self.style, open),
                spans: Some(spans),
                keep: keeps_indent(&self.locals, &self.style, open),
            };
            // Rows from the top to the one holding the cursor, each its line's weight.
            let (mut top, cursor) = (wrapped.start(top), wrapped.start(head));
            let mut rows = vec![top];
            while *rows.last().unwrap_or(&top) < cursor {
                let next = wrapped.forward(*rows.last().unwrap_or(&top), 1).0;
                if rows.last() == Some(&next) {
                    break;
                }
                rows.push(next);
            }
            let mut sum: usize = rows.iter().map(|&row| weight(text.line_of(row))).sum();
            for &row in &rows[..rows.len() - 1] {
                if sum <= budget {
                    break;
                }
                sum -= weight(text.line_of(row));
                top = wrapped.forward(row, 1).0;
            }
            top
        } else {
            let (first, line) = (text.line_of(top), text.line_of(head));
            let mut sum: usize = (first..=line).map(weight).sum();
            let mut at = first;
            while sum > budget && at < line {
                sum -= weight(at);
                at += 1;
            }
            text.line_range(at).start
        };
        if to != start {
            self.show_at(session, to);
        }
    }

    fn follow_rows(&mut self, session: SessionId, spans: Option<&Spans>) {
        let Some(window) = self.sessions.get(&session).map(|state| &state.window) else {
            return;
        };
        let Some(first) = self.first_line(session) else {
            return;
        };
        let rows = window.rows;
        let open = &self.buffers[&window.buffer];
        let margin = scroll_margin(&self.locals, &self.style, open, rows);
        let buffer = &open.buffer;
        let head = buffer
            .selection(window.view)
            .expect("a window's view is attached to its buffer")
            .primary()
            .head;
        let (columns, hidden) = rows_of(&self.locals, &self.style, open, window);
        // Rows written under the cursor's line are to be in view too.
        let under = self.rows_under(session, window).len();
        if let Some(columns) = columns {
            let text = buffer.text();
            let wrapped = Rows {
                text,
                columns,
                hidden: &hidden,
                tab: tab_width(&self.locals, &self.style, open),
                spans,
                keep: keeps_indent(&self.locals, &self.style, open),
            };
            let top = buffer
                .selection(window.anchor)
                .expect("a window's view is attached to its buffer");
            let top = wrapped.start(top.primary().head);
            let cursor = wrapped.start(head);
            // The same bounds as for whole lines below, in rows.
            let mut below = wrapped.forward(cursor, margin).1;
            if under > 0 {
                let parts = wrapped.of(text.line_of(cursor));
                let rest = parts.iter().filter(|&&row| row > cursor).count();
                // As far as leaves the cursor clear of the margin above.
                below = below.max((rest + under).min(rows.saturating_sub(1 + margin)));
            }
            let lowest = wrapped.back(cursor, rows.saturating_sub(1 + below));
            let highest = wrapped.back(cursor, margin);
            // On the first row too, which may be partly out of view.
            if top > highest || (top == cursor && window.offset() > 0) {
                self.show_at(session, highest);
            } else if top < lowest {
                self.show_at(session, lowest);
            }
            return;
        }
        let line = buffer.text().line_of(head);
        let last = buffer.text().line_count() - 1;
        // On the first line too, which may be partly out of view.
        if line <= first || line < first + margin {
            self.show_from(session, line.saturating_sub(margin));
        } else {
            let mut top = ((line + margin).min(last) + 1).saturating_sub(rows);
            if under > 0 {
                let clear = (line + 1 + under).saturating_sub(rows);
                top = top.max(clear.min(line.saturating_sub(margin)));
            }
            if top > first {
                self.show_from(session, top);
            }
        }
    }

    /// Scrolls a window so that the cursor's line is `row` lines below the top, as
    /// far as the window is high and the text goes back.
    fn show_cursor_at(&mut self, session: SessionId, row: usize) {
        let Some(window) = self.sessions.get(&session).map(|state| &state.window) else {
            return;
        };
        let buffer = &self.buffers[&window.buffer].buffer;
        let head = buffer
            .selection(window.view)
            .expect("a window's view is attached to its buffer")
            .primary()
            .head;
        let mut row = row.min(window.rows.saturating_sub(1));
        let spans = self.spans_about(session);
        let open = &self.buffers[&window.buffer];
        let (columns, hidden) = rows_of(&self.locals, &self.style, open, window);
        if let Some(columns) = columns {
            let text = buffer.text();
            let wrapped = Rows {
                text,
                columns,
                hidden: &hidden,
                tab: tab_width(&self.locals, &self.style, open),
                spans: spans.as_ref(),
                keep: keeps_indent(&self.locals, &self.style, open),
            };
            if let Some(spans) = &spans {
                let above = (1..=row).map(|by| text.line_of(wrapped.back(head, by)));
                row = held_above(row, above.map(|line| weight_of(spans, line)));
            }
            let top = wrapped.back(head, row);
            self.show_at(session, top);
            return;
        }
        let line = buffer.text().line_of(head);
        if let Some(spans) = &spans {
            let above = (1..=row.min(line)).map(|by| weight_of(spans, line - by));
            row = held_above(row, above);
        }
        self.show_from(session, line.saturating_sub(row));
    }

    /// Moves a window by whole lines, to start `offset` into the line it comes to,
    /// unless there are not that many lines that way.
    fn scroll(&mut self, session: SessionId, lines: i64, offset: u16) {
        let Some(first) = self.first_line(session) else {
            return;
        };
        let window = &self.sessions[&session].window;
        let id = window.buffer;
        let open = &self.buffers[&id];
        let by = usize::try_from(lines.unsigned_abs()).unwrap_or(usize::MAX);
        let (columns, hidden) = rows_of(&self.locals, &self.style, open, window);
        // shortcut: a scroll of more than this many lines goes by the base size beyond.
        let reach = window.rows + by.min(1000);
        let top_line = self.first_line(session).unwrap_or(0);
        let scaled = columns.is_some() && self.draws_spans(&self.sessions[&session]);
        let spans = scaled.then(|| {
            self.line_spans(
                Some(session),
                id,
                top_line.saturating_sub(reach)..top_line + reach + 1,
            )
        });
        if let Some(columns) = columns {
            // Where lines are wrapped or folded, it is rows that are moved by.
            let text = open.buffer.text();
            let wrapped = Rows {
                text,
                columns,
                hidden: &hidden,
                tab: tab_width(&self.locals, &self.style, open),
                spans: spans.as_ref(),
                keep: keeps_indent(&self.locals, &self.style, open),
            };
            let top = self.top_of(window).expect("a window shows an open buffer");
            let top = wrapped.start(top);
            let (to, whole) = if lines < 0 {
                let to = wrapped.back(top, by);
                // As far back as asked, unless that many rows are not there.
                let (reached, gone) = wrapped.forward(0, by);
                (to, to > 0 || (gone == by && reached <= top))
            } else {
                let (to, gone) = wrapped.forward(top, by);
                (to, gone == by)
            };
            self.show_at(session, to);
            if whole
                && offset > 0
                && let Some(state) = self.sessions.get_mut(&session)
            {
                state.window.offsets.insert(id, offset);
            }
            return;
        }
        let last = open.buffer.text().line_count() - 1;
        let line = if lines < 0 {
            first.checked_sub(by)
        } else {
            first.checked_add(by).filter(|&line| line <= last)
        };
        let end = if lines < 0 { 0 } else { last };
        self.show_from(session, line.unwrap_or(end));
        if line.is_some()
            && offset > 0
            && let Some(state) = self.sessions.get_mut(&session)
        {
            state.window.offsets.insert(id, offset);
        }
    }

    /// Makes `line` the first a session's window shows, from its top.
    fn show_from(&mut self, session: SessionId, line: usize) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let buffer = &self.buffers[&state.window.buffer].buffer;
        let start = buffer.text().line_range(line).start;
        self.show_at(session, start);
    }

    /// Makes the row that begins at `start` the first a session's window shows.
    fn show_at(&mut self, session: SessionId, start: usize) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        window.offsets.remove(&window.buffer);
        let buffer = &mut self
            .buffers
            .get_mut(&window.buffer)
            .expect("a window shows an open buffer")
            .buffer;
        buffer
            .set_selection(window.anchor, buffer.version(), Selection::cursor(start))
            .expect("a row starts within the current text");
    }

    /// The input state machine: keys gather until they name a command, type a
    /// character, or lead nowhere.
    fn key(&mut self, session: SessionId, key: Key, effects: &mut Vec<Effect>) {
        // S-RET is RET wherever nothing takes it: a key bound to it, or a surface that says so.
        let key = if key.code == KeyCode::ShiftEnter
            && matches!(self.keymap.lookup(&[key]), Lookup::Unbound)
            && !self.surface_wants(session, "newline-key")
        {
            Key {
                code: KeyCode::Enter,
                ..key
            }
        } else {
            key
        };
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // Every key ends a repeat map, unless it is one of its own.
        let repeating = state.repeating.take();
        // C-g always gets out of a sequence, and puts a signature away, with what
        // completion is still looking for. Candidates on show have the key bound.
        if key == quit_key() {
            state.pending.clear();
            let shown = state.completing.shown();
            self.end_signature(session, effects);
            if !shown {
                self.end_completion(session, effects);
            }
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if let Some((_, command)) = state.offered.take().filter(|(offered, _)| *offered == key) {
            state.invoked = Some(key);
            self.run(session, &command, Asked::Nothing, effects);
            return;
        }
        if state.menu.is_some() && state.prompt.is_none() {
            self.menu_key(session, key, effects);
            return;
        }
        if key == quit_key() && state.reading.take().is_some() {
            state.pending.clear();
            effects.push(Effect::Message {
                session,
                text: "Quit".to_owned(),
            });
            return;
        }
        // One key as it is, though keys bound would go on after it.
        if let Some((reader, _)) = state.reading.take_if(|(_, one)| *one) {
            state.pending.clear();
            state.invoked = Some(key);
            self.tell_key(session, &reader, &[key], "", effects);
            return;
        }
        if state.prompt.is_none()
            && state.search.is_none()
            && self.terminal_key(session, key, effects)
        {
            return;
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // A command reading keys (the explorer's filter) has them before the surface.
        if state.pending.is_empty()
            && state.reading.is_none()
            && state.prompt.is_none()
            && state.search.is_none()
            && self.surface_key(session, key, effects)
        {
            return;
        }
        if let Some(map) = repeating
            && let Some(command) = self.repeat_key(session, &map, key)
        {
            if let Some(state) = self.sessions.get_mut(&session) {
                state.invoked = Some(key);
            }
            self.note_keys(session, &[key], &command);
            self.run(session, &command, Asked::Nothing, effects);
            self.repeat_enter(session, &command);
            return;
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.pending.push(key);
        state.invoked = Some(key);
        if state.search.is_some() {
            let within = self.keymaps.get(SEARCH_KEYS);
            match within.map_or(Lookup::Unbound, |map| map.lookup(&state.pending)) {
                Lookup::Prefix => return,
                Lookup::Command(command) => {
                    let command = command.to_owned();
                    state.pending.clear();
                    // A command bound there that is not a search's ends it first.
                    if !self.registry.searching(&command) {
                        self.finish_search(session, effects);
                    }
                    self.run(session, &command, Asked::Nothing, effects);
                    return;
                }
                Lookup::Unbound => {
                    // A character no key of its own is bound to is searched for.
                    let alone = state.pending.len() == 1;
                    let free = matches!(self.keymap.lookup(&state.pending), Lookup::Unbound);
                    if let Some(c) = key.typed()
                        && alone
                        && free
                    {
                        state.pending.clear();
                        let mut buffer = [0; 4];
                        let text = c.encode_utf8(&mut buffer);
                        self.search_for(session, text, effects);
                        return;
                    }
                    // Any other key ends the search and does what it always does.
                    self.finish_search(session, effects);
                }
            }
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // Where taking the chosen candidate would change nothing, the key that takes
        // it does what it always does.
        if state.completing.shown() {
            let within = self.keymaps.get(COMPLETION_KEYS);
            let found = within.map_or(Lookup::Unbound, |map| map.lookup(&state.pending));
            let takes =
                matches!(found, Lookup::Command(command) if command == commands::ACCEPT_CHOSEN);
            if takes && self.completion_is_typed(session) {
                self.end_completion(session, effects);
            }
        }
        self.follow_snippet(session);
        // Whether a key that nothing is bound to goes into the text.
        let typing = self.self_inserts(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let open = self.buffers.get(&state.window.buffer);
        let found = keymaps_for(state, open, &self.keymaps, &self.keymap)
            .map(|map| map.lookup(&state.pending))
            .find(|found| !matches!(found, Lookup::Unbound))
            .unwrap_or(Lookup::Unbound);
        match found {
            Lookup::Prefix => {}
            Lookup::Command(command) => {
                let command = command.to_owned();
                let keys = std::mem::take(&mut state.pending);
                if let Some((reader, _)) = state.reading.take() {
                    self.tell_key(session, &reader, &keys, &command, effects);
                    return;
                }
                self.note_keys(session, &keys, &command);
                self.run(session, &command, Asked::Nothing, effects);
                self.repeat_enter(session, &command);
            }
            Lookup::Unbound => {
                let keys = std::mem::take(&mut state.pending);
                if let Some((reader, _)) = state.reading.take() {
                    let typed = key.typed().filter(|_| keys.len() == 1);
                    let command = typed.map_or("", |_| SELF_INSERT);
                    self.tell_key(session, &reader, &keys, command, effects);
                    return;
                }
                let typed = key.typed().is_some() && keys.len() == 1 && typing;
                if !state.keys.replaying && !state.prompt.as_ref().is_some_and(|p| p.is_secret()) {
                    state
                        .keys
                        .note(&keys, if typed { SELF_INSERT } else { "undefined" });
                }
                match key.typed() {
                    Some(c) if keys.len() == 1 && typing => {
                        let mut buffer = [0; 4];
                        let text = c.encode_utf8(&mut buffer);
                        self.run(session, SELF_INSERT, Asked::Typed(text), effects);
                    }
                    // After a prefix, C-h lists the keys, as the list of what can follow says.
                    _ if keys.len() > 1
                        && keys.last() == Some(&Key::new(KeyCode::Char('h')).control()) =>
                    {
                        self.run(session, "describe-bindings", Asked::Nothing, effects);
                    }
                    _ => {
                        state.typing = None;
                        state.window.goal = None;
                        state.last = None;
                        state.argument = None;
                        let names: Vec<String> = keys.iter().map(Key::to_string).collect();
                        effects.push(Effect::Message {
                            session,
                            text: format!("{} is undefined", names.join(" ")),
                        });
                    }
                }
            }
        }
    }

    /// A key typed while a menu is open.
    fn menu_key(&mut self, session: SessionId, key: Key, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if key == quit_key() {
            state.menu = None;
            state.pending.clear();
            effects.push(Effect::Message {
                session,
                text: "Quit".to_owned(),
            });
            return;
        }
        let Some(menu) = &mut state.menu else {
            return;
        };
        // The arrow keys and C-n and C-p choose a row, unless an entry is keyed by that key
        // itself, and RET runs it.
        let free = state.pending.is_empty()
            && !menu
                .entries
                .iter()
                .any(|entry| entry.keys.first() == Some(&key));
        let (up, down) = (
            key == Key::new(KeyCode::Up) || key == Key::new(KeyCode::Char('p')).control(),
            key == Key::new(KeyCode::Down) || key == Key::new(KeyCode::Char('n')).control(),
        );
        if free && (up || down) && !menu.entries.is_empty() {
            let count = menu.entries.len();
            menu.selected = if down {
                (menu.selected + 1) % count
            } else {
                (menu.selected + count - 1) % count
            };
            return;
        }
        if state.pending.is_empty() && key == Key::new(KeyCode::Enter) {
            if let Some(entry) = menu.entries.get(menu.selected) {
                state.pending = entry.keys.clone();
            }
        } else {
            state.pending.push(key);
        }
        let typed = state.pending.as_slice();
        if let Some(entry) = menu.entries.iter().find(|entry| entry.keys == typed) {
            let keys: Vec<String> = entry.keys.iter().map(Key::to_string).collect();
            let menu = state.menu.take().expect("it was just there");
            state.pending.clear();
            let mut told = vec![keys.join(" ")];
            told.extend(menu.data);
            self.run(session, &menu.command, Asked::About(&told), effects);
        } else if !menu
            .entries
            .iter()
            .any(|entry| entry.keys.starts_with(typed))
        {
            let keys: Vec<String> = state.pending.drain(..).map(|key| key.to_string()).collect();
            effects.push(Effect::Message {
                session,
                text: format!("{} is not in this menu", keys.join(" ")),
            });
        }
    }

    /// Gives a key sequence to the command that waited to hear it.
    fn tell_key(
        &mut self,
        session: SessionId,
        reader: &str,
        keys: &[Key],
        command: &str,
        effects: &mut Vec<Effect>,
    ) {
        let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
        let told = [keys.join(" "), command.to_owned()];
        self.run(session, reader, Asked::About(&told), effects);
    }

    fn run(&mut self, session: SessionId, name: &str, asked: Asked<'_>, effects: &mut Vec<Effect>) {
        if self.wait_for_clipboard(session, name, &asked, effects) {
            return;
        }
        // A paste command (yank, Evil's p and P) puts the latest kill in a focused field,
        // not in the read-only buffer that holds its form.
        if matches!(asked, Asked::Nothing)
            && self.pasting.contains(name)
            && let Some(text) = self
                .sessions
                .get(&session)
                .and_then(|state| state.kills.get(0))
                .map(|kill| crate::kill::joined_pieces(kill))
            && self.surface_paste(session, &text, effects)
        {
            return;
        }
        // What is taken is what is on show now. A command that is not one of
        // completion's ends it; what runs unasked leaves it be.
        let chosen = self.chosen_completion(session);
        let unasked = matches!(asked, Asked::Hooks(_) | Asked::Task(_));
        if !(unasked || self.registry.completing(name)) {
            self.end_completion(session, effects);
        }
        let (input, answer, data) = match asked {
            Asked::Nothing | Asked::Evaluate(_) | Asked::Hooks(_) => (None, None, &[][..]),
            Asked::Typed(text) => (Some(text), None, &[][..]),
            Asked::Answer(text, data) => (None, Some(text), data),
            Asked::About(data) | Asked::Task(data) => (None, None, data),
        };
        let code = match asked {
            Asked::Evaluate(code) => Some(code),
            _ => None,
        };
        let hooks = match asked {
            Asked::Hooks(hooks) => hooks.to_vec(),
            _ => Vec::new(),
        };
        // Code and hooks are the script runtime's, whether or not a command of this
        // name is declared.
        let direct = code.is_some() || !hooks.is_empty();
        // Only a script is told of the buffers, which takes the whole editor.
        let script = direct
            || matches!(
                self.registry.get(name).map(|command| &command.run),
                Some(Run::Script)
            );
        let (states, windows) = if script {
            (self.buffer_states(), self.window_states(session))
        } else {
            (Vec::new(), Vec::new())
        };
        let spaces = if script {
            self.workspace_states(session)
        } else {
            Vec::new()
        };
        let called = script.then(|| self.hint(session)).flatten();
        let mut called = called.map(|(name, _)| name.to_owned());
        // And of a prompt's candidates, which an earlier input of this same event
        // may have left to be matched again.
        let prompted = |state: &Session| state.prompt.is_some();
        if script && self.sessions.get(&session).is_some_and(prompted) {
            self.refresh_prompts(effects);
        }
        let spans = self.command_spans(session, name);
        let drawn = if script {
            self.script_spans(session)
        } else {
            Spans::new()
        };
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // An argument is for one command, whether or not it makes anything of it.
        let argument = state.argument.take();
        let key = state.invoked.take();
        let runs = match self.registry.get(name) {
            _ if direct => Some(Run::Script),
            command => command.map(|command| command.run),
        };
        let Some(runs) = runs else {
            state.last = None;
            effects.push(Effect::Message {
                session,
                text: format!("no command named {name}"),
            });
            return;
        };
        // A prompt takes everything while it is open.
        let prompt = state.prompt.as_ref();
        let prompting = prompt.is_some();
        let files = prompt.is_some_and(|prompt| prompt.files);
        let home = self.home.as_deref().filter(|_| files);
        let buffer_id = prompt.map_or(state.window.buffer, |prompt| prompt.window.buffer);
        // Typing without interruption is undone a stretch at a time. Longer text,
        // such as a paste, stands alone.
        let one_character = input.is_some_and(|text| text.chars().count() == 1);
        let typing = (name == SELF_INSERT && one_character).then(|| match state.typing {
            Some(typing) if typing.buffer == buffer_id && typing.count < TYPING_GROUP => Typing {
                count: typing.count + 1,
                ..typing
            },
            _ => {
                self.next_group += 1;
                Typing {
                    group: self.next_group,
                    buffer: buffer_id,
                    count: 1,
                }
            }
        });
        state.typing = typing;
        if typing.is_some() && !prompting {
            state.signing.typed = input.and_then(|text| text.chars().next());
            state.completing.typed = state.signing.typed;
            state.formatting = state.signing.typed;
        }
        // A new line is typed too, though not as itself.
        if !prompting && matches!(name, "newline" | "newline-and-indent") {
            state.formatting = Some('\n');
        }
        // One command is one undo step, however many changes it makes.
        // A step a script holds open takes them all.
        let held = state.joined.filter(|&(at, _)| at == buffer_id);
        let group = held.map(|(_, group)| group);
        let group = group.or_else(|| typing.map(|typing| typing.group));
        let group = group.unwrap_or_else(|| {
            self.next_group += 1;
            self.next_group
        });
        // Only a script is told of the other buffers and the commands.
        let (buffers, (commands, others)) = if script {
            let names = self.buffers.values().map(|open| open.name.clone());
            let shown = self.buffers.get(&state.window.buffer);
            // The keys as they are with no prompt or argument in the way.
            let layers = shown.into_iter().flat_map(|open| open.modes.layers());
            let layers = layers.filter_map(|mode| self.keymaps.get(mode));
            let keymaps = layers.chain([&self.keymap]);
            (names.collect(), offered(&self.registry, keymaps))
        } else {
            (Vec::new(), (Vec::new(), Vec::new()))
        };
        let candidates = state.prompt.as_ref().filter(|_| script);
        let candidates = candidates.map(Prompt::snapshot);
        let (open, window) = match &mut state.prompt {
            Some(prompt) => (&mut prompt.open, &mut prompt.window),
            None => (
                self.buffers
                    .get_mut(&buffer_id)
                    .expect("a window shows an open buffer"),
                &mut state.window,
            ),
        };
        // Any command ends a run of line movements unless it carries it on, and
        // what the last command did matters only to this one.
        let previous_goal = window.goal.take();
        let previous = state.last.take();
        let run = match runs {
            Run::Rust(run) => run,
            Run::Script => {
                self.next_ticket += 1;
                let ticket = Ticket(self.next_ticket);
                let snapshot = open.buffer.snapshot();
                let tree = open.current_tree();
                let markers = open.markers();
                state.running = Some(Running {
                    ticket,
                    command: name.to_owned(),
                    buffer: buffer_id,
                    base: snapshot.version,
                    group,
                    argument,
                    killed: false,
                    background: matches!(asked, Asked::Task(_)),
                    save: None,
                    from_hooks: self.in_hooks,
                    started: std::time::Instant::now(),
                    limited: false,
                });
                effects.push(Effect::RunScript(Box::new(ScriptCall {
                    ticket,
                    session,
                    command: name.to_owned(),
                    input: input.map(|text| as_stored(text, open.buffer.format())),
                    buffer: buffer_id,
                    name: open.name.clone(),
                    path: open.path.clone(),
                    format: open.buffer.format(),
                    snapshot,
                    tree,
                    selection: open
                        .buffer
                        .selection(window.view)
                        .expect("a window's view is attached to its buffer")
                        .clone(),
                    buffers,
                    commands,
                    others,
                    keys: state.keys.clone(),
                    keymaps: Arc::clone(&self.keymaps),
                    code: code.map(str::to_owned),
                    hooks,
                    called: called.take(),
                    modes: open.modes.clone(),
                    answer: answer.map(str::to_owned),
                    data: data.to_vec(),
                    states,
                    mark: open.buffer.selection(window.mark).cloned(),
                    mark_active: window.mark_active,
                    kills: state.kills.entries(),
                    previous,
                    prompt: candidates,
                    argument,
                    rows: window.rows,
                    windows,
                    folds: window.folds_of(open),
                    made_folds: window.made_folds_of(open),
                    keep: keeps_indent(&self.locals, &self.style, open).map(str::to_owned),
                    locals: owned(self.locals.of(open)),
                    workspaces: spaces,
                    session_kept: !self.previous_session.is_empty(),
                    folder: state.folder.clone(),
                    diagnostics: self
                        .diagnostics(buffer_id)
                        .into_iter()
                        .map(Cow::into_owned)
                        .collect(),
                    lenses: self
                        .lenses(buffer_id)
                        .into_iter()
                        .map(Cow::into_owned)
                        .collect(),
                    served: self.languages.is_document(buffer_id),
                    servers: self.languages.servers_of(buffer_id),
                    server_choices: Arc::clone(&self.languages.choice().lines),
                    server_table: Arc::clone(&self.languages.choice().servers),
                    markers,
                    git: self.git_file(buffer_id),
                    comparison: self.git_comparison(buffer_id, false),
                    debug: self.debug_view(),
                    cursors: Arc::new(self.surfaces.cursor_keys()),
                    focused: self
                        .surfaces
                        .of_buffer(buffer_id)
                        .and_then(crate::ui::Surface::focused_kind),
                    spans: drawn,
                })));
                return;
            }
        };
        let margin = scroll_margin(&self.locals, &self.style, open, window.rows);
        let (wrap, hidden) = rows_of(&self.locals, &self.style, open, window);
        let indent_unit = indent_unit(&self.locals, &self.style, open);
        let (pairs, smart_indent) = typing_help(&self.locals, &self.style, open);
        let tab_width = tab_width(&self.locals, &self.style, open);
        let mut context = Context {
            indent_unit,
            tab_width,
            keep: keeps_indent(&self.locals, &self.style, open).map(str::to_owned),
            pairs,
            smart_indent,
            margin,
            wrap,
            hidden,
            spans,
            session,
            author: Author::User(state.user),
            command: name,
            input,
            buffer_id,
            open,
            window,
            group,
            prompting,
            files,
            home,
            then: None,
            chosen,
            before_save: self.modes.is_hooked(BEFORE_SAVE_HOOK) && !self.in_hooks,
            previous_goal,
            argument,
            key,
            next_view: &mut self.next_view,
            writes: &mut self.writes,
            next_request: &mut self.next_request,
            effects,
        };
        if let Err(error) = run(&mut context) {
            context.message(error.0);
        }
        let then = context.then.take();
        if let Some(Then::Argument(next)) = then {
            // Such a command only gets ready for the next one, which is to find what
            // the command before it left.
            context.window.goal = context.previous_goal.take();
            state.argument = next;
            state.last = previous;
            return;
        }
        self.follow(session);
        if !self.in_hooks {
            self.note_command(session, name);
        }
        if let Some(Then::Save { overwrite }) = then {
            self.save_after_hooks(session, buffer_id, overwrite, effects);
            return;
        }
        if let Some(then) = then {
            let by = Step {
                command: name,
                group,
            };
            self.act_on_prompt(session, then, by, effects);
        }
    }

    /// Opens a file for a session, and shows it where the display rules put it,
    /// `elsewhere` than in the window with the focus if that was asked.
    /// `how` says whether to show it in another window, at which line, and with a
    /// preview tab.
    fn open(
        &mut self,
        session: SessionId,
        path: PathBuf,
        how: (bool, Option<Spot>, bool),
        effects: &mut Vec<Effect>,
    ) {
        let (elsewhere, line, preview) = how;
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.elsewhere = elsewhere;
        state.line = line;
        state.preview = preview;
        if let Some(id) = self.buffer_of(&path) {
            self.forget_waiting(session);
            self.display_opened(session, id, effects);
            return;
        }
        if surfaces::is_picture(&path) {
            return self.open_picture(session, &path, effects);
        }
        // Only the latest file a session asked for takes over its window.
        self.forget_waiting(session);
        if let Some(read) = self.reads.values_mut().find(|read| read.path == path) {
            read.waiting.push(session);
            return;
        }
        self.next_request += 1;
        let request = RequestId(self.next_request);
        self.reads.insert(
            request,
            Read {
                path: path.clone(),
                waiting: vec![session],
                outdated: Vec::new(),
            },
        );
        effects.push(Effect::ReadFile { request, path });
    }

    fn forget_waiting(&mut self, session: SessionId) {
        for read in self.reads.values_mut() {
            read.waiting.retain(|&waiting| waiting != session);
        }
    }

    /// Has [`FIND_DIRECTORY`] show a directory to whoever asked to open it, with its
    /// path and, if it was asked for elsewhere than in the window with the focus,
    /// the word "other".
    fn directory_found(&mut self, request: RequestId, path: &Path, effects: &mut Vec<Effect>) {
        // A file to revert to may have become a directory.
        if let Some(reverting) = self.reverting.remove(&request) {
            let error = format!("{} is a directory", path.display());
            return self.reverted(reverting, Err(error), effects);
        }
        if self.rewrite_found_directory(request, path, effects)
            || self.replacement_found_directory(request, path)
        {
            return;
        }
        let Some(read) = self.reads.remove(&request) else {
            return;
        };
        self.file_arrived(&read.path);
        for session in read.waiting {
            let Some(state) = self.sessions.get_mut(&session) else {
                continue;
            };
            state.line = None;
            let elsewhere = std::mem::take(&mut state.elsewhere);
            let Some(path) = path.to_str() else {
                let text = format!("cannot open {}: its name is not text", path.display());
                effects.push(Effect::Message { session, text });
                continue;
            };
            let mut told = vec![path.to_owned()];
            told.extend(elsewhere.then(|| "other".to_owned()));
            self.run(session, FIND_DIRECTORY, Asked::About(&told), effects);
        }
    }

    fn file_read(
        &mut self,
        request: RequestId,
        result: Result<Loaded, String>,
        effects: &mut Vec<Effect>,
    ) {
        self.take_read(request, result, effects);
        self.tell_recovered(effects);
    }

    /// Tells of recovered text that nobody has been told of, once somebody is there
    /// and every file of an earlier run has been read, so that all are told of at once.
    fn tell_recovered(&mut self, effects: &mut Vec<Effect>) {
        let attached = self.sessions.iter().filter(|(_, state)| state.attached);
        let attached: Vec<SessionId> = attached.map(|(&session, _)| session).collect();
        if attached.is_empty()
            || self
                .restoring
                .iter()
                .any(|one| self.reads.contains_key(one))
        {
            return;
        }
        let mut names = Vec::new();
        for open in self.buffers.values_mut() {
            if std::mem::take(&mut open.untold) && open.recovery.is_some() && !open.recovered {
                names.push(open.name.clone());
            }
        }
        // The reads end in no set order.
        names.sort();
        let text = match names.as_slice() {
            [] => return,
            [name] => recovery_of(name),
            all => {
                let more = if all.len() > 3 { ", …" } else { "" };
                let some = all[..all.len().min(3)].join(", ");
                format!(
                    "{} files have unsaved changes from an earlier run ({some}{more}): go to each with C-x b, then recover-this-file (C-x M-r)",
                    all.len()
                )
            }
        };
        for session in attached {
            self.greet(session, text.clone(), effects);
        }
    }

    /// Tells a session something because it has just attached.
    fn greet(&mut self, session: SessionId, text: String, effects: &mut Vec<Effect>) {
        if let Some(state) = self.sessions.get_mut(&session) {
            // As the message area will have it.
            let mut shown = text.clone();
            shown.truncate(shown.floor_char_boundary(MESSAGE_BYTES));
            state.greeting = Some(shown);
        }
        effects.push(Effect::Message { session, text });
    }

    fn take_read(
        &mut self,
        request: RequestId,
        result: Result<Loaded, String>,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(reverting) = self.reverting.remove(&request) {
            return self.reverted(reverting, result, effects);
        }
        let Some(result) = self.read_for_rewrite(request, result, effects) else {
            return;
        };
        let Some(result) = self.read_for_replacement(request, result, effects) else {
            return;
        };
        let Some(read) = self.reads.remove(&request) else {
            return;
        };
        // Its buffer was killed meanwhile, so what was read may be from before that
        // buffer's last save.
        if let Ok(loaded) = &result
            && read.outdated.contains(&loaded.path)
            && self.buffer_of(&loaded.path).is_none()
        {
            self.read_again(read, effects);
            return;
        }
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                self.file_arrived(&read.path);
                for session in read.waiting {
                    effects.push(Effect::Message {
                        session,
                        text: format!("cannot open {}: {error}", read.path.display()),
                    });
                }
                return;
            }
        };
        // A buffer being written there is about to be the file's. Until that write is
        // done, one way or the other, there is no saying what to show.
        let mut writes = self.writes.values_mut();
        if let Some(write) = writes.find(|write| write.to.as_ref() == Some(&loaded.path)) {
            write.held.push((request, loaded));
            self.reads.insert(request, read);
            return;
        }
        // The file may be open under another spelling of its path.
        if let Some(id) = self.buffer_of(&loaded.path) {
            self.file_arrived(&read.path);
            for session in read.waiting {
                self.display_opened(session, id, effects);
            }
            return;
        }
        let (id, notes) = self.add_loaded(loaded, effects);
        self.file_arrived(&read.path);
        // Whoever asked for the file is told with it.
        if !read.waiting.is_empty()
            && let Some(open) = self.buffers.get_mut(&id)
        {
            open.untold = false;
        }
        for session in read.waiting {
            self.display_opened(session, id, effects);
            for text in notes.clone() {
                effects.push(Effect::Message { session, text });
            }
        }
    }

    /// Makes a buffer of a file that has been read, and gives what is to be said
    /// of it to whoever wanted it.
    fn add_loaded(&mut self, loaded: Loaded, effects: &mut Vec<Effect>) -> (BufferId, Vec<String>) {
        let Loaded {
            path,
            file,
            recovery,
            settings,
            new_format,
        } = loaded;
        let name = visit::file_name(&path);
        let (text, format, stamp, note) = match file {
            Some(file) => (file.text, file.format, Some(file.stamp), None),
            None => (Text::new(), new_format, None, Some("(New file)")),
        };
        // A copy with nothing the file lacks is of no use.
        let stale = recovery.as_ref() == Some(&text);
        if stale {
            let path = path.clone();
            effects.push(Effect::DiscardRecovery { path, every: false });
        }
        let recovery = recovery.filter(|_| !stale);
        let found = recovery.is_some().then(|| recovery_of(&name));
        let id = self.add_buffer(&name, Some(path), text, format);
        let open = self.buffers.get_mut(&id).expect("it was just added");
        open.stamp = stamp;
        open.untold = recovery.is_some();
        open.recovery = recovery;
        open.file_settings = settings.into();
        open.owe(FILE_OPENED_HOOK.to_owned());
        effects.push(Effect::Opened {
            buffer: id,
            snapshot: self.buffers[&id].buffer.snapshot(),
        });
        let notes = note.map(str::to_owned).into_iter().chain(found);
        (id, notes.collect())
    }

    fn buffer_of(&self, path: &Path) -> Option<BufferId> {
        self.buffers
            .iter()
            .find(|(_, open)| open.path.as_deref() == Some(path))
            .map(|(&id, _)| id)
    }

    fn file_written(
        &mut self,
        request: RequestId,
        result: Result<FileStamp, WriteError>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(write) = self.writes.remove(&request) else {
            return;
        };
        let Some(open) = self.buffers.get_mut(&write.buffer) else {
            return;
        };
        open.writing = None;
        let path = write
            .to
            .clone()
            .or_else(|| open.path.clone())
            .expect("only a buffer with a path is written");
        let written = result.is_ok();
        if written {
            self.git_outdated(write.buffer);
        }
        let Some(open) = self.buffers.get_mut(&write.buffer) else {
            return;
        };
        let moved = write.to.is_some() && result.is_ok();
        let text = match result {
            Ok(stamp) => {
                open.stamp = Some(stamp);
                open.buffer.mark_saved(&write.snapshot);
                // What was recovered for a file the buffer is leaving stays kept.
                if open.recovered && !moved {
                    open.recovered = false;
                    open.recovery = None;
                    let path = path.clone();
                    effects.push(Effect::DiscardRecovery { path, every: false });
                }
                match open.recovery.is_some() && !moved {
                    // Saved without it: it stays, and whoever saved is to know.
                    true => format!(
                        "Wrote {}; changes from an earlier run are still kept: C-x M-r puts them back, C-x M-k drops them",
                        path.display()
                    ),
                    false => format!("Wrote {}", path.display()),
                }
            }
            Err(WriteError::Changed) if write.to.is_some() => format!(
                "{} has appeared on disk, so it was not written; write-file again to overwrite it",
                path.display()
            ),
            Err(WriteError::Changed) => format!(
                "{} has changed on disk, so it was not written; save-buffer-anyway overwrites it",
                path.display()
            ),
            Err(WriteError::Failed(error)) => {
                format!("cannot write {}: {error}", path.display())
            }
        };
        if written && !moved {
            self.debug_saved(&path, effects);
        }
        if written && !moved && self.languages.is_document(write.buffer) {
            let job = DocumentJob::Saved {
                buffer: write.buffer,
            };
            effects.push(Effect::Document(Box::new(job)));
        }
        let told = effects.len();
        effects.push(Effect::Message {
            session: write.session,
            text,
        });
        if moved {
            self.visit(write.buffer, path, write.snapshot.version, effects);
            self.choose_mode(write.buffer);
        }
        let open = self
            .buffers
            .get_mut(&write.buffer)
            .expect("it was just there");
        if written && !write.quiet {
            open.owe(FILE_SAVED_HOOK.to_owned());
        }
        if let Some((session, overwrite)) = write.again
            && open.buffer.is_modified()
        {
            let wanted = Wanted {
                session,
                overwrite,
                to: None,
            };
            start_write(
                write.buffer,
                open,
                wanted,
                &mut self.writes,
                &mut self.next_request,
                effects,
            );
        }
        // A kill that waited for the file to be written happens now, if it was and
        // no further write has begun.
        if open.writing.is_none()
            && let Some(doomed) = open.doomed.take()
        {
            if written {
                self.kill_buffer(doomed.session, write.buffer, doomed.discard, effects);
            } else {
                // Before why the write failed, which is the message to leave shown.
                let text = format!("{} was not killed", open.name);
                let session = doomed.session;
                effects.insert(told, Effect::Message { session, text });
            }
        }
        // Reads that waited for this write to know what they found. After the kill,
        // so that if the buffer has gone, its file is read again.
        for (request, loaded) in write.held {
            self.file_read(request, Ok(loaded), effects);
        }
        if !self.buffers.contains_key(&write.buffer) {
            return;
        }
        // A saved buffer needs its copy no longer, nor does a file it has left.
        if !moved && self.buffers[&write.buffer].buffer.is_modified() {
            return;
        }
        self.keep_copy(write.buffer, effects);
    }

    /// Asks for a buffer's recovery copy to be made to match it, if it does not and
    /// nothing is already being done to the copy. A saved buffer needs none.
    fn keep_copy(&mut self, id: BufferId, effects: &mut Vec<Effect>) {
        // A buffer that has come to the file since, and keeps a copy of its own, has
        // put that in place of the one left behind.
        let replaced = self.buffers.get(&id).is_some_and(|open| {
            open.copy.left.as_ref().is_some_and(|left| {
                let mut buffers = self.buffers.values();
                buffers.any(|other| other.sees_to_copy_of(left))
            })
        });
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        if replaced {
            open.copy.left = None;
        }
        let Some(path) = &open.path else {
            return;
        };
        if open.copy.pending.is_some() {
            return;
        }
        let (path, wanted) = match &open.copy.left {
            Some(left) => (left.clone(), None),
            None => {
                let wanted = open.buffer.is_modified().then(|| open.buffer.version());
                if open.copy.holds == wanted {
                    return;
                }
                (path.clone(), wanted)
            }
        };
        // One request at a time for a file, whichever buffer it comes from.
        let busy = self.buffers.values().any(|other| {
            let pending = other.copy.pending.as_ref();
            pending.is_some_and(|pending| pending.path == path)
        });
        if busy {
            return;
        }
        self.next_request += 1;
        let request = RequestId(self.next_request);
        let open = self.buffers.get_mut(&id).expect("it was just there");
        open.copy.pending = Some(Pending {
            request,
            path: path.clone(),
            holds: wanted,
        });
        effects.push(Effect::AutoSave {
            request,
            path,
            contents: wanted.map(|_| (open.buffer.snapshot(), open.buffer.format())),
        });
    }

    fn auto_saved(
        &mut self,
        request: RequestId,
        result: Result<(), String>,
        effects: &mut Vec<Effect>,
    ) {
        let found = self.buffers.iter_mut().find(|(_, open)| {
            let pending = open.copy.pending.as_ref();
            pending.is_some_and(|pending| pending.request == request)
        });
        let Some((&id, open)) = found else {
            return;
        };
        let pending = open.copy.pending.take().expect("it was just found");
        match result {
            Ok(()) => {
                let current = open.path.as_ref() == Some(&pending.path);
                if open.copy.left.as_ref() == Some(&pending.path) {
                    // A copy made as the buffer left the file is still to be removed.
                    if pending.holds.is_none() {
                        open.copy.left = None;
                    }
                } else if current {
                    open.copy.holds = pending.holds;
                }
                open.copy.failing = false;
                // It may have been saved while the copy was being made, or have left
                // the file, whose copy then goes before one is made for the new file.
                if !current || !open.buffer.is_modified() {
                    self.keep_copy(id, effects);
                }
            }
            Err(error) => {
                if !open.copy.failing {
                    open.copy.failing = true;
                    let text = format!("cannot keep a recovery copy of {}: {error}", open.name);
                    for &session in self.sessions.keys() {
                        let text = text.clone();
                        effects.push(Effect::Message { session, text });
                    }
                }
            }
        }
    }

    /// Whether a save of some buffer may still be under way for a session: a file
    /// being written, or a script of the session's that a save waits on.
    pub fn is_saving(&self, session: SessionId) -> bool {
        !self.writes.is_empty() || self.sessions.get(&session).is_some_and(Session::blocked)
    }

    /// Whether a file or a recovery copy is still being written.
    pub fn is_writing(&self) -> bool {
        !self.writes.is_empty()
            || self
                .buffers
                .values()
                .any(|open| open.copy.pending.is_some())
    }

    /// Whether a popup is up and nothing is under way that cancelling would end:
    /// no script, read, prompt, search, menu, keys of a sequence or argument, no
    /// selection and no cursors beyond one.
    fn only_popup_to_quit(&self, session: SessionId) -> bool {
        let Some(state) = self.sessions.get(&session) else {
            return false;
        };
        let idle = !state.blocked()
            && state.finding.is_none()
            && state.prompt.is_none()
            && state.search.is_none()
            && state.menu.is_none()
            && state.reading.is_none()
            && state.argument.is_none()
            && state.pending.is_empty()
            && !state.window.mark_active;
        let open = self.buffers.get(&state.window.buffer);
        let selection = open.and_then(|open| open.buffer.selection(state.window.view));
        let one_cursor = selection.is_none_or(|selection| {
            selection.ranges().len() == 1 && selection.primary().is_cursor()
        });
        state.popup().is_some() && idle && one_cursor && self.opening(session).is_none()
    }

    /// Shows a buffer in a session's window, or if that is a popup of another, in
    /// the window the keyboard came to the popup from.
    fn show(&mut self, session: SessionId, id: BufferId) {
        let popped = self.sessions.get(&session).is_some_and(|state| {
            state.popup() == Some(state.window.id) && state.window.buffer != id
        });
        if popped {
            self.hide_popup(session);
        }
        self.put(session, id);
    }

    /// Shows a buffer in a session's window, keeping any selection it had there.
    fn put(&mut self, session: SessionId, id: BufferId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let left = state.window.buffer;
        if left != id {
            state.window.mark_active = false;
            let previous = &mut state.window.previous;
            previous.retain(|&earlier| earlier != left && earlier != id);
            // A buffer being killed is gone already, and is not to come back to.
            if self.buffers.contains_key(&left) {
                previous.push(left);
            }
        }
        let open = self.buffers.get_mut(&id).expect("the buffer is open");
        open.buffer.attach_view(state.window.view);
        open.buffer.attach_view(state.window.anchor);
        // A followed log is come to at its end.
        if left != id && open.following == Some(true) {
            let end = Selection::cursor(open.buffer.text().len());
            let version = open.buffer.version();
            open.buffer
                .set_selection(state.window.view, version, end)
                .expect("the end is within the text");
        }
        state.window.buffer = id;
        state.window.goal = None;
        state.typing = None;
        self.follow(session);
    }

    /// Adds a buffer under `name`, or `name<2>` and so on if that is taken.
    /// Makes a buffer that only lines are added to.
    fn add_log(&mut self, name: &str) -> BufferId {
        let id = self.add_buffer(name, None, Text::new(), FileFormat::default());
        let log = self.buffers.get_mut(&id).expect("just added");
        log.read_only = true;
        // Nothing in it is undone, so it keeps no history to speak of.
        let limits = Limits {
            undo: 1,
            ..Limits::default()
        };
        log.buffer = Buffer::with_limits(Text::new(), FileFormat::default(), limits);
        id
    }

    fn add_buffer(
        &mut self,
        name: &str,
        path: Option<PathBuf>,
        text: Text,
        format: FileFormat,
    ) -> BufferId {
        let unique = self.unused_name(name, None);
        self.next_buffer += 1;
        let id = BufferId(self.next_buffer);
        self.buffers.insert(
            id,
            OpenBuffer {
                buffer: Buffer::new(text, format),
                name: unique,
                path,
                stamp: None,
                writing: None,
                doomed: None,
                read_only: false,
                parsing: Parsing::default(),
                recovery: None,
                recovered: false,
                untold: false,
                copy: RecoveryCopy::default(),
                private: false,
                modes: BufferModes::default(),
                chose_major: false,
                due: Vec::new(),
                seen: None,
                links: Vec::new(),
                follows: Vec::new(),
                faces: None,
                watched: Vec::new(),
                following: None,
                segments: BTreeMap::new(),
                said: BTreeMap::new(),
                key_row: Vec::new(),
                markers: BTreeMap::new(),
                git: git::Tracking::default(),
                file_settings: Vec::new(),
                changed: BTreeSet::new(),
            },
        );
        self.choose_mode(id);
        id
    }

    /// Runs the command of the link at the session's cursor, if it is on one, with what
    /// a surface's link would say: the buffer, the target, `activate` and the target.
    fn follow_link(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> bool {
        let found = || {
            let window = &self.sessions.get(&session)?.window;
            let open = self.buffers.get(&window.buffer)?;
            let head = open.buffer.selection(window.view)?.primary().head;
            let at = open.links.iter().position(|link| link.contains(&head))?;
            let (target, command) = open.follows.get(at)?;
            self.registry.get(command)?;
            let data = [&open.name, target, "activate", target].map(str::to_owned);
            Some((command.clone(), data))
        };
        let Some((command, data)) = found() else {
            return false;
        };
        self.run(session, &command, Asked::About(&data), effects);
        true
    }

    /// Makes the buffer of a name, which only the editor changes, hold this text.
    fn set_text(
        &mut self,
        name: &str,
        text: &str,
        (links, follows, faces): TextMarks,
        keep_lines: bool,
        to: Option<usize>,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let found = self.buffers.iter().find(|(_, open)| open.name == name);
        let id = match found {
            Some((&id, open)) if open.read_only && open.path.is_none() => id,
            Some(_) => return Err(format!("{name} is not for Vyne to write in")),
            None => {
                let id = self.add_buffer(name, None, Text::new(), FileFormat::default());
                let open = self.buffers.get_mut(&id).expect("it was just added");
                open.read_only = true;
                // A debug console is followed from the start, as a session's output is.
                open.following = name.starts_with("*debug console ").then_some(true);
                effects.push(Effect::Opened {
                    buffer: id,
                    snapshot: open.buffer.snapshot(),
                });
                id
            }
        };
        if id == self.messages {
            return Err(format!("{name} is not for Vyne to write in"));
        }
        let open = self.buffers.get_mut(&id).expect("it was just found");
        // A log no longer followed is left where each window is reading it.
        let (to, keep_lines) = match open.following {
            Some(false) => (None, true),
            _ => (to, keep_lines),
        };
        let buffer = &mut open.buffer;
        let text = as_stored(text, buffer.format());
        let views = self
            .sessions
            .values()
            .flat_map(Session::windows)
            .flat_map(|window| [(window.view, to), (window.anchor, None)]);
        // The line each view goes to: a cursor to one given, and otherwise a cursor
        // or the top of a window to its own, or the first.
        let lines: Vec<(ViewId, usize)> = views
            .filter_map(|(view, to)| {
                let head = buffer.selection(view)?.primary().head;
                let line = to.unwrap_or_else(|| match keep_lines {
                    true => buffer.text().line_of(head),
                    false => 0,
                });
                Some((view, line))
            })
            .collect();
        let changes = ChangeSet::replace(0..buffer.text().len(), text).expect("the whole text");
        let origin = Origin::from(Author::Task("help".to_owned()));
        let transaction = Transaction::new(buffer.version(), changes, origin);
        let applied = buffer
            .apply(transaction)
            .expect("a change made for the text as it is fits");
        report(id, applied, effects);
        buffer.mark_saved(&buffer.snapshot());
        open.links = links;
        open.follows = follows;
        open.faces = Some((buffer.version(), faces));
        let buffer = &mut open.buffer;
        // Whoever looks at it starts at the top, or on the line they were on.
        let version = buffer.version();
        for (view, line) in lines {
            let line = line.min(buffer.text().line_count().saturating_sub(1));
            let at = buffer.text().line_range(line).start;
            buffer
                .set_selection(view, version, Selection::cursor(at))
                .expect("the start of a line is within the text");
        }
        let mut showing = Vec::new();
        for (&session, state) in &self.sessions {
            let windows = state.windows().filter(|window| window.buffer == id);
            showing.extend(windows.map(|window| (session, window.id)));
        }
        for (session, window) in showing {
            self.in_window(session, window, |editor| editor.follow(session));
        }
        Ok(())
    }

    /// Shows what a session's window showed before what it shows now.
    fn show_previous(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let open = |id: &&BufferId| self.buffers.contains_key(id) && **id != state.window.buffer;
        if let Some(&id) = state.window.previous.iter().rev().find(open) {
            self.show(session, id);
        }
    }

    /// Gives a buffer the major mode its file's name calls for, or its own name if it
    /// has no file, unless one has been asked for.
    fn choose_mode(&mut self, id: BufferId) {
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        if open.chose_major {
            return;
        }
        let name = match &open.path {
            Some(path) => visit::file_name(path),
            None => open.name.clone(),
        };
        let wanted = self.modes.for_name(&name).map(str::to_owned);
        if wanted != open.modes.major {
            if let Some(left) = open.modes.major.take() {
                open.left_mode(&left);
            }
            if let Some(mode) = &wanted {
                open.came_into(mode);
            }
            open.modes.major = wanted;
        }
    }

    /// Runs the command that is next to have a task's result, if the session is free
    /// to: nothing running or waiting, and the user not in the middle of anything.
    fn settle_tasks(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if !state.free() {
            return;
        }
        let Some((command, data)) = state.finished.pop_front() else {
            return;
        };
        let runs = self.registry.get(&command).map(|found| found.run);
        if !matches!(runs, Some(Run::Script)) {
            let text = format!("no command of a script named {command} takes a task's result");
            effects.push(Effect::Message { session, text });
            return;
        }
        // As with hooks, the user's own doings are left as they were.
        let key = state.invoked;
        let (last, goal) = (state.last, state.window.goal.clone());
        self.run(session, &command, Asked::Task(&data), effects);
        if let Some(state) = self.sessions.get_mut(&session) {
            state.invoked = key;
            state.last = last;
            state.window.goal = goal;
        }
    }

    /// Owes `diagnostics-changed-hook` to each session somebody is looking at, or
    /// else to one, once however often what is said to be wrong changes before it is
    /// free. `told` is for what came from outside, which no hook set off and so ends
    /// a chain of them.
    pub(super) fn diagnostics_changed(&mut self, told: bool) {
        if !self.modes.is_hooked(DIAGNOSTICS_CHANGED_HOOK) {
            return;
        }
        let hook = DueHook::plain(DIAGNOSTICS_CHANGED_HOOK);
        let attached = self.sessions.values().any(|state| state.attached);
        let most = if attached { usize::MAX } else { 1 };
        let watching = self.sessions.values_mut();
        for state in watching
            .filter(|state| state.attached || !attached)
            .take(most)
        {
            if !state.later.contains(&hook) {
                if told {
                    state.hook_runs = 0;
                }
                state.later.push(hook.clone());
            }
        }
    }

    /// Has a hook run for a session once it is free, if anything is added to it.
    pub(crate) fn owe_session(&mut self, session: SessionId, hook: DueHook) {
        let state = self.sessions.get_mut(&session);
        if let Some(state) = state.filter(|_| self.modes.is_hooked(&hook.name)) {
            state.later.push(hook);
        }
    }

    /// Notes what has changed about a session since it was last looked at, the input
    /// modes it has come into or left and the buffer it is on, and which hooks that
    /// leaves to run.
    fn note_changes(&mut self, session: SessionId) {
        self.note_typing(session);
        let state = self.sessions.get(&session);
        if state.is_some_and(|state| state.shown_buffer != state.window.buffer) {
            self.owe_status(session);
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let (was, is) = (state.shown_buffer, state.window.buffer);
        if was != is {
            state.shown_buffer = is;
            // One run however many switches there were, told where they began.
            let owed = state.later.iter();
            let owed = owed.into_iter().any(|due| due.name == BUFFER_SWITCHED_HOOK);
            if !owed && self.modes.is_hooked(BUFFER_SWITCHED_HOOK) {
                let name = self.buffers.get(&was).map(|open| open.name.clone());
                state.later.push(DueHook {
                    name: BUFFER_SWITCHED_HOOK.to_owned(),
                    data: vec![name.unwrap_or_default()],
                });
            }
        }
        // In the order of `INPUT_MODES`.
        let now = [
            state.prompt.is_some(),
            state.search.is_some(),
            state.argument.is_some(),
            state.completing.shown(),
        ];
        for (at, mode) in INPUT_MODES.into_iter().enumerate() {
            if now[at] == state.inputs[at] {
                continue;
            }
            state.inputs[at] = now[at];
            let enter = mode_hook(mode);
            // What was to run on coming in is too late once the mode is left.
            state.entered.retain(|due| *due != enter);
            if now[at] {
                if self.modes.is_hooked(&enter) {
                    state.entered.push(enter);
                }
            } else {
                let exit = DueHook::plain(exit_hook(mode));
                if self.modes.is_hooked(&exit.name) && !state.later.contains(&exit) {
                    state.later.push(exit);
                }
            }
        }
    }

    /// Runs the hooks due for a session's input modes and for the buffer its window
    /// shows, if the session is free to. Hooks nothing is to be run for are forgotten.
    fn settle_hooks(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        self.note_changes(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // Nor between the keys of a sequence, or while a menu is open.
        let midway = !state.pending.is_empty() || state.menu.is_some();
        if state.blocked() || midway {
            return;
        }
        let entered = std::mem::take(&mut state.entered);
        let mut hooks: Vec<DueHook> = entered.into_iter().map(DueHook::plain).collect();
        if hooks.is_empty() {
            // The rest are not for a prompt or a search.
            if state.prompt.is_some() || state.search.is_some() {
                return;
            }
            let Some(open) = self.buffers.get_mut(&state.window.buffer) else {
                return;
            };
            hooks = std::mem::take(&mut state.later);
            let due = std::mem::take(&mut open.due);
            hooks.extend(due.into_iter().map(DueHook::plain));
        }
        hooks.retain(|hook| self.modes.is_hooked(&hook.name));
        if hooks.is_empty() {
            return;
        }
        let state = self.sessions.get_mut(&session).expect("it is there");
        if state.hook_runs >= HOOK_CHAIN {
            // Said once; what comes due after it is dropped in silence.
            if state.hook_runs == HOOK_CHAIN {
                state.hook_runs += 1;
                let names: Vec<&str> = hooks.iter().map(|hook| hook.name.as_str()).collect();
                let text = format!(
                    "stopped running hooks, which kept setting one another off: {}",
                    names.join(", ")
                );
                effects.push(Effect::Message { session, text });
            }
            return;
        }
        state.hook_runs += 1;
        // Running them is not the user going on, so what the next command was to
        // find is left for it.
        let (argument, key) = (state.argument, state.invoked);
        let (last, goal) = (state.last, state.window.goal.clone());
        self.run(session, RUN_HOOKS, Asked::Hooks(&hooks), effects);
        if let Some(state) = self.sessions.get_mut(&session) {
            state.argument = argument;
            state.invoked = key;
            state.last = last;
            state.window.goal = goal;
        }
    }
}

/// Replaces a prompt's input, leaving the cursor after it. The change is the user's,
/// to undo as one step with any other the same command made.
fn set_input(prompt: &mut Prompt, input: &str, user: u64, by: Step<'_>) {
    let buffer = &mut prompt.open.buffer;
    let changes = ChangeSet::replace(0..buffer.text().len(), input).expect("the whole text");
    let transaction = Transaction {
        view: Some(prompt.window.view),
        selection: Some(Selection::cursor(input.len())),
        group: Some(by.group),
        ..Transaction::new(
            buffer.version(),
            changes,
            Origin::from(Author::User(user)).via(by.command),
        )
    };
    buffer
        .apply(transaction)
        .expect("a change made for the text as it is fits");
    prompt.window.mark_active = false;
}

fn no_match(session: SessionId) -> Effect {
    Effect::Message {
        session,
        text: "No match".to_owned(),
    }
}

/// What begins the name of a keymap for the prompt of the command named after it.
const PROMPT_KEYS: &str = "prompt:";

/// Most places a buffer keeps by name for scripts.
const MARKERS: usize = 1024;

/// The keymaps that apply to a session's keys, the one looked in first first. While
/// an argument may be added to, its keys come before all others. Then come a
/// prompt's, or without a prompt those of the modes of the buffer `shown`: the minor
/// ones, then the major one. The global ones are last.
fn keymaps_for<'a>(
    state: &Session,
    shown: Option<&'a OpenBuffer>,
    named: &'a BTreeMap<String, Keymap>,
    global: &'a Keymap,
) -> impl Iterator<Item = &'a Keymap> {
    let adding = state.argument.is_some_and(Argument::is_open);
    let argument = adding.then(|| named.get(ARGUMENT_KEYS)).flatten();
    let own = state.prompt.as_ref();
    let own = own.and_then(|one| named.get(&format!("{PROMPT_KEYS}{}", one.command())));
    let prompt = state.prompt.as_ref().and(named.get(MINIBUFFER));
    let offered = state.prompt.is_none() && state.completing.shown();
    let completion = offered.then(|| named.get(COMPLETION_KEYS)).flatten();
    let filling = state.prompt.is_none() && state.window.snippet.is_some();
    let snippet = filling.then(|| named.get(SNIPPET_KEYS)).flatten();
    let modes = shown.filter(|_| state.prompt.is_none());
    let modes = modes
        .into_iter()
        .flat_map(|open| open.modes.layers())
        .filter_map(|mode| named.get(mode));
    argument
        .into_iter()
        .chain(own)
        .chain(prompt)
        .chain(completion)
        .chain(snippet)
        .chain(modes)
        .chain([global])
}

/// Where a key comes among the hints: those most often looked for first, so that a
/// small screen shows them. A letter's plain key, then with Control; letters with
/// Meta, which are seldom wanted, come after all of those.
fn hint_order(key: Key) -> (u8, char, bool, Key) {
    let (class, letter) = match key.code {
        KeyCode::Char(c) if c.is_alphabetic() => (u8::from(key.meta), c),
        KeyCode::Char(c) if c.is_numeric() => (2, c),
        KeyCode::Char(c) if c != ' ' => (4, c),
        _ => (3, ' '),
    };
    let lower = letter.to_lowercase().next().unwrap_or(letter);
    (class, lower, letter != lower, key)
}

/// The settings of a buffer, as a script is given them.
fn owned(settings: BTreeMap<&str, &Setting>) -> Vec<(String, Setting)> {
    let settings = settings.into_iter();
    let settings = settings.map(|(name, value)| (name.to_owned(), value.clone()));
    settings.collect()
}

/// The commands, but the internal ones, with the keys that run them: those of `keymaps`, of which an earlier
/// one takes a sequence from the later ones. Those a script may offer a user come
/// first, apart from the rest.
fn offered<'a>(
    registry: &Registry,
    keymaps: impl Iterator<Item = &'a Keymap>,
) -> (Vec<Offered>, Vec<Offered>) {
    let mut keys: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut taken: Vec<&[Key]> = Vec::new();
    for keymap in keymaps {
        let mut ours = Vec::new();
        for (sequence, command) in keymap.bindings() {
            if taken.contains(&sequence) {
                continue;
            }
            ours.push(sequence);
            let written: Vec<String> = sequence.iter().map(Key::to_string).collect();
            keys.entry(command).or_default().push(written.join(" "));
        }
        taken.extend(ours);
    }
    // A name beginning with % is for code alone: no list or completion has it.
    let listed = registry.iter().filter(|c| !c.name.starts_with('%'));
    let (offered, others): (Vec<_>, Vec<_>) = listed.partition(|command| command.interactive);
    let mut told = |commands: Vec<&Command>| {
        commands
            .into_iter()
            .map(|command| Offered {
                name: command.name.clone(),
                description: command.description.clone(),
                category: command.category.clone(),
                example: command.example.clone(),
                keys: keys.remove(command.name.as_str()).unwrap_or_default(),
            })
            .collect()
    };
    (told(offered), told(others))
}

/// The key that cancels.
fn quit_key() -> Key {
    Key::new(KeyCode::Char('g')).control()
}

/// Tells the outside world about a change to a buffer's text, if there was one.
fn report(buffer: BufferId, applied: Applied, effects: &mut Vec<Effect>) {
    if !applied.changes.is_empty() {
        effects.push(Effect::Changed { buffer, applied });
    }
}

/// What is said of a file for which an earlier run kept unsaved text.
fn recovery_of(name: &str) -> String {
    format!(
        "{name} has unsaved changes from an earlier run: recover-this-file (C-x M-r) puts them back"
    )
}

/// Saves the buffer of a command's context, replacing a file changed by others only
/// to `overwrite` it. One write per buffer is under way at a time, so that an older
/// one can never finish after a newer one.
/// Replaces the buffer's text with what an earlier run kept, as a change like any
/// other. The file is not written.
fn recover(context: &mut Context<'_>) -> Result<(), CommandError> {
    let Some(kept) = &context.open.recovery else {
        return Err(CommandError("There is nothing to recover".to_owned()));
    };
    let len = context.open.buffer.text().len();
    let changes = ChangeSet::replace(0..len, kept.to_string()).expect("the whole text");
    context.apply(changes, Some(Selection::cursor(0)))?;
    context.open.recovered = true;
    context.message("Recovered. Save to keep the text; undo to go back");
    Ok(())
}

fn discard_recovery(context: &mut Context<'_>) -> Result<(), CommandError> {
    if context.open.recovery.take().is_none() {
        return Err(CommandError("There is nothing to discard".to_owned()));
    }
    context.open.recovered = false;
    let path = context.open.path.clone();
    let path = path.expect("only a file has recovered text");
    let every = true;
    context
        .effects
        .push(Effect::DiscardRecovery { path, every });
    context.message("Discarded the recovered text");
    Ok(())
}

pub(crate) fn save(context: &mut Context<'_>, overwrite: bool) -> Result<(), CommandError> {
    let open = &context.open;
    let writes = open.path.is_some() && (overwrite || open.buffer.is_modified());
    if context.before_save && writes && open.writing.is_none() {
        context.then = Some(Then::Save { overwrite });
        return Ok(());
    }
    request_save(
        context.buffer_id,
        context.open,
        context.session,
        overwrite,
        context.writes,
        context.next_request,
        context.effects,
    )
}

fn request_save(
    buffer: BufferId,
    open: &mut OpenBuffer,
    session: SessionId,
    overwrite: bool,
    writes: &mut BTreeMap<RequestId, Write>,
    next_request: &mut u64,
    effects: &mut Vec<Effect>,
) -> Result<(), CommandError> {
    if open.path.is_none() {
        return Err(CommandError(format!(
            "{} has no file to save to",
            open.name
        )));
    }
    if let Some(write) = open.writing.and_then(|request| writes.get_mut(&request)) {
        let overwrite = overwrite || write.again.is_some_and(|(_, before)| before);
        write.again = Some((session, overwrite));
        return Ok(());
    }
    if !overwrite && !open.buffer.is_modified() {
        let text = "(No changes need to be saved)".to_owned();
        effects.push(Effect::Message { session, text });
        return Ok(());
    }
    let wanted = Wanted {
        session,
        overwrite,
        to: None,
    };
    start_write(buffer, open, wanted, writes, next_request, effects);
    Ok(())
}

fn start_write(
    buffer: BufferId,
    open: &mut OpenBuffer,
    wanted: Wanted,
    writes: &mut BTreeMap<RequestId, Write>,
    next_request: &mut u64,
    effects: &mut Vec<Effect>,
) {
    let Wanted {
        session,
        overwrite,
        to,
    } = wanted;
    *next_request += 1;
    let request = RequestId(*next_request);
    let snapshot = open.buffer.snapshot();
    open.writing = Some(request);
    effects.push(Effect::WriteFile {
        request,
        path: to
            .clone()
            .or_else(|| open.path.clone())
            .expect("only a buffer with a path is written"),
        snapshot: snapshot.clone(),
        format: open.buffer.format(),
        expect: match open.stamp {
            _ if overwrite => Expect::Anything,
            // The stamp is of the file the buffer visits, not of another.
            Some(stamp) if to.is_none() => Expect::Same(stamp),
            _ => Expect::Absent,
        },
    });
    writes.insert(
        request,
        Write {
            buffer,
            session,
            snapshot,
            again: None,
            to,
            held: Vec::new(),
            quiet: false,
            asked: false,
            held_back: None,
        },
    );
}

/// Text from outside, with line breaks as the buffer keeps them. A file with mixed
/// line endings takes it as it is.
pub fn as_stored(text: &str, format: FileFormat) -> String {
    match format.line_ending {
        LineEnding::Mixed => text.to_owned(),
        LineEnding::Lf | LineEnding::CrLf | LineEnding::Cr => text.replace("\r\n", "\n"),
    }
}
