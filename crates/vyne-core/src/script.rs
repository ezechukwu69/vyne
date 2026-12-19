//! Commands that run outside the core, in Scheme: what the core hands over and what
//! it takes back.
//!
//! The core never runs a script. It asks with [`Effect::RunScript`](crate::Effect), and
//! the answer comes back as [`Event::ScriptDone`](crate::Event), so that replaying
//! events needs no script.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use vyne_syntax::Tree;

use crate::argument::Argument;
use crate::buffer::Snapshot;
use crate::change::ChangeSet;
use crate::editor::{BufferId, Program, SessionId, TabAction};
use crate::editor::{WindowAction, WindowState, WorkspaceAction, WorkspaceState};
use crate::format::FileFormat;
use crate::git::{Comparison, GitFile};
use crate::history::UndoTarget;
use crate::key::Key;
use crate::keymap::Keymap;
use crate::kill::{Join, Kill};
use crate::language::{Diagnostic, FileChange, Lens, Query};
use crate::modes::BufferModes;
use crate::modes::DueHook;
use crate::prompt::{Choice, MatchStyle, PromptRequest, PromptSnapshot};
use crate::selection::Selection;
use crate::style::Setting;
use crate::text::Text;

/// Matches a script that was asked for with its outcome. Never used twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ticket(pub u64);

/// A command to run, and everything it may read.
#[derive(Clone, Debug)]
pub struct ScriptCall {
    pub ticket: Ticket,
    pub session: SessionId,
    /// The name the command was run by.
    pub command: String,
    /// The text being typed, for [`SELF_INSERT`](crate::SELF_INSERT).
    pub input: Option<String>,
    pub buffer: BufferId,
    pub name: String,
    pub path: Option<PathBuf>,
    pub format: FileFormat,
    /// The text when the command was run.
    pub snapshot: Snapshot,
    /// The keys the session has typed.
    pub keys: KeyLog,
    /// The window's selection in that text.
    pub selection: Selection,
    /// The syntax of that text, if a grammar has parsed some of it.
    pub tree: Option<Tree>,
    /// What the window folds away of the buffer: each the line some lines are folded
    /// under and the last of them.
    pub folds: Vec<(usize, usize)>,
    /// The folds made by hand there, open or closed, as `folds`.
    pub made_folds: Vec<(usize, usize)>,
    /// The names of the open buffers, oldest first.
    pub buffers: Vec<String>,
    /// The commands a user may be offered, by name.
    pub commands: Vec<Offered>,
    /// The commands there are besides, by name, for help to describe.
    pub others: Vec<Offered>,
    /// The keymaps other than the global one, by name, such as those of modes.
    pub keymaps: Arc<BTreeMap<String, Keymap>>,
    /// Scheme to evaluate in place of calling the command's procedure: see
    /// [`Action::Evaluate`].
    pub code: Option<String>,
    /// The hooks to run in place of calling the command's procedure, if the call is
    /// to run hooks.
    pub hooks: Vec<DueHook>,
    /// The name of the function whose call is being typed at the cursor, if one that
    /// has a line to show.
    pub called: Option<String>,
    /// The modes on in the buffer.
    pub modes: BufferModes,
    /// What the user answered, if the command is run to receive a prompt's answer.
    pub answer: Option<String>,
    /// What the command is told about why it runs: the strings the prompt it answers
    /// kept, or the path in the way of a [write](Action::WriteTo). Otherwise nothing.
    pub data: Vec<String>,
    /// The open buffers as they were, in the order of `buffers`.
    pub states: Vec<BufferState>,
    /// The places the user has marked in the buffer, if any.
    pub mark: Option<Selection>,
    /// Whether moving selects from the mark.
    pub mark_active: bool,
    /// What the user has killed, newest first.
    pub kills: Vec<Kill>,
    /// What the command before this one did, if it matters to the next.
    pub previous: Option<Previous>,
    /// The prompt's candidates, if the buffer is a prompt's input, which is one line.
    pub prompt: Option<PromptSnapshot>,
    /// The universal argument the command was given.
    pub argument: Option<Argument>,
    /// How many lines of text the window shows.
    pub rows: usize,
    /// The session's windows, in the order the focus goes round them.
    pub windows: Vec<WindowState>,
    /// The settings that differ in the buffer from what they are elsewhere.
    pub locals: Vec<(String, Setting)>,
    /// The workspaces, in order.
    pub workspaces: Vec<WorkspaceState>,
    /// Whether a session of an earlier run is kept to be restored.
    pub session_kept: bool,
    /// The folder the session's client was started in.
    pub folder: Option<PathBuf>,
    /// What language servers say of the buffer, in the order of its text.
    pub diagnostics: Vec<Diagnostic>,
    /// What they offer beside its lines, in the order of its text.
    pub lenses: Vec<Lens>,
    /// Whether the buffer is a document of a language server.
    pub served: bool,
    /// The names of those it is a document of.
    pub servers: Vec<String>,
    /// Which of the servers declared as alternatives run, and why, as lines.
    pub server_choices: Arc<Vec<String>>,
    /// Each declared language server: its name, program, "alternative" if a group
    /// does not run it or else nothing, then the major modes it serves.
    pub server_table: Arc<Vec<Vec<String>>>,
    /// The places kept by name in the buffer, and where they were.
    pub markers: Vec<(String, usize)>,
    /// What Git says of the buffer's file, if it is asked and knows of it.
    pub git: Option<Arc<GitFile>>,
    /// How its text differs from the commit's, where that has been found already.
    pub comparison: Option<Arc<Comparison>>,
    /// The debug sessions and breakpoints.
    pub debug: Arc<crate::editor::DebugView>,
    /// Each surface's model and the key of the row its cursor is on.
    pub cursors: Arc<Vec<(String, String, String)>>,
    /// The kind of the element that has the keyboard in the buffer's surface, if it
    /// holds one and one does.
    pub focused: Option<String>,
    /// What is drawn larger of the lines about the cursor, for a client that draws
    /// scaled faces and a buffer that wraps.
    pub spans: crate::Spans,
    /// For rows of wrapped lines that keep their indentation: the comment string.
    pub keep: Option<String>,
}

/// What a script is told of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub name: String,
    pub description: String,
    pub category: String,
    pub example: String,
    /// The key sequences that run it in the buffer, in a fixed order.
    pub keys: Vec<String>,
}

/// What a command is told of one of the open buffers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BufferState {
    pub id: BufferId,
    /// Its file, if it has one.
    pub path: Option<PathBuf>,
    /// Whether its text differs from what was last saved.
    pub modified: bool,
    /// Whether commands are refused when they would change it.
    pub read_only: bool,
    /// How many changes its text has had.
    pub version: u64,
    /// Its text as it was when the command began.
    pub text: Text,
    /// Its major mode, if it has one.
    pub major: Option<String>,
    /// Whether a program started into it is still running.
    pub running: bool,
}

/// How many keys `KeyLog::lossage` keeps.
pub const LOSSAGE: usize = 300;

/// The keys a session has typed, for a script that is to type them again.
#[derive(Clone, Debug, Default)]
pub struct KeyLog {
    /// How many the user has typed in all.
    pub count: u64,
    /// The latest of them, the last last.
    pub recent: VecDeque<Key>,
    /// The keys of the latest commands they ran, as written, each with its command, the
    /// last last: no more than `LOSSAGE` keys in all, and none typed into a secret.
    pub lossage: VecDeque<(String, String)>,
    /// How many have been noted in all, those dropped too.
    pub noted: u64,
    /// Whether the key being taken is one a script fed.
    pub replaying: bool,
}

impl KeyLog {
    /// A line of the buffer of recent keys.
    pub fn line((keys, command): &(String, String)) -> String {
        format!("{keys:<24} {command}")
    }

    /// Notes the keys that ran a command, and drops the oldest past `LOSSAGE` keys.
    pub fn note(&mut self, keys: &[Key], command: &str) {
        let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
        self.lossage.push_back((keys.join(" "), command.to_owned()));
        self.noted += 1;
        let count = |kept: &VecDeque<(String, String)>| {
            kept.iter()
                .map(|(keys, _)| keys.split(' ').count())
                .sum::<usize>()
        };
        while self.lossage.len() > 1 && count(&self.lossage) > LOSSAGE {
            self.lossage.pop_front();
        }
    }
}

/// What a command did that the next one may build on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Previous {
    /// It killed text, which more killing joins.
    Kill,
    /// It yanked the kill this many places before the newest.
    Yank(usize),
    /// It scrolled the window around the cursor, as this step of its round.
    Recenter(u8),
}

/// What a command did. It names no author, view or buffer: the core knows whose
/// command this was.
#[derive(Clone, Debug, Default)]
pub struct ScriptOutcome {
    /// Changes to the text the command was given.
    pub changes: ChangeSet,
    /// The selection afterwards, in the text that those changes give. Without one the
    /// selection only moves as the changes require.
    pub selection: Option<Selection>,
    /// New marks, in the same text, if the command sets them.
    pub mark: Option<Selection>,
    /// Whether moving is to select from the mark, if the command says.
    pub mark_active: Option<bool>,
    /// Whether the marks that `mark` replaces are kept to go back to.
    pub push_mark: bool,
    /// Lines for the message area, in order.
    pub messages: Vec<String>,
    /// What the core is to do after the changes.
    pub actions: Vec<Action>,
    /// Whether the changes are made though the buffer is not for typing in, which a
    /// command asks for where it keeps what the user may not type in, such as a
    /// directory's listing. Never `*messages*` or a prompt.
    pub edit_read_only: bool,
}

/// How a client that asks to leave is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// If unsaved changes would end with the server, its user is asked first.
    Asking,
    /// Once every save is done, and not at all while something is unsaved.
    Saved,
    /// Whatever is unsaved.
    Anyway,
}

/// Something a command asks of the core, which needs the editor as it is by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Go to the mark, and make the latest mark kept before it the mark.
    PopMark,
    /// Scroll so that the cursor's line is this many lines below the window's top.
    ShowCursorAt(usize),
    /// Make these the window's folds, each the line some are folded under and the last
    /// of them, in the text as the command leaves it.
    Fold(Vec<(usize, usize)>),
    /// Fold these away too, and remember each as made by hand: see `Fold`.
    MakeFolds(Vec<(usize, usize)>),
    /// Forget these folds made by hand, and show their lines: see `Fold`.
    ForgetFolds(Vec<(usize, usize)>),
    /// Keep a place by name in the buffer, in the text as the command leaves it.
    SetMarker { name: String, position: usize },
    /// Say that the command scrolled around the cursor, as this step of its round.
    Recentered(u8),
    /// Save the buffer to its file.
    Save,
    /// Save the buffer to its file even if others have changed the file.
    Overwrite,
    /// Write the buffer to the file at this absolute path, which it visits from then
    /// on. If there is a file there and `ask` names a command, nothing is written and
    /// that command is run, its argument the file's true path. Without one the file
    /// is overwritten.
    WriteTo { path: String, ask: Option<String> },
    /// Undo the user's latest change in the buffer.
    Undo,
    /// Redo the change the user last undid in the buffer.
    Redo,
    /// Go to a state the user's changes have brought the buffer's text through.
    UndoTo(UndoTarget),
    /// End the session's connection.
    Disconnect(Leave),
    /// Ask for a Vyne Board window, on a project if one is named.
    OpenBoard(Option<String>),
    /// Show the buffer of this name in the session's window.
    Show(String),
    /// Put back the text an earlier run kept for this file and never saved.
    Recover,
    /// Remove that text.
    DiscardRecovery,
    /// Read the buffer's file again, in place of its text.
    Revert,
    /// The same for another buffer, open when the command began.
    RevertBuffer(BufferId),
    /// Ask the user something.
    Prompt(Box<PromptRequest>),
    /// Show the file at this absolute path in the session's window.
    Open(String),
    /// Put the cursor at the start of this line, counted from one, of what the command
    /// shows or opens.
    ShowAtLine(usize),
    /// The same, then this many bytes into the line. With the text that was about the
    /// line, as [`text_around`](crate::text_around) gives it, the line that now agrees
    /// with it is taken.
    ShowAtPlace {
        line: usize,
        column: usize,
        around: String,
    },
    /// Ask the buffer's language server about the cursor, and run this command with
    /// the answer.
    AskServer { query: Query, then: String },
    /// Run this command next.
    Run(String),
    /// Evaluate this Scheme next, in the buffer the command was run in, as a call
    /// that the session waits for and `C-g` stops.
    Evaluate(String),
    /// Make the buffer of this name, which only the editor changes, hold this text,
    /// with every cursor in it at the start. It is made if there is none, and not
    /// shown. `links` are the stretches of the text, in order and in bytes, to be
    /// shown as leading somewhere.
    SetText {
        name: String,
        text: String,
        links: Vec<Range<usize>>,
        /// For each of `links`, its target and the command that follows it.
        follows: Vec<(String, String)>,
        /// The faces of stretches of the text, in bytes, a later one over an earlier.
        faces: crate::markdown::Faces,
        /// Whether each cursor in it stays on its line instead.
        keep_lines: bool,
        /// The line, counted from zero, that every cursor in it goes to instead.
        line: Option<usize>,
    },
    /// Do something to the tabs of the window with the focus.
    Tab(TabAction),
    /// Give a preview tab to the file this command opens.
    Preview,
    /// Run a program, with its output going into a buffer.
    StartProcess(Program),
    /// Send a signal to the process whose output goes into the buffer of a name, or
    /// with none end it.
    SignalProcess {
        buffer: String,
        signal: Option<String>,
    },
    /// Give the process of a buffer more to read, adding it to the buffer with
    /// `echo`, or with no text end its input.
    WriteProcess {
        buffer: String,
        text: Option<String>,
        echo: bool,
    },
    /// Scroll the terminal of a buffer to the previous or the next shell prompt.
    TerminalPrompt { buffer: String, forward: bool },
    /// Tell the language servers what was done to files.
    FilesChanged(Vec<FileChange>),
    /// Ask the language servers what they would change before this is done to files,
    /// make that, and then run the command, with the data after two strings of the
    /// asking's own: see [`crate::DocumentJob::FilesWillChange`].
    FilesChanging {
        changes: Vec<FileChange>,
        command: String,
        data: Vec<String>,
    },
    /// Search a project, or replace in what was found there.
    Project(crate::project_search::ProjectAction),
    /// Stop the language servers of the buffer, and start them again.
    RestartServers,
    /// Ask the servers of the buffer for what is wrong in the whole project.
    ProjectDiagnostics,
    /// Start, ask, focus or stop a debug session, or set breakpoints.
    Debug(crate::editor::DebugAction),
    /// Ask for the signature of what is being called at the cursor, and show it.
    ShowSignature,
    /// Run the command of the link the editor wrote at the cursor, if it is on one.
    FollowLink,
    /// Show this Markdown beside the cursor, until the session's next key.
    ShowAtCursor(String),
    /// Have a server carry out what the code lens of this key offers in the buffer.
    RunLens { key: u64 },
    /// Tell a server which of what it offered with a question was chosen.
    AnswerServer { token: u64, title: String },
    /// Be asked a server's question that waits for an answer.
    AskWaiting,
    /// Have a server give what is at the cursor this name.
    Rename { name: String },
    /// Have a server lay out the buffer, or what is selected.
    /// Have the language server lay out the buffer; with `save`, then write it without
    /// the hooks of saving, which have run already.
    Format { save: bool },
    /// Have a server carry out the code action of this key.
    RunAction { key: u64 },
    /// Do something about workspaces.
    Workspace(WorkspaceAction),
    /// Make a [segment](crate::Segment) of the status line read this for the
    /// command's buffer: stretches of text, each with the name of a face or none.
    /// Nothing takes it off the line.
    SetSegment {
        name: String,
        spans: Vec<(String, String)>,
    },
    /// Give the command's buffer the keys to show, with what each does, at the foot of
    /// the frame while a window on it has the focus and there is nothing else to say.
    /// None takes the row away.
    SetKeyRow(Vec<(String, String)>),
    /// Turn follow mode of the log buffer of this name on or off.
    ToggleFollow(String),
    /// Close the panel at the bottom if it shows a buffer of one of these names, else
    /// show one of them there.
    ToggleBottomPanel(Vec<String>),
    /// As [`Self::Open`], but from a panel in a window of code, which the keyboard does
    /// not go to.
    OpenBeside(String),
    /// Open, change or end a [surface](crate::ui::Surface), once the command ends.
    Ui(crate::ui::UiAction),
    /// Let the user type in the command's buffer, or not. Before any
    /// [`Action::SetText`] of the same command.
    SetReadOnly(bool),
    /// Watch these directories for the buffer of a name, in place of those it
    /// watched, and run a hook when one changes.
    Watch { name: String, paths: Vec<String> },
    /// Show the buffer the window showed before this one, if there is one.
    ShowPrevious,
    /// Divide, close or move between the session's windows.
    Window(WindowAction),
    /// Close the prompt the command ran in, unanswered.
    ClosePrompt,
    /// Match the input of the prompt in this way.
    SetMatching(MatchStyle),
    /// List what was chosen before first in the prompt, or do not.
    SetHistoryOrder(bool),
    /// Let any text answer the prompt the command asks, which RET gives as it is
    /// where the candidates for it have not come yet.
    AcceptAnyInput,
    /// As `AcceptAnyInput`, with no candidate selected until the user moves to one, so
    /// that RET gives what is typed whatever matches it.
    SuggestOnly,
    /// Draw with the theme the prompt's selected candidate names, while it is open.
    PreviewThemes,
    /// Count what the input of the prompt the command asks matches in its buffer,
    /// for a search onward or back.
    CountMatches(bool),
    /// Forget every answer given to a prompt, those kept between runs too.
    ForgetHistory,
    /// Keep an answer under a name, as a prompt's answers are kept.
    Remember { name: String, answer: String },
    /// Make these the saved defaults of a menu, or with none forget those it had.
    SaveDefaults { menu: String, values: Vec<String> },
    /// The display rules whose procedures matched the buffer the command is showing.
    Matched(Vec<String>),
    /// Show a menu, whose keys take what is typed until one of them is chosen.
    Menu(Box<Menu>),
    /// Give the next key sequence typed to this command, as the strings it is told
    /// of: the keys, and the command they would have run or an empty string.
    /// With `true`, a single key is given, whatever would follow it as bound.
    ReadKey(String, bool),
    /// Edit the buffer in this major mode.
    SetMajorMode(String),
    /// Turn a minor mode on or off in the buffer, or without `on` the other way
    /// round from how it is.
    SetMinorMode { name: String, on: Option<bool> },
    /// Turn a minor mode on or off in some buffer.
    SetMinorModeOf {
        buffer: BufferId,
        name: String,
        on: bool,
    },
    /// Make some buffer read-only or not, and give it a major mode, after the command.
    SetStateOf {
        buffer: BufferId,
        read_only: Option<bool>,
        major: Option<String>,
    },
    /// Run this command once the keys fed with it have been taken.
    AfterKeys(String),
    /// Have the next key typed run this command if it is this one, and otherwise do what
    /// it always does.
    OfferKey(Key, String),
    /// Take these keys, after the command, as if they were typed.
    FeedKeys(Vec<Key>),
    /// From this command on, have what changes the buffer undone as one step, or
    /// with false no longer after it.
    JoinUndo(bool),
    /// Keep text that was removed, a piece for each cursor.
    Kill { pieces: Vec<String>, join: Join },
    /// Keep a copy of text, as a kill of its own that more killing does not join.
    Copy(Vec<String>),
    /// Remember that the kill this many places before the newest was yanked.
    Yanked(usize),
    /// Save this buffer, whichever the command was given, if it has changes.
    SaveBuffer(BufferId),
    /// Close this buffer. Unsaved changes to a file are lost only if `discard` is
    /// the version they were agreed to be lost at.
    KillBuffer {
        buffer: BufferId,
        discard: Option<u64>,
    },
    /// Hand these back with the answer to the prompt asked for beside it.
    PromptData(Vec<String>),
    /// Have the prompt asked for beside it list, after its own candidates, the
    /// symbols of the project that a language server finds for the input.
    PromptSearch,
    /// Say beside the candidates of the prompt asked for, which are paths from this
    /// directory, what Git says has changed.
    PromptMarks(String),
    /// Select this candidate of the prompt the command ran in, after its edits.
    SelectCandidate(Choice),
    /// Answer the prompt the command ran in, after all else it did to it: with the
    /// selected candidate, or with the input as it is.
    Accept { input: bool },
}

/// A menu a script has the session shown: keys, each with what it does. What they
/// mean is the script's affair. Choosing one closes the menu and runs `command`,
/// whose data is then the key and `data`; the command shows the menu again if it is
/// to stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub title: String,
    pub command: String,
    pub entries: Vec<MenuEntry>,
    pub data: Vec<String>,
    /// The entry the arrow keys have chosen, which RET runs; an index of `entries`.
    pub selected: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    /// The heading it is listed under.
    pub group: String,
    /// The key sequence that chooses it.
    pub keys: Vec<Key>,
    pub description: String,
    /// What it stands for or holds, shown after the description, if anything.
    pub value: String,
    /// Whether it is set, such as a switch that is on.
    pub active: bool,
    /// What a menu says of an entry that destroys something, such as "asks first": empty for
    /// one that does not.
    pub danger: String,
    /// Whether it cannot act now; `value` is then why.
    pub off: bool,
}

/// A command as a script declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub description: String,
    pub category: String,
    /// Its use, shown in help: a key sequence or Scheme.
    pub example: String,
    pub interactive: bool,
    pub runs: Runs,
}

/// What a declared command runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// The script's own code, which the core asks for.
    Script,
    /// The Rust helper of this name, which the core runs without waiting.
    Helper(String),
}

/// Keys a script binds to a command, such as `C-x C-s`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The keymap, such as [`MINIBUFFER`](crate::MINIBUFFER), or the global one.
    pub keymap: Option<String>,
    pub keys: String,
    /// The command the keys run, or nothing to take back what they ran.
    pub command: String,
}
