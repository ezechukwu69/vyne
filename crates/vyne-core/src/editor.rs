//! The editor's state and the one way to change it: [`Editor::handle`].
//!
//! Handling an event does no IO, starts nothing and reads no clock. Work that needs
//! the outside world is returned as an [`Effect`], and its outcome comes back as
//! another event. The same events therefore always give the same state.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use crate::buffer::{
    Applied, ApplyError, Buffer, Limits, Origin, Snapshot, Transaction, Version, ViewId,
};
use crate::change::{ChangeSet, Edit};
use crate::command::{CommandError, RegisterError, Registry, Run};
use crate::commands;
use crate::file::{Expect, FileStamp, Loaded, WriteError};
use crate::format::{FileFormat, LineEnding};
use crate::history::Author;
use crate::key::{Key, KeyCode};
use crate::keymap::{BindError, Keymap, Lookup};
use crate::script::{Action, Binding, Definition, ScriptCall, ScriptOutcome, Ticket};
use crate::selection::Selection;
use crate::text::Text;

/// One client's connection to the editor, which may outlive any one link to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BufferId(pub u64);

/// Matches a file effect with the event that reports its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestId(pub u64);

/// The command that typing runs.
pub const SELF_INSERT: &str = "self-insert-command";

/// How many insertions by typing one undo reverses at most, as in Emacs.
const TYPING_GROUP: usize = 20;

/// How many lines a window shows until its client says.
const DEFAULT_ROWS: usize = 24;
/// The most a client can say a window shows.
const MAX_ROWS: usize = 1000;

/// The buffer that keeps what the message area has said.
pub const MESSAGES: &str = "*messages*";
/// How many lines of it are kept.
pub const MESSAGE_LINES: usize = 1000;
/// The longest message, in bytes. A longer one is cut.
pub const MESSAGE_BYTES: usize = 16 * 1024;

/// Something that happened.
#[derive(Clone, Debug)]
pub enum Event {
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
    /// Text entered as a whole, by an input method or a paste.
    Text {
        session: SessionId,
        text: String,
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
    /// Time to keep copies of what is not saved. The core reads no clock, so whoever
    /// runs it says when.
    AutoSave,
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
    /// Shows the text this many lines further down, or up if negative, leaving the
    /// cursor where it is.
    Scroll {
        session: SessionId,
        lines: i64,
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
    /// A script binds these keys, replacing what the same sequences ran.
    Bind {
        bindings: Vec<Binding>,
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
    /// Read and decode a file, then send [`Event::FileRead`].
    ReadFile { request: RequestId, path: PathBuf },
    /// Encode and write a file, then send [`Event::FileWritten`].
    WriteFile {
        request: RequestId,
        path: PathBuf,
        snapshot: Snapshot,
        format: FileFormat,
        /// What the file may hold now. Anything else is [`WriteError::Changed`].
        expect: Expect,
    },
    /// Keep a copy of the unsaved text of the file at `path`, in place of the copy
    /// kept before in this run, or with no contents remove that copy. Then send
    /// [`Event::AutoSaved`]. The file itself is not touched.
    AutoSave {
        request: RequestId,
        path: PathBuf,
        contents: Option<(Snapshot, FileFormat)>,
    },
    /// Remove what earlier runs kept for the file at `path`.
    DiscardRecovery { path: PathBuf },
    /// Nobody wants that read any more. Its outcome will be ignored.
    CancelRead { request: RequestId },
    /// A buffer was added, with this text. Sent before any change to it.
    Opened {
        buffer: BufferId,
        snapshot: Snapshot,
    },
    /// A buffer's text changed. Applying every such change in order to a copy of
    /// the text keeps the copy equal to the buffer.
    Changed { buffer: BufferId, applied: Applied },
    /// Show text in a session's message area.
    Message { session: SessionId, text: String },
    /// An [`Event::Edit`] changed nothing.
    EditRejected { buffer: BufferId, error: ApplyError },
    /// The user asked to leave: end the session's connection.
    Disconnect { session: SessionId },
    /// Run a script's command, then send [`Event::ScriptDone`]. Scripts run in the
    /// order asked for.
    RunScript(Box<ScriptCall>),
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
    /// Whether only the editor itself changes the text.
    read_only: bool,
    /// Text an earlier run kept for the file, neither saved nor discarded since.
    recovery: Option<Text>,
    /// Whether it has been put back, so that the next save is the end of it.
    recovered: bool,
    /// The copy this run keeps of the unsaved text.
    copy: RecoveryCopy,
}

/// What this run's recovery copy of a buffer holds.
#[derive(Default)]
struct RecoveryCopy {
    /// The version of the text in the copy, if there is one.
    holds: Option<Version>,
    /// The request under way, and what the copy holds once it is done.
    pending: Option<(RequestId, Option<Version>)>,
    /// Whether the latest request failed, so that only the first failure is told.
    failing: bool,
}

impl OpenBuffer {
    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
}

/// A place showing a buffer, with its own selection there.
#[derive(Clone, Debug)]
pub struct Window {
    pub view: ViewId,
    pub buffer: BufferId,
    /// A second view of the buffer, whose cursor marks the first line shown, so
    /// that the window stays on the same text when the text above it changes.
    pub(crate) anchor: ViewId,
    /// How many lines of text the window shows.
    pub rows: usize,
    /// The columns that moving between lines aims for, while that goes on.
    pub(crate) goal: Option<Vec<usize>>,
}

#[derive(Clone, Copy)]
struct Typing {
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
}

/// Input that arrived while a script ran.
enum Input {
    Key(Key),
    Text(String),
    Invoke(String),
    OpenFile(PathBuf),
}

pub struct Session {
    user: u64,
    window: Window,
    /// The keys of a sequence not yet complete.
    pending: Vec<Key>,
    typing: Option<Typing>,
    running: Option<Running>,
    /// What waits for `running` to finish, in order. Empty without it.
    waiting: VecDeque<Input>,
    /// The latest thing said to the session since its latest input.
    echo: Option<String>,
}

impl Session {
    pub fn user(&self) -> u64 {
        self.user
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn pending_keys(&self) -> &[Key] {
        &self.pending
    }

    /// What the message area shows: the latest message, until the next input.
    pub fn echo(&self) -> Option<&str> {
        self.echo.as_deref()
    }

    /// How many inputs wait for the script command under way.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// The script command under way, which the session's input waits for.
    pub fn running_command(&self) -> Option<&str> {
        self.running
            .as_ref()
            .map(|running| running.command.as_str())
    }
}

/// What a command works on. Nothing about "the current buffer" is global.
pub struct Context<'a> {
    pub session: SessionId,
    /// Whose change it is, if the command makes one.
    pub author: Author,
    /// The name the command was run by.
    pub command: &'a str,
    /// The text being typed, for [`SELF_INSERT`].
    pub input: Option<&'a str>,
    pub buffer_id: BufferId,
    pub(crate) open: &'a mut OpenBuffer,
    pub(crate) window: &'a mut Window,
    /// Changes with the same group are undone together.
    group: u64,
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
        report(self.buffer_id, applied, self.effects);
        Ok(())
    }

    /// Reverses the author's latest change to the buffer, or makes the one last
    /// undone again. Returns what changed, or `None` if there was nothing to do.
    pub(crate) fn revert(&mut self, redo: bool) -> Result<Option<Applied>, ApplyError> {
        if self.open.read_only {
            return Err(ApplyError::ReadOnly);
        }
        let view = Some(self.window.view);
        let buffer = &mut self.open.buffer;
        let applied = if redo {
            buffer.redo(&self.author, view)?
        } else {
            buffer.undo(&self.author, view)?
        };
        if let Some(applied) = &applied {
            report(self.buffer_id, applied.clone(), self.effects);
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

    pub fn message(&mut self, text: impl Into<String>) {
        let session = self.session;
        self.effects.push(Effect::Message {
            session,
            text: text.into(),
        });
    }
}

/// A write under way.
pub(crate) struct Write {
    buffer: BufferId,
    session: SessionId,
    snapshot: Snapshot,
    /// Who asked to save again meanwhile, and whether to overwrite.
    again: Option<(SessionId, bool)>,
}

/// A read under way, and who is waiting to see the file.
struct Read {
    path: PathBuf,
    waiting: Vec<SessionId>,
}

pub struct Editor {
    registry: Registry,
    keymap: Keymap,
    buffers: BTreeMap<BufferId, OpenBuffer>,
    sessions: BTreeMap<SessionId, Session>,
    reads: BTreeMap<RequestId, Read>,
    writes: BTreeMap<RequestId, Write>,
    scratch: BufferId,
    messages: BufferId,
    /// How many of the effects being gathered have had their messages recorded.
    recorded: usize,
    next_buffer: u64,
    next_view: u64,
    next_request: u64,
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
            buffers: BTreeMap::new(),
            sessions: BTreeMap::new(),
            reads: BTreeMap::new(),
            writes: BTreeMap::new(),
            scratch: BufferId(0),
            messages: BufferId(0),
            recorded: 0,
            next_buffer: 0,
            next_view: 0,
            next_request: 0,
            next_group: 0,
            next_ticket: 0,
        };
        editor.scratch = editor.add_buffer("*scratch*", None, Text::new(), FileFormat::default());
        editor.messages = editor.add_buffer(MESSAGES, None, Text::new(), FileFormat::default());
        let messages = editor
            .buffers
            .get_mut(&editor.messages)
            .expect("just added");
        messages.read_only = true;
        // Nothing in it is undone, so it keeps no history to speak of.
        let limits = Limits {
            undo: 1,
            ..Limits::default()
        };
        messages.buffer = Buffer::with_limits(Text::new(), FileFormat::default(), limits);
        editor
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

    /// The first line a session's window shows, counted from zero.
    pub fn first_line(&self, session: SessionId) -> Option<usize> {
        let window = &self.sessions.get(&session)?.window;
        let buffer = &self.buffers.get(&window.buffer)?.buffer;
        let anchor = buffer.selection(window.anchor)?.primary().head;
        Some(buffer.text().line_of(anchor))
    }

    /// Takes in an event and returns what the outside world now has to do. Events
    /// naming a session, buffer or request that does not exist are ignored.
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.recorded = 0;
        self.dispatch(event, &mut effects);
        self.record_messages(&mut effects);
        effects
    }

    fn dispatch(&mut self, event: Event, effects: &mut Vec<Effect>) {
        match event {
            Event::SessionStarted { session, user } => self.start(session, user),
            Event::SessionEnded { session } => self.end(session, effects),
            Event::Key { session, key } => {
                // C-g does not wait: it is the way out of a script that hangs,
                // and of a file that is slow to open.
                if key == quit_key() {
                    self.cancel_reads(session, effects);
                    if self.quit_script(session, effects) {
                        return;
                    }
                }
                self.input(session, Input::Key(key), effects);
            }
            Event::Text { session, text } => {
                self.input(session, Input::Text(text), effects);
            }
            Event::Invoke { session, command } => {
                self.input(session, Input::Invoke(command), effects);
            }
            Event::OpenFile { session, path } => {
                self.input(session, Input::OpenFile(path), effects);
            }
            Event::FileRead { request, result } => self.file_read(request, result, effects),
            Event::FileWritten { request, result } => {
                self.file_written(request, result, effects);
            }
            Event::AutoSave => {
                let buffers: Vec<BufferId> = self.buffers.keys().copied().collect();
                for buffer in buffers {
                    self.keep_copy(buffer, effects);
                }
            }
            Event::AutoSaved { request, result } => self.auto_saved(request, result, effects),
            Event::Viewport { session, rows } => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.window.rows = rows.clamp(1, MAX_ROWS);
                    self.follow(session);
                }
            }
            Event::Scroll { session, lines } => self.scroll(session, lines),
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
            Event::Bind { bindings } => {
                for Binding { keys, command } in bindings {
                    if let Err(error) = self.keymap.bind(&keys, command) {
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
        if !said.is_empty() {
            self.log_messages(&said, effects);
        }
        self.recorded = effects.len();
    }

    /// Adds lines to the messages buffer, dropping the oldest beyond its limit. A
    /// window whose cursor is at the end stays there.
    fn log_messages(&mut self, said: &[String], effects: &mut Vec<Effect>) {
        let id = self.messages;
        let open = self
            .buffers
            .get_mut(&id)
            .expect("the messages buffer stays");
        let buffer = &mut open.buffer;
        let end = buffer.text().len();
        let followers: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| state.window.buffer == id)
            .filter(|(_, state)| {
                let selection = buffer.selection(state.window.view);
                selection.is_some_and(|selection| selection.primary().head == end)
            })
            .map(|(&session, _)| session)
            .collect();

        let mut added = String::new();
        for text in said {
            added.push_str(&as_stored(text, buffer.format()));
            added.push('\n');
        }
        let apply = |buffer: &mut Buffer, changes, effects: &mut Vec<Effect>| {
            let origin = Origin::from(Author::Task("messages".to_owned()));
            let transaction = Transaction::new(buffer.version(), changes, origin);
            let applied = buffer
                .apply(transaction)
                .expect("a change made for the text as it is fits");
            report(id, applied, effects);
        };
        apply(buffer, ChangeSet::insert(end, added), effects);
        // Every message ends its line, so the last line is empty.
        let kept = buffer.text().line_count() - 1;
        if kept > MESSAGE_LINES {
            let cut = buffer.text().line_range(kept - MESSAGE_LINES).start;
            let changes = ChangeSet::new([Edit::new(0..cut, "")]).expect("one edit");
            apply(buffer, changes, effects);
        }
        buffer.mark_saved(&buffer.snapshot());
        let end = buffer.text().len();
        for session in &followers {
            let view = self.sessions[session].window.view;
            buffer
                .set_selection(view, buffer.version(), Selection::cursor(end))
                .expect("the end is within the text");
        }
        // Other windows stay where they were scrolled to.
        for session in followers {
            self.follow(session);
        }
    }

    /// Takes a session's input now, or after the script it is waiting for.
    fn input(&mut self, session: SessionId, input: Input, effects: &mut Vec<Effect>) {
        // So that nothing said before this input outlasts it in the message area.
        self.record_messages(effects);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.running.is_some() {
            state.waiting.push_back(input);
            return;
        }
        // What was said is over once the user goes on.
        state.echo = None;
        match input {
            Input::Key(key) => self.key(session, key, effects),
            Input::Text(text) => {
                state.pending.clear();
                self.run(session, SELF_INSERT, Some(&text), effects);
            }
            Input::Invoke(command) => {
                state.pending.clear();
                self.run(session, &command, None, effects);
            }
            Input::OpenFile(path) => self.open(session, path, effects),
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
        match result {
            Ok(outcome) => self.finish_script(session, running, outcome, effects),
            Err(text) => effects.push(Effect::Message { session, text }),
        }
        // Take up what waited, until another script has to be waited for.
        while let Some(state) = self.sessions.get_mut(&session)
            && state.running.is_none()
            && let Some(input) = state.waiting.pop_front()
        {
            self.input(session, input, effects);
        }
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
        } = running;
        let state = self
            .sessions
            .get_mut(&session)
            .expect("the session was found by its script");
        let open = self
            .buffers
            .get_mut(&buffer_id)
            .expect("a script's buffer stays open");
        let ScriptOutcome {
            changes,
            selection,
            messages,
            actions,
        } = outcome;
        if open.read_only && !changes.is_empty() {
            effects.push(Effect::Message {
                session,
                text: format!("{command} did nothing: {}", ApplyError::ReadOnly),
            });
            return;
        }
        if !changes.is_empty() || selection.is_some() {
            // Others may have changed the buffer since the script was given it.
            let transaction = Transaction {
                view: Some(state.window.view),
                selection,
                group: Some(group),
                ..Transaction::new(
                    base,
                    changes,
                    Origin::from(Author::User(state.user)).via(command.clone()),
                )
            };
            match open.buffer.apply(transaction) {
                Ok(applied) => report(buffer_id, applied, effects),
                Err(error) => {
                    effects.push(Effect::Message {
                        session,
                        text: format!("{command} did nothing: {error}"),
                    });
                    return;
                }
            }
        }
        for text in messages {
            effects.push(Effect::Message { session, text });
        }
        // The buffer may no longer be the one the window shows.
        let mut shown = None;
        for action in actions {
            if let Action::Show(name) = action {
                shown = Some(name);
                continue;
            }
            let mut context = Context {
                session,
                author: Author::User(state.user),
                command: &command,
                input: None,
                buffer_id,
                open,
                window: &mut state.window,
                group,
                previous_goal: None,
                writes: &mut self.writes,
                next_request: &mut self.next_request,
                effects,
            };
            let done = match action {
                Action::Save => save(&mut context, false),
                Action::Overwrite => save(&mut context, true),
                Action::Undo => commands::undo(&mut context),
                Action::Redo => commands::redo(&mut context),
                Action::Disconnect => {
                    context.effects.push(Effect::Disconnect { session });
                    Ok(())
                }
                Action::Recover => recover(&mut context),
                Action::DiscardRecovery => discard_recovery(&mut context),
                Action::Show(_) => unreachable!("taken above"),
            };
            if let Err(error) = done {
                context.message(error.0);
            }
        }
        // Last, since the rest is about the buffer the command ran in.
        if let Some(name) = shown {
            let found = self.buffers.iter().find(|(_, open)| open.name == name);
            match found.map(|(&id, _)| id) {
                Some(id) => self.show(session, id),
                None => effects.push(Effect::Message {
                    session,
                    text: format!("no buffer named {name}"),
                }),
            }
        }
        self.follow(session);
    }

    fn start(&mut self, session: SessionId, user: u64) {
        if self.sessions.contains_key(&session) {
            return;
        }
        let window = Window {
            view: ViewId(self.next_view + 1),
            anchor: ViewId(self.next_view + 2),
            buffer: self.scratch,
            rows: DEFAULT_ROWS,
            goal: None,
        };
        self.next_view += 2;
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
                user,
                window,
                pending: Vec::new(),
                typing: None,
                running: None,
                waiting: VecDeque::new(),
                echo: None,
            },
        );
    }

    fn end(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.remove(&session) else {
            return;
        };
        if let Some(running) = state.running {
            effects.push(Effect::InterruptScript {
                ticket: running.ticket,
            });
        }
        for open in self.buffers.values_mut() {
            open.buffer.detach_view(state.window.view);
            open.buffer.detach_view(state.window.anchor);
        }
        self.cancel_reads(session, effects);
    }

    /// Stops waiting for a session's files, and for reads nobody else wants.
    fn cancel_reads(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        self.reads.retain(|&request, read| {
            let before = read.waiting.len();
            read.waiting.retain(|&waiting| waiting != session);
            let unwanted = read.waiting.is_empty() && before > 0;
            if unwanted {
                effects.push(Effect::CancelRead { request });
            }
            !unwanted
        });
    }

    /// Moves what a window shows as little as brings the cursor into view.
    fn follow(&mut self, session: SessionId) {
        let Some(window) = self.sessions.get(&session).map(|state| &state.window) else {
            return;
        };
        let Some(first) = self.first_line(session) else {
            return;
        };
        let buffer = &self.buffers[&window.buffer].buffer;
        let head = buffer
            .selection(window.view)
            .expect("a window's view is attached to its buffer")
            .primary()
            .head;
        let line = buffer.text().line_of(head);
        if line < first {
            self.show_from(session, line);
        } else if line >= first + window.rows {
            self.show_from(session, line + 1 - window.rows);
        }
    }

    fn scroll(&mut self, session: SessionId, lines: i64) {
        let Some(first) = self.first_line(session) else {
            return;
        };
        let id = self.sessions[&session].window.buffer;
        let last = self.buffers[&id].buffer.text().line_count() - 1;
        let by = usize::try_from(lines.unsigned_abs()).unwrap_or(usize::MAX);
        let line = if lines < 0 {
            first.saturating_sub(by)
        } else {
            first.saturating_add(by).min(last)
        };
        self.show_from(session, line);
    }

    /// Makes `line` the first a session's window shows.
    fn show_from(&mut self, session: SessionId, line: usize) {
        let window = &self.sessions[&session].window;
        let buffer = &mut self
            .buffers
            .get_mut(&window.buffer)
            .expect("a window shows an open buffer")
            .buffer;
        let start = buffer.text().line_range(line).start;
        buffer
            .set_selection(window.anchor, buffer.version(), Selection::cursor(start))
            .expect("a line starts within the current text");
    }

    /// The input state machine: keys gather until they name a command, type a
    /// character, or lead nowhere.
    fn key(&mut self, session: SessionId, key: Key, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // C-g always gets out of a sequence.
        if key == quit_key() {
            state.pending.clear();
        }
        state.pending.push(key);
        match self.keymap.lookup(&state.pending) {
            Lookup::Prefix => {}
            Lookup::Command(command) => {
                let command = command.to_owned();
                state.pending.clear();
                self.run(session, &command, None, effects);
            }
            Lookup::Unbound => {
                let keys = std::mem::take(&mut state.pending);
                match key.typed() {
                    Some(c) if keys.len() == 1 => {
                        let mut buffer = [0; 4];
                        let text = c.encode_utf8(&mut buffer);
                        self.run(session, SELF_INSERT, Some(text), effects);
                    }
                    _ => {
                        state.typing = None;
                        state.window.goal = None;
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

    fn run(
        &mut self,
        session: SessionId,
        name: &str,
        input: Option<&str>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(command) = self.registry.get(name) else {
            effects.push(Effect::Message {
                session,
                text: format!("no command named {name}"),
            });
            return;
        };
        let buffer_id = state.window.buffer;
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
        // One command is one undo step, however many changes it makes.
        let group = typing.map_or_else(
            || {
                self.next_group += 1;
                self.next_group
            },
            |typing| typing.group,
        );
        // Any command ends a run of line movements unless it carries it on.
        let previous_goal = state.window.goal.take();
        // Only a script is told of the other buffers.
        let buffers = match command.run {
            Run::Script => self
                .buffers
                .values()
                .map(|open| open.name.clone())
                .collect(),
            Run::Rust(_) => Vec::new(),
        };
        let open = self
            .buffers
            .get_mut(&buffer_id)
            .expect("a window shows an open buffer");
        let run = match command.run {
            Run::Rust(run) => run,
            Run::Script => {
                self.next_ticket += 1;
                let ticket = Ticket(self.next_ticket);
                let snapshot = open.buffer.snapshot();
                state.running = Some(Running {
                    ticket,
                    command: name.to_owned(),
                    buffer: buffer_id,
                    base: snapshot.version,
                    group,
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
                    selection: open
                        .buffer
                        .selection(state.window.view)
                        .expect("a window's view is attached to its buffer")
                        .clone(),
                    buffers,
                })));
                return;
            }
        };
        let mut context = Context {
            session,
            author: Author::User(state.user),
            command: name,
            input,
            buffer_id,
            open,
            window: &mut state.window,
            group,
            previous_goal,
            writes: &mut self.writes,
            next_request: &mut self.next_request,
            effects,
        };
        if let Err(error) = run(&mut context) {
            context.message(error.0);
        }
        self.follow(session);
    }

    fn open(&mut self, session: SessionId, path: PathBuf, effects: &mut Vec<Effect>) {
        if !self.sessions.contains_key(&session) {
            return;
        }
        if let Some(id) = self.buffer_of(&path) {
            self.forget_waiting(session);
            self.show(session, id);
            return;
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
            },
        );
        effects.push(Effect::ReadFile { request, path });
    }

    fn forget_waiting(&mut self, session: SessionId) {
        for read in self.reads.values_mut() {
            read.waiting.retain(|&waiting| waiting != session);
        }
    }

    fn file_read(
        &mut self,
        request: RequestId,
        result: Result<Loaded, String>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(read) = self.reads.remove(&request) else {
            return;
        };
        let Loaded {
            path,
            file,
            recovery,
        } = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                for session in read.waiting {
                    effects.push(Effect::Message {
                        session,
                        text: format!("cannot open {}: {error}", read.path.display()),
                    });
                }
                return;
            }
        };
        // The file may be open under another spelling of its path.
        if let Some(id) = self.buffer_of(&path) {
            for session in read.waiting {
                self.show(session, id);
            }
            return;
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let (text, format, stamp, note) = match file {
            Some(file) => (file.text, file.format, Some(file.stamp), None),
            None => (Text::new(), FileFormat::default(), None, Some("(New file)")),
        };
        // A copy with nothing the file lacks is of no use.
        let stale = recovery.as_ref() == Some(&text);
        if stale {
            effects.push(Effect::DiscardRecovery { path: path.clone() });
        }
        let recovery = recovery.filter(|_| !stale);
        let found = recovery.is_some().then(|| {
            format!(
                "{name} has unsaved changes from an earlier run: recover-this-file (C-x M-r) puts them back"
            )
        });
        let id = self.add_buffer(&name, Some(path), text, format);
        let open = self.buffers.get_mut(&id).expect("it was just added");
        open.stamp = stamp;
        open.recovery = recovery;
        effects.push(Effect::Opened {
            buffer: id,
            snapshot: self.buffers[&id].buffer.snapshot(),
        });
        for session in read.waiting {
            self.show(session, id);
            for text in note.map(str::to_owned).into_iter().chain(found.clone()) {
                effects.push(Effect::Message { session, text });
            }
        }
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
        let path = open
            .path
            .clone()
            .expect("only a buffer with a path is written");
        let text = match result {
            Ok(stamp) => {
                open.stamp = Some(stamp);
                open.buffer.mark_saved(&write.snapshot);
                if open.recovered {
                    open.recovered = false;
                    open.recovery = None;
                    effects.push(Effect::DiscardRecovery { path: path.clone() });
                }
                format!("Wrote {}", path.display())
            }
            Err(WriteError::Changed) => format!(
                "{} has changed on disk, so it was not written; save-buffer-anyway overwrites it",
                path.display()
            ),
            Err(WriteError::Failed(error)) => {
                format!("cannot write {}: {error}", path.display())
            }
        };
        effects.push(Effect::Message {
            session: write.session,
            text,
        });
        if let Some((session, overwrite)) = write.again
            && open.buffer.is_modified()
        {
            start_write(
                write.buffer,
                open,
                session,
                overwrite,
                &mut self.writes,
                &mut self.next_request,
                effects,
            );
        }
        // A saved buffer needs its copy no longer.
        if self.buffers[&write.buffer].buffer.is_modified() {
            return;
        }
        self.keep_copy(write.buffer, effects);
    }

    /// Asks for a buffer's recovery copy to be made to match it, if it does not and
    /// nothing is already being done to the copy. A saved buffer needs none.
    fn keep_copy(&mut self, id: BufferId, effects: &mut Vec<Effect>) {
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        let Some(path) = &open.path else {
            return;
        };
        let wanted = open.buffer.is_modified().then(|| open.buffer.version());
        if open.copy.pending.is_some() || open.copy.holds == wanted {
            return;
        }
        self.next_request += 1;
        let request = RequestId(self.next_request);
        open.copy.pending = Some((request, wanted));
        effects.push(Effect::AutoSave {
            request,
            path: path.clone(),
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
            let pending = open.copy.pending;
            pending.is_some_and(|(pending, _)| pending == request)
        });
        let Some((&id, open)) = found else {
            return;
        };
        let (_, holds) = open.copy.pending.take().expect("it was just found");
        match result {
            Ok(()) => {
                open.copy.holds = holds;
                open.copy.failing = false;
                // It may have been saved while the copy was being made.
                if !open.buffer.is_modified() {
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

    /// Whether a file or a recovery copy is still being written.
    pub fn is_writing(&self) -> bool {
        !self.writes.is_empty()
            || self
                .buffers
                .values()
                .any(|open| open.copy.pending.is_some())
    }

    /// Shows a buffer in a session's window, keeping any selection it had there.
    fn show(&mut self, session: SessionId, id: BufferId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let open = self.buffers.get_mut(&id).expect("the buffer is open");
        open.buffer.attach_view(state.window.view);
        open.buffer.attach_view(state.window.anchor);
        state.window.buffer = id;
        state.window.goal = None;
        state.typing = None;
        self.follow(session);
    }

    /// Adds a buffer under `name`, or `name<2>` and so on if that is taken.
    fn add_buffer(
        &mut self,
        name: &str,
        path: Option<PathBuf>,
        text: Text,
        format: FileFormat,
    ) -> BufferId {
        let taken = |name: &str| self.buffers.values().any(|open| open.name == name);
        let mut unique = name.to_owned();
        let mut number = 1;
        while taken(&unique) {
            number += 1;
            unique = format!("{name}<{number}>");
        }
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
                read_only: false,
                recovery: None,
                recovered: false,
                copy: RecoveryCopy::default(),
            },
        );
        id
    }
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
    context.effects.push(Effect::DiscardRecovery { path });
    context.message("Discarded the recovered text");
    Ok(())
}

pub(crate) fn save(context: &mut Context<'_>, overwrite: bool) -> Result<(), CommandError> {
    if context.open.path.is_none() {
        return Err(CommandError(format!(
            "{} has no file to save to",
            context.open.name
        )));
    }
    if let Some(write) = context
        .open
        .writing
        .and_then(|request| context.writes.get_mut(&request))
    {
        let overwrite = overwrite || write.again.is_some_and(|(_, before)| before);
        write.again = Some((context.session, overwrite));
        return Ok(());
    }
    if !overwrite && !context.open.buffer.is_modified() {
        context.message("(No changes need to be saved)");
        return Ok(());
    }
    start_write(
        context.buffer_id,
        context.open,
        context.session,
        overwrite,
        context.writes,
        context.next_request,
        context.effects,
    );
    Ok(())
}

fn start_write(
    buffer: BufferId,
    open: &mut OpenBuffer,
    session: SessionId,
    overwrite: bool,
    writes: &mut BTreeMap<RequestId, Write>,
    next_request: &mut u64,
    effects: &mut Vec<Effect>,
) {
    *next_request += 1;
    let request = RequestId(*next_request);
    let snapshot = open.buffer.snapshot();
    open.writing = Some(request);
    effects.push(Effect::WriteFile {
        request,
        path: open
            .path
            .clone()
            .expect("only a buffer with a path is written"),
        snapshot: snapshot.clone(),
        format: open.buffer.format(),
        expect: match open.stamp {
            _ if overwrite => Expect::Anything,
            Some(stamp) => Expect::Same(stamp),
            None => Expect::Absent,
        },
    });
    writes.insert(
        request,
        Write {
            buffer,
            session,
            snapshot,
            again: None,
        },
    );
}

/// Text from outside, with line breaks as the buffer keeps them. A file with mixed
/// line endings takes it as it is.
pub(crate) fn as_stored(text: &str, format: FileFormat) -> String {
    match format.line_ending {
        LineEnding::Mixed => text.to_owned(),
        LineEnding::Lf | LineEnding::CrLf => text.replace("\r\n", "\n"),
    }
}
