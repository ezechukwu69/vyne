//! The editor's core: text, changes, selections, buffers and undo.
//!
//! It does no IO, starts no threads and knows nothing about clients or rendering.
//! See `docs/features/text-model.md`.

mod buffer;
mod change;
mod format;
mod history;
mod selection;
mod text;

pub use buffer::{
    Applied, ApplyError, Buffer, Limits, Origin, Snapshot, Transaction, Version, ViewId,
};
pub use change::{Assoc, ChangeError, ChangeSet, Conflict, Edit, transform};
pub use format::{DecodeError, FileFormat, LineEnding, decode, encode};
pub use history::Author;
pub use selection::{Selection, SelectionRange};
pub use text::Text;
