//! The graphical client: a window that draws what the server says to show and sends
//! it what is typed. See `docs/features/gui.md`.
//!
//! What a client does is `vyne-client`'s, shared with any other renderer. Here are
//! the command line and the GPUI renderer, which is all of `app`.

pub mod args;
pub mod cli;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod app;
