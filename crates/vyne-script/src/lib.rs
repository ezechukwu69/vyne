//! The Scheme runtime that Vyne's commands, modes and interface are written for.
//!
//! So far it holds the thread that owns the engine. See
//! `docs/features/scheme-runtime.md`.

mod host;

pub use host::{JobError, JobId, ScriptThread};
/// The Scheme implementation, for registering helpers and reading values.
pub use steel;
