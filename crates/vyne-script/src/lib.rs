//! The Scheme runtime that Vyne's commands, modes and interface are written for.
//!
//! [`Runtime`] runs the commands the editor's core asks for, giving them the helpers
//! listed by [`Runtime::documentation`]. See `docs/features/scheme-runtime.md`.

mod acp;
mod agenda;
mod board;
mod cargo;
mod context;
mod directories;
mod documentation;
mod forge;
mod forgejo;
mod gitlab;
pub mod health;
mod helpers;
mod host;
mod http;
mod http_client;
mod loading;
mod local_history;
pub mod monitor;
mod notes;
mod outside;
mod packages;
mod pending;
mod projects;
mod redefine;
mod remote_directories;
pub mod remote_forge;
mod remote_hosts;
pub mod repository;
mod review_agent;
mod runtime;
mod sources;
mod spell;
mod split;
mod style;
mod suggest;
mod syntax;
mod tags;
mod tasks;
mod terminals;
mod tools;
mod topics;
mod ui;
mod vcaskpass;
mod vcbisect;
mod vcblame;
mod vcbranch;
mod vcjj;
mod vclog;
mod vcmerge;
mod vcremote;
mod vcs;
mod vcsplit;
mod vcstash;
mod vctodo;

pub use acp::{
    Listing as AcpListing, read_listing as acp_listing, ready_remote_project, remote_hosts,
};
pub use board::{set_board_call, set_board_link, set_board_summary};
pub use documentation::{Documentation, reference, returns};
pub use host::{JobError, JobId, ScriptThread};
pub use packages::{API_VERSION, Load, Packages, Plan, plan};
pub use runtime::Runtime;
/// The Scheme implementation, for registering helpers and reading values.
pub use steel;
pub use terminals::{
    VyneTerminals, queue_agent_terminal, queue_agent_terminal_on, queue_wake, request_jump,
    running_agent_tabs, set_card_lookup, set_run_lookup,
};
pub use vcaskpass::{AskpassPoll, askpass_poll, askpass_request, ssh_askpass_variables};
pub use vcjj::note_socket;
pub use vcmerge::request_mergetool;
pub use vcsplit::{check_tree, request_diffedit};
