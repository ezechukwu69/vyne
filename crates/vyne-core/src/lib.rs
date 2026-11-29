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
mod fontlock;
mod format;
mod hints;
mod history;
mod isearch;
mod key;
mod keymap;
mod kill;
mod local;
mod modes;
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
pub use commands::{SOURCE as COMMANDS_SOURCE, helper_names};
pub use editor::{Answered, SAVE_HISTORY_SETTING};
pub use editor::{
    BufferId, BufferMatch, Context, Divide, Edge, Editor, Effect, Event, Layout, MARKS,
    MESSAGE_BYTES, MESSAGE_LINES, MESSAGES, OpenBuffer, Placement, PopupPlace, RequestId, Rule,
    RuleChange, Rules, SELF_INSERT, Session, SessionId, WINDOWS, Window, WindowAction, WindowId,
    as_stored,
};
pub use file::{DirEntry, Expect, FileStamp, Found, Loaded, LoadedFile, WriteError};
pub use fontlock::{LOCKS, Lock, LockChange, Locks};
pub use format::{DecodeError, FileFormat, LineEnding, decode, encode};
pub use hints::{HINT_SETTING, Hint};
pub use history::Author;
pub use key::{Key, KeyCode, KeyParseError};
pub use keymap::{BindError, Keymap, Lookup};
pub use kill::{Join, KILL_BYTES, KILLS, Kill, KillRing};
pub use local::{LOCAL_NAMES, LOCAL_SETTINGS, LocalChange, LocalKey};
pub use modes::{
    BEFORE_SAVE_HOOK, BufferModes, FILE_OPENED_HOOK, Mode, ModeChange, ModeKind, Modes, mode_hook,
};
pub use prompt::{
    CANDIDATES, Candidate, Candidates, Choice, HISTORY_ORDER_SETTING, MATCHING_SETTING, MINIBUFFER,
    Matching, Prompt, PromptRequest, PromptSnapshot,
};
pub use scan::{
    Case, Counted, Direction, MATCHES, Matcher, PatternError, Place, QUERY_BYTES, REACH, Scan,
    Syntax, Tally, count, scan,
};
pub use script::{
    Action, Binding, BufferState, Definition, Menu, MenuEntry, Offered, Previous, Runs, ScriptCall,
    ScriptOutcome, Ticket,
};
pub use search::{
    MARKED, MATCH_FACE, SEARCH_FACE, SEARCH_KEYS, SEARCHES, SearchJob, SearchReport, SearchStatus,
    find_in,
};
pub use selection::{Selection, SelectionRange};
pub use style::{DARK_THEME, Face, LIGHT_THEME, Setting, Style, StyleChange, Theme};
pub use text::Text;
