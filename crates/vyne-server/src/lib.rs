//! The Vyne server: it owns the editor, runs its scripts and file work on other
//! threads, and serves clients. See `docs/features/server.md`.

mod files;
mod outbox;
mod pool;
mod recovery;
mod server;
mod socket;
mod view;

pub use files::{Cancel, FileStore, LocalFiles, canonical};
pub use recovery::{Recovery, default_recovery_directory};
pub use server::{Connector, Options, Server};
pub use socket::{Claim, Listening, claim, connect, default_socket, listen};
pub use view::{LINE_BYTES, PAGE, PAGE_MOST, PAGE_SETTING, SELECTIONS};
