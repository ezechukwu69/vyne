//! Every test of the crate but the soak, in one binary: one link, not one per file,
//! and all of them run at once rather than file after file.

mod common;

mod agenda;
mod agent;
mod argument;
mod bindings;
mod buffers;
mod built_ins;
mod commands;
mod cursors;
mod dired;
mod display;
mod explorer;
mod forge;
mod goto_write;
mod guides;
mod help;
mod host;
mod http;
mod interactive;
mod killing;
mod menus;
mod modes;
mod notes;
mod projects;
mod prompts;
mod query_replace;
mod reference;
mod reload;
mod spelling;
mod stability;
mod start;
mod style;
mod symbols;
mod syntax;
mod tasks;
mod text;
mod typing_hooks;
mod ui;
mod undo;
mod vc;
mod vc_jj;
mod windows;
mod words;
mod workspaces;
