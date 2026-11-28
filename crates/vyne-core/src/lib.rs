//! The editor's core: text, buffers and undo, and the state that events change:
//! sessions, windows, keys and commands.
//!
//! It does no IO, starts no threads and knows nothing about how clients draw. See
//! `docs/features/text-model.md` and `docs/features/state-machine.md`.

mod argument;
mod buffer;
mod change;
mod command;
mod commands;
mod editor;
mod file;
mod format;
mod history;
mod isearch;
mod key;
mod keymap;
mod kill;
mod prompt;
mod scan;
mod script;
mod search;
mod selection;
mod style;
mod text;

pub use argument::{ARGUMENT_KEYS, Argument};
pub use buffer::{
    Applied, ApplyError, Buffer, Limits, Origin, Snapshot, Transaction, Version, ViewId,
};
pub use change::{Assoc, ChangeError, ChangeSet, Conflict, Edit, transform};
pub use command::{Command, CommandError, CommandFn, RegisterError, Registry, Run};
pub use commands::helper_names;
pub use editor::{
    BufferId, Context, Editor, Effect, Event, MARKS, MESSAGE_BYTES, MESSAGE_LINES, MESSAGES,
    OpenBuffer, RequestId, SELF_INSERT, Session, SessionId, Window, as_stored,
};
pub use file::{DirEntry, Expect, FileStamp, Found, Loaded, LoadedFile, WriteError};
pub use format::{DecodeError, FileFormat, LineEnding, decode, encode};
pub use history::Author;
pub use key::{Key, KeyCode, KeyParseError};
pub use keymap::{BindError, Keymap, Lookup};
pub use kill::{Join, KILL_BYTES, KILLS, Kill, KillRing};
pub use prompt::{
    CANDIDATES, Candidate, Candidates, Choice, MINIBUFFER, Prompt, PromptRequest, PromptSnapshot,
};
pub use scan::{
    Case, Counted, Direction, MATCHES, Matcher, PatternError, Place, QUERY_BYTES, REACH, Scan,
    Syntax, Tally, count, scan,
};
pub use script::{
    Action, Binding, BufferState, Definition, Previous, Runs, ScriptCall, ScriptOutcome, Ticket,
};
pub use search::{
    MARKED, MATCH_FACE, SEARCH_FACE, SEARCH_KEYS, SEARCHES, SearchJob, SearchReport, SearchStatus,
};
pub use selection::{Selection, SelectionRange};
pub use style::{DARK_THEME, Face, LIGHT_THEME, Setting, Style, StyleChange, Theme};
pub use text::Text;
