//! What a client that draws Vyne does, apart from drawing: it keeps what the server
//! says to show, sends what the user does, and lays out each [`Frame`] in columns
//! and rows of text. A [`Renderer`] draws frames, so that one can be put in place of
//! another without changing what the client does. See `docs/features/client.md`.
//!
//! It decides nothing about editing.

pub mod canvas;
pub mod connection;
mod frame;
mod frontend;
pub mod glide;
pub mod icons;
pub mod image;
pub mod keys;
pub mod layout;
pub mod look;
pub mod menu;
pub mod model;
mod render;
pub mod status;
pub mod surface;
pub mod term;

pub use frame::{
    CandidateRow, Float, Frame, Input, Pane, Panes, Preview, PromptPanel, Run, Space, StatusLine,
    TabLine, TextArea,
};
pub use frontend::{Clipboard, Event, Frontend, PASTE, Window};
pub use render::{Renderer, drive};
