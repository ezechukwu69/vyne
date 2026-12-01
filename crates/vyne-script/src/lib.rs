//! The Scheme runtime that Vyne's commands, modes and interface are written for.
//!
//! [`Runtime`] runs the commands the editor's core asks for, giving them the helpers
//! listed by [`Runtime::documentation`]. See `docs/features/scheme-runtime.md`.

mod context;
mod directories;
mod documentation;
mod helpers;
mod host;
mod projects;
mod redefine;
pub mod repository;
mod runtime;
mod sources;
mod style;
mod syntax;
mod tasks;

pub use documentation::{Documentation, reference, returns};
pub use host::{JobError, JobId, ScriptThread};
pub use runtime::Runtime;
/// The Scheme implementation, for registering helpers and reading values.
pub use steel;
