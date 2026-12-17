//! The editor's core: text, buffers and undo, and the state that events change:
//! sessions, windows, keys and commands.
//!
//! It does no IO, starts no threads and knows nothing about how clients draw. See
//! `docs/features/text-model.md` and `docs/features/state-machine.md`.

pub mod agenda;
mod ansi;
mod argument;
mod bookmark;
mod buffer;
mod change;
mod command;
mod commands;
mod compare;
pub mod decorate;
pub mod diff;
mod editor;
mod editorconfig;
mod file;
mod fill;
mod fontlock;
mod format;
mod git;
mod hints;
mod history;
mod ignore;
mod isearch;
mod key;
mod keymap;
mod kill;
mod language;
mod local;
pub mod local_history;
pub mod markdown;
pub mod markdown_live;
mod modes;
pub mod notes;
pub mod outside;
mod pairs;
pub mod project;
mod project_search;
mod prompt;
pub mod remote;
mod row;
mod scan;
mod script;
mod search;
mod selection;
mod snippet;
mod status;
mod style;
mod syntax;
pub mod terminal;
mod text;
pub mod ui;
mod vim;
mod wrap;

pub use ansi::{Ansi, Printed};
pub use argument::{ARGUMENT_KEYS, Argument};
pub use bookmark::{line_found, text_around};
pub use buffer::{
    Applied, ApplyError, Buffer, Limits, Origin, Snapshot, Transaction, Version, ViewId,
};
pub use change::{Assoc, ChangeError, ChangeSet, Conflict, Edit, transform};
pub use command::{Command, CommandError, CommandFn, RegisterError, Registry, Run};
pub use commands::{SOURCE as COMMANDS_SOURCE, helper_names, reindented};
pub use compare::Change;
pub use editor::{
    Answered, CopyStep, OUTPUT_BYTES, ProcessEnd, ProcessJob, Program, SAVE_HISTORY_SETTING,
    SIGNALS, TERMINAL_ESCAPE, TERMINAL_SIZE, TerminalJob,
};
pub use editor::{Breakpoint, DebugAction, DebugHeard, DebugJob, DebugSession, DebugView, Reach};
pub use editor::{
    BufferId, BufferMatch, Context, Divide, Edge, Editor, Effect, Event, FIND_DIRECTORY, Layout,
    MARKS, MESSAGE_BYTES, MESSAGE_LINES, MESSAGES, OpenBuffer, Placement, PopupPlace, RequestId,
    Rule, RuleChange, Rules, SELF_INSERT, Session, SessionId, Size, WHOLE, WINDOWS, Window,
    WindowAction, WindowId, WindowState, as_stored, percent_of,
};
pub use editor::{CLIPBOARD_BYTES, CLIPBOARD_SETTING};
pub use editor::{COMPLETION_KEYS, Completions};
pub use editor::{
    FIRST_WORKSPACE, Pane, SAVE_WORKSPACES_SETTING, SESSION_RESTORE_SETTING, Shown,
    StoredWorkspace, WORKSPACES, Windows, Workspace, WorkspaceAction, WorkspaceId, WorkspaceState,
};
pub use editor::{SEMANTIC_SETTING, syntax_faces, token_face};
pub use editor::{TAB_LINE_SETTING, TAB_ROWS, Tab, TabAction, tab_labels};
pub use editorconfig::{editorconfig, editorconfig_format, editorconfig_root};
pub use file::{
    DirEntry, Expect, FileStamp, Found, Loaded, LoadedFile, WriteError, age_text, data_directory,
    keep_state_in, size_text, state_directory,
};
pub use fill::{FillLayout, Filling};
pub use fontlock::{LOCKS, Lock, LockChange, Locks, regexp_groups, regexp_lines};
pub use format::{
    AskedFormat, Charset, DecodeError, FileFormat, LineEnding, decode, decode_as, encode,
};
pub use git::{
    COMPARED_BYTES, CompareJob, Comparison, GIT_SETTING, GitFile, GitState, change_mark,
    line_changes, lines_bytes,
};
pub use hints::{HINT_SETTING, Hint};
pub use history::{Author, Reach as UndoReach, UndoState, UndoTarget};
pub use ignore::{Listing, Pattern, patterns, walk};
pub use key::{Key, KeyCode, KeyParseError};
pub use keymap::{BindError, Keymap, Lookup};
pub use kill::{Join, KILL_BYTES, KILLS, Kill, KillRing, joined_pieces};
pub use language::{
    Answer, CompletionItem, Diagnostic, DocumentJob, FileChange, FileEdit, FileOperation, Finding,
    Forward, InlayHint, LANGUAGE_SERVERS_SETTING, LanguageServer, Lens, Location, Operated,
    ProjectSymbol, Query, Rewriting, SERVER_FEATURES, ServerEdit, ServerOffer, ServerSetting,
    ServerSymbol, Severity, SignatureHelp, TextEdit, Token, Unopened,
};
pub use local::{LOCAL_NAMES, LOCAL_SETTINGS, LocalChange, LocalKey};
pub use modes::{
    BEFORE_SAVE_HOOK, BUFFER_KILLED_HOOK, BUFFER_SWITCHED_HOOK, BufferModes, CURSOR_MOVED_HOOK,
    DEBUG_EVENT_HOOK, DIAGNOSTICS_CHANGED_HOOK, DIRECTORY_CHANGED_HOOK, DueHook, FILE_OPENED_HOOK,
    FILE_SAVED_HOOK, HOOKS, IDLE_HOOK, INPUT_MODES, Mode, ModeChange, ModeKind, Modes,
    SESSION_STARTED_HOOK, TEXT_CHANGED_HOOK, exit_hook, mode_hook,
};
pub use project_search::{
    Grammars, HITS, Hit, LINE_BYTES, LineEdit, ProjectAction, ProjectJob, ProjectQuery,
    ProjectReport, grep, plan_replacement,
};
pub use prompt::{
    CANDIDATES, Candidate, Candidates, Choice, HISTORY_ORDER_SETTING, MATCHING_SETTING, MINIBUFFER,
    MatchStyle, Matching, Prompt, PromptRequest, PromptSnapshot, match_texts,
};
pub use scan::{
    Case, Counted, Direction, MATCHES, Matcher, PatternError, Place, QUERY_BYTES, REACH, Scan,
    Syntax, Tally, count, scan,
};
pub use script::{
    Action, Binding, BufferState, Definition, KeyLog, Leave, Menu, MenuEntry, Offered, Previous,
    Runs, ScriptCall, ScriptOutcome, Ticket,
};
pub use search::{
    MARKED, MATCH_FACE, SEARCH_FACE, SEARCH_KEYS, SEARCHES, SearchJob, SearchReport, SearchStatus,
    find_in, matching_lines, occurrences, word_around,
};
pub use selection::{Selection, SelectionRange};
pub use snippet::expand_snippet;
pub use status::{
    SEGMENTS, STATUS_HOOK, STYLE_SETTING, Segment, SegmentChange, SegmentLine, USUAL_STYLE,
};
pub use style::{DARK_THEME, Face, LIGHT_THEME, Setting, Style, StyleChange, Theme, line_weight};
pub use syntax::{GRAMMAR_SETTING, PARSED_BYTES, ParseJob, fold_lines, indent_folds};
pub use text::Text;
pub use vim::{
    WordMotion, enclosing_pair, enclosing_tag, query_replace_matches, replace_in_lines, word_motion,
};
/// The syntax of a text, as [`ParseJob::run`] makes it.
pub use vyne_syntax::Tree;
pub use wrap::{
    FaceFont, Hidden, Rows, Span, Spans, TAB_WIDTH, TAB_WIDTH_SETTING, WRAP_KEEPS_INDENT_SETTING,
    WRAP_SETTING, WRAPPED_BYTES, Widths, breaks, breaks_indented, breaks_spanned, columns, prefix,
};
