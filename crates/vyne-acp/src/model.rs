//! What an agent session looks like to the editor, the same whichever ACP version the
//! connection speaks. The version's own module (`v1`, `v2`) reads its messages into this;
//! the editor's side never learns which one it was, except by [`State::version`].

use serde_json::Value;

use crate::hunks::{self, Hunk};
use crate::version::Version;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Agent,
    Thought,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl ToolStatus {
    pub fn read(word: &str) -> Self {
        match word {
            "in_progress" => Self::Running,
            "paused" => Self::Paused,
            "completed" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// A change to one file that a tool call makes or proposes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileChange {
    pub path: String,
    /// add, delete, modify, move or copy (v1 has only modify and add).
    pub operation: String,
    /// The text before and after, when the agent sent them (v1 always, v2 as a patch).
    pub old: Option<String>,
    pub new: Option<String>,
    /// A patch in text, when that is all v2 sent.
    pub patch: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub status: Option<ToolStatus>,
    pub locations: Vec<String>,
    pub changes: Vec<FileChange>,
    /// What it printed, as text.
    pub output: String,
    pub terminal: Option<String>,
    /// v2: the agent said it can stop this call alone (`tool_call/cancel`).
    pub cancellable: bool,
    /// What it was asked to do, as the agent sent it (`rawInput`), shortened.
    pub input: String,
    /// v2: its changed files have been listed in `State::changed`.
    pub reported: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub role: Role,
    pub id: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Message(Message),
    Tool(ToolCall),
    /// Said by Vyne, not the agent: errors, refusals, what was decided.
    Note(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanEntry {
    pub content: String,
    /// pending, in_progress, completed or cancelled.
    pub status: String,
}

/// Where a turn is. The editor shows this, and a headless run waits for `Idle`.
#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    /// The agent is starting or the connection is being made.
    Starting,
    /// Nothing is running. The reason the last turn stopped, if one did.
    Idle(Option<String>),
    Running,
    /// Waiting for the user (v2 `requires_action`; on v1, a question is pending).
    NeedsYou,
    /// The connection ended, with why.
    Ended(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub current: String,
    /// value and name.
    pub choices: Vec<(String, String)>,
    /// mode, model, thought_level, or another the agent named.
    pub category: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    /// allow_once, allow_always, reject_once or reject_always.
    pub kind: String,
}

/// One file a question is about, with what to do about each hunk.
#[derive(Clone, Debug, PartialEq)]
pub struct FileAsk {
    pub path: String,
    pub old: String,
    pub new: String,
    pub hunks: Vec<Hunk>,
    /// Per hunk: None is not decided, Some(true) accepted, Some(false) rejected.
    pub decided: Vec<Option<bool>>,
}

impl FileAsk {
    pub fn new(path: String, old: String, new: String) -> Self {
        let hunks = hunks::between(&old, &new);
        let decided = vec![None; hunks.len()];
        Self {
            path,
            old,
            new,
            hunks,
            decided,
        }
    }

    /// The text with the accepted hunks applied.
    pub fn result(&self) -> String {
        let accepted: Vec<bool> = self.decided.iter().map(|d| *d == Some(true)).collect();
        hunks::apply(&self.old, &self.hunks, &accepted)
    }
}

/// What a question asks of the user, and how it is answered to the agent.
#[derive(Clone, Debug, PartialEq)]
pub enum AskKind {
    /// `session/request_permission`: answered with one of the agent's options.
    Permission {
        options: Vec<PermissionOption>,
        tool_kind: String,
    },
    /// v1 `fs/write_text_file`: held until the hunks are decided.
    Write,
    /// v1 `terminal/create`: held until the command is allowed.
    Command { command: String, cwd: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: u64,
    /// The agent's request id, answered when this is.
    pub rpc_id: Value,
    pub kind: AskKind,
    pub title: String,
    pub detail: String,
    pub files: Vec<FileAsk>,
    /// v2 agents write their own files, so only the whole edit can be said yes or no to.
    pub whole_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    AllowOnce,
    AllowAlways,
    Deny,
}

/// All of one agent session that the editor shows. Protected by a mutex in [`crate::Agent`].
#[derive(Debug)]
pub struct State {
    pub version: Version,
    pub entries: Vec<Entry>,
    pub plan: Vec<PlanEntry>,
    pub turn: Turn,
    pub asks: Vec<Ask>,
    pub config: Vec<ConfigOption>,
    pub title: String,
    pub session_id: String,
    /// The agent's name and version, as it said them.
    pub agent: String,
    /// What signing in offers: id and name.
    pub auth_methods: Vec<(String, String)>,
    pub commands: Vec<String>,
    /// v2: files the agent says it changed itself, not yet taken by the editor.
    pub changed: Vec<String>,
    pub revision: u64,
    next_ask: u64,
}

impl State {
    pub fn new(version: Version) -> Self {
        Self {
            version,
            entries: Vec::new(),
            plan: Vec::new(),
            turn: Turn::Starting,
            asks: Vec::new(),
            config: Vec::new(),
            title: String::new(),
            session_id: String::new(),
            agent: String::new(),
            auth_methods: Vec::new(),
            commands: Vec::new(),
            changed: Vec::new(),
            revision: 0,
            next_ask: 1,
        }
    }

    pub fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.entries.push(Entry::Note(text.into()));
        self.touch();
    }

    pub fn new_ask_id(&mut self) -> u64 {
        self.next_ask += 1;
        self.next_ask - 1
    }

    /// Adds to a message of this id, or starts it. `replace` makes the text the whole.
    pub fn message(&mut self, role: Role, id: &str, text: &str, replace: bool) {
        let found = self.entries.iter_mut().rev().find_map(|entry| match entry {
            Entry::Message(m) if m.role == role && m.id == id && !id.is_empty() => Some(m),
            _ => None,
        });
        match found {
            Some(m) if replace => m.text = text.to_owned(),
            Some(m) => m.text.push_str(text),
            None => {
                // Chunks that carry no id (v1) join the message just before them.
                if id.is_empty()
                    && let Some(Entry::Message(last)) = self.entries.last_mut()
                    && last.role == role
                {
                    last.text.push_str(text);
                    self.touch();
                    return;
                }
                self.entries.push(Entry::Message(Message {
                    role,
                    id: id.to_owned(),
                    text: text.to_owned(),
                }));
            }
        }
        self.touch();
    }

    /// The tool call of this id, made if there is none.
    pub fn tool(&mut self, id: &str) -> &mut ToolCall {
        let at = self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::Tool(t) if t.id == id));
        let at = at.unwrap_or_else(|| {
            self.entries.push(Entry::Tool(ToolCall {
                id: id.to_owned(),
                ..ToolCall::default()
            }));
            self.entries.len() - 1
        });
        self.touch();
        match &mut self.entries[at] {
            Entry::Tool(tool) => tool,
            _ => unreachable!("found a tool call"),
        }
    }

    /// The status of a tool call of this id, if there is one.
    pub fn tool_status(&self, id: &str) -> Option<ToolStatus> {
        self.entries.iter().find_map(|e| match e {
            Entry::Tool(t) if t.id == id => t.status,
            _ => None,
        })
    }
}

/// Text of at most this many characters, cut at a character with an ellipsis.
pub fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}
