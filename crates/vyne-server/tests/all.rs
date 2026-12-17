//! Every test of the server but the terminal's, which has its own main, in one
//! binary: one link, not one per file, and all of them run at once.

mod common;

mod bookmarks;
mod buffers;
mod clipboard;
mod debug;
mod evil;
mod files;
mod formatting;
mod git;
mod language;
mod markdown_live;
mod open_window;
mod outside;
mod packages;
mod processes;
mod project_results;
mod project_search;
mod remote;
mod scaled;
mod server;
mod testing;
mod session;
mod windows;
mod write_file;
