//! The Vyne server: it owns the editor, runs its scripts and file work on other
//! threads, and serves clients. See `docs/features/server.md`.

mod api;
#[cfg(feature = "board")]
mod board;
mod dap;
mod files;
#[cfg(feature = "ghostty")]
mod ghostty;
mod health;
mod history;
#[cfg(feature = "board")]
mod host;
mod launch;
mod lsp;
mod outbox;
mod outside;
#[cfg(feature = "board")]
mod peek;
mod pool;
mod processes;
mod terminals;
pub use terminals::{HELPER as TERMINAL_HELPER, helper as terminal_helper};
mod recovery;
#[cfg(feature = "board")]
mod remote_board;
mod remote_files;
mod server;
mod shell;
mod socket;
mod surfaces;
mod view;
mod workspaces;

pub use api::describe;
pub use files::{Cancel, DirectoryStamp, FileStore, LocalFiles, canonical};
pub use health::{Asked as HealthAsked, health};
pub use history::{default_defaults_file, default_history_file};
pub use launch::{
    TAKEN, agent_args, connect_or_start, request_agent_terminal, request_terminal, request_window,
    serve, write_starter_init,
};
pub use lsp::{LocalSpawn, Process, Spawn};
pub use recovery::{Recovery, default_recovery_directory};
pub use server::{Connector, Options, Server};
pub use socket::{Claim, Listening, claim, connect, default_socket, listen};
pub use view::{LINE_BYTES, PAGE, PAGE_MOST, PAGE_SETTING, SELECTIONS, row_weights};
pub use vyne_script::check_tree;
pub use workspaces::default_workspaces_file;
