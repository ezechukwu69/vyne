//! What clients and the Vyne server say to each other, and how it is sent. See
//! `docs/features/protocol.md`.
//!
//! It depends on nothing else of Vyne's: a client can ask only for what these
//! messages express, whatever the editor can do inside.

mod client;
mod frame;
mod message;

pub use client::{Client, ClientError};
pub use frame::{FrameError, MAX_FRAME, decode, encode, read_frame, write_frame};
pub use message::{
    Attach, Candidate, Capabilities, ClientFrame, CloseReason, Element, Face, Hello, Highlight,
    Line, MAX_ELEMENT_DEPTH, MAX_VALUE_DEPTH, Node, Position, Prompt, Request, Search, Selected,
    ServerMessage, Style, TextWindow, Theme, Value, View,
};

/// The version of the protocol. A server serves only clients of its version.
pub const VERSION: u32 = 1;
