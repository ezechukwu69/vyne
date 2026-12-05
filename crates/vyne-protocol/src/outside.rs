//! What a program outside the editor asks of it (M10, `docs/site/outside.md`).

use serde::{Deserialize, Serialize};

/// One request of an outside caller, with who it says it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outside {
    /// The token the user granted. Without one the caller may only read.
    #[serde(default)]
    pub token: Option<String>,
    pub call: Call,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Call {
    /// The commands there are, with what they do. Needs `read`.
    Commands,
    /// The open buffers. Needs `read`.
    Buffers,
    /// The text of a buffer. Needs `read`.
    Read { buffer: String },
    /// Opens a file, by its absolute path, in the caller's own session. Needs `edit`.
    Open { path: String },
    /// Replaces the one place `old` is read in a buffer with `new`. Needs `edit`.
    Edit {
        buffer: String,
        old: String,
        new: String,
    },
    /// Undoes all this caller's edits. Needs `edit`.
    Undo,
    /// Runs a command line as a compilation. Needs `run`.
    Process { line: String },
    /// Runs a command, answering its prompts with `answers` in turn. Needs `eval`.
    Command {
        name: String,
        #[serde(default)]
        answers: Vec<String>,
    },
    /// Evaluates Scheme. Needs `eval`.
    Eval { code: String },
}
