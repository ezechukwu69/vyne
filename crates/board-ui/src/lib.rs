//! The Board window. All GPUI that the board uses is here, and it draws with Vyne's Night
//! and Day faces (`docs/design/design-scheme.md`), copied as constants because this crate
//! takes nothing from Vyne's own crates.
//!
//! It talks to the engine only through `board-ipc` commands, and only `board-sync` changes
//! state. What the screens show and what keys do is `state` and `model`, which need no
//! window and are tested without one; `window` draws them.

use std::path::PathBuf;

use board_core::{CardId, ProjectId};

pub mod engine;
pub mod model;
pub mod notify;
pub mod state;
pub mod views;

/// The faces the window draws with, as `0xRRGGBB`: the design scheme's table
/// (`docs/design/design-scheme.md`, "Faces"), copied because this crate takes nothing from
/// Vyne's own crates.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub raised: u32,
    pub menu_selected: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub subtle: u32,
    pub accent: u32,
    pub key: u32,
    pub error: u32,
    pub warning: u32,
    pub info: u32,
    pub success: u32,
    pub keyword: u32,
    pub kind: u32,
    pub diff_added: u32,
    pub diff_removed: u32,
}

/// Vyne Night.
pub const NIGHT: Palette = Palette {
    bg: 0x0f1115,
    surface: 0x151821,
    raised: 0x1c2029,
    menu_selected: 0x1e2637,
    border: 0x262b36,
    text: 0xe4e7ee,
    muted: 0xa2aaba,
    subtle: 0x6f788a,
    accent: 0x6ee7a8,
    key: 0xffab7a,
    error: 0xff7a85,
    warning: 0xf2c97d,
    info: 0x74b8ff,
    success: 0x6ee7a8,
    keyword: 0xc7a0ff,
    kind: 0x5fdccd,
    diff_added: 0x132b22,
    diff_removed: 0x331c24,
};

/// Vyne Day.
pub const DAY: Palette = Palette {
    bg: 0xffffff,
    surface: 0xf5f6f8,
    raised: 0xeef0f4,
    menu_selected: 0xe3ecfd,
    border: 0xe1e4ea,
    text: 0x1a1e27,
    muted: 0x4b5365,
    subtle: 0x737c8d,
    accent: 0x0f7048,
    key: 0x9a420a,
    error: 0xb4232c,
    warning: 0x805000,
    info: 0x1857b0,
    success: 0x0f7048,
    keyword: 0x6f35b0,
    kind: 0x0a655f,
    diff_added: 0xdff3e6,
    diff_removed: 0xfbe3e4,
};

/// What a Board window opens on.
#[derive(Clone, Debug)]
pub struct Options {
    /// The project asked for: by id, or by name.
    pub project: Option<ProjectId>,
    /// A card to open, from a `vyne://board/<project>/<card>` link.
    pub card: Option<CardId>,
    /// The engine's socket.
    pub engine: PathBuf,
}

#[cfg(target_os = "macos")]
mod screens;
#[cfg(target_os = "macos")]
mod screens_work;
#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
pub use window::open;
