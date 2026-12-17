//! What clients and the Vyne server say to each other, and how it is sent. See
//! `docs/features/protocol.md`.
//!
//! It depends on nothing else of Vyne's: a client can ask only for what these
//! messages express, whatever the editor can do inside.

mod client;
mod frame;
mod link;
mod message;
mod outside;

pub use client::{Client, ClientError, Receiver, Sender};
pub use frame::{FrameError, MAX_FRAME, decode, encode, read_frame, write_frame};
pub use link::{BoardLink, parse_board_link};
pub use message::{
    Attach, BELOW, Candidate, Capabilities, ClientFrame, CloseReason, Conceal, DIVIDE, Element,
    FINE_SHARE, FLOAT, Face, FontAdvances, Hello, Highlight, KeyAction, KeyHint, Line, LineChange,
    MAX_ELEMENT_DEPTH, MAX_VALUE_DEPTH, Menu, MenuEntry, Node, Note, Popup, PopupRow, Position,
    Prompt, RIGHT, Request, SHARE, SPLIT, Search, Segment, Selected, ServerMessage, Sign, Stretch,
    Style, TAB_LINE, TAB_ROWS, Tab, TextWindow, Theme, Value, View, WIDE_SHARE, WindowKind, Within,
    Workspace,
};
pub use message::{Cell, MAX_SURFACE_DEPTH, ModelPage, ModelRow, MouseAction, Surface, UiTarget};
pub use message::{TermColour, TermCopy, TermLink, TermRun, TermScreen};
pub use outside::{Call, Outside};

/// The version of the protocol. A server serves only clients of its version.
pub const VERSION: u32 = 1;
