//! The Board window. All GPUI that the board uses is here. It draws with Vyne's own font,
//! sizes and theme, which the host reads from Vyne's settings and hands over as a [`Look`]
//! (this crate takes nothing from Vyne's own crates); until it does, with Vyne's Night and
//! Day faces (`docs/design/design-scheme.md`), copied here as constants.
//!
//! It talks to the engine only through `board-ipc` commands, and only `board-sync` changes
//! state. What the screens show and what keys do is `state` and `model`, which need no
//! window and are tested without one; `window` draws them.

use std::path::PathBuf;
use std::sync::Arc;

use board_core::{CardId, ProjectId, Session};

pub mod engine;
pub mod model;
pub mod notify;
pub mod state;
pub mod views;

/// The faces the window draws with, as `0xRRGGBB`: the design scheme's table
/// (`docs/design/design-scheme.md`, "Faces"), copied because this crate takes nothing from
/// Vyne's own crates.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// How much larger than the design's text Vyne's interface text is (1: the same).
    pub text_scale: f32,
    /// How much higher than the design's rows Vyne's lines are (1: the same).
    pub row_scale: f32,
}

impl Palette {
    /// A text size of the design, in Vyne's interface size.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn t(&self, size: f32) -> gpui::Pixels {
        gpui::px((size * self.text_scale).round())
    }

    /// A row height of the design, in Vyne's line height.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn r(&self, height: f32) -> gpui::Pixels {
        gpui::px((height * self.row_scale).round())
    }
}

/// How the window looks: Vyne's interface font, its sizes, and its theme for either
/// appearance, as the host reads them from Vyne's settings. The window follows the last
/// one set with `set_look`.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The interface font family; empty for the system's.
    pub font: String,
    /// The interface text size, in pixels.
    pub size: f32,
    /// The height of a line of text, in pixels, at the editor's font size.
    pub line: f32,
    /// The editor's font size, which `line` is for.
    pub font_size: f32,
    /// The faces for a dark appearance and for a light one.
    pub night: Palette,
    pub day: Palette,
    /// The appearance Vyne is set to, when it is not the system's.
    pub dark: Option<bool>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            font: String::new(),
            size: DESIGN_TEXT,
            line: DESIGN_LINE,
            font_size: DESIGN_TEXT,
            night: NIGHT,
            day: DAY,
            dark: None,
        }
    }
}

/// The interface text size and line height the window was designed at.
pub const DESIGN_TEXT: f32 = 14.;
pub const DESIGN_LINE: f32 = 22.;

impl Look {
    /// The faces for an appearance, with the sizes scaled to Vyne's.
    pub fn palette(&self, dark: bool) -> Palette {
        let base = if self.dark.unwrap_or(dark) {
            self.night
        } else {
            self.day
        };
        Palette {
            text_scale: (self.size / DESIGN_TEXT).clamp(0.5, 4.),
            row_scale: (self.line / DESIGN_LINE).clamp(0.5, 4.),
            ..base
        }
    }

    /// How high a line is for its text, as the editor's lines are.
    pub fn line_ratio(&self) -> f32 {
        (self.line / self.font_size.max(1.)).clamp(1.1, 3.)
    }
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
    text_scale: 1.,
    row_scale: 1.,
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
    text_scale: 1.,
    row_scale: 1.,
};

/// An ACP agent that Vyne can start, as the Agents screen lists it (M46). The window has
/// no part in running it: the host says what it knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpAgent {
    pub name: String,
    pub command: String,
    /// Whether the program is on the PATH.
    pub found: bool,
    /// Whether ACP version 2 is asked for; the agent may answer with 1.
    pub asked_v2: bool,
    /// The version its last connection settled on, if it has been started.
    pub version: Option<u32>,
}

/// A machine an agent can run on, as the host lists them: the hosts of `~/.ssh/config`
/// and the tailnet's machines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// As the Agents run on setting takes it: `ssh:name`, `tailscale:name`.
    pub host: String,
    pub name: String,
    /// What it is: `ssh config`, `tailscale ssh`, `online`…
    pub what: String,
}

/// What only the host (Vyne's window process) can do for the window, so that this crate
/// takes nothing from Vyne's own crates.
/// What shows the terminal of an agent session.
pub type Jump = Arc<dyn Fn(&Session) -> Result<String, String> + Send + Sync>;
/// The agent, its model, the project's directory, the first prompt, and the host to run on
/// with the folder there that projects go in (the Board's Agents run on setting), if any.
pub type Start = Arc<
    dyn Fn(
            &str,
            Option<&str>,
            &std::path::Path,
            &str,
            Option<(&str, &str)>,
        ) -> Result<String, String>
        + Send
        + Sync,
>;

#[derive(Clone)]
pub struct Host {
    /// Shows the terminal an agent session runs in (the session is of origin
    /// `vyne_terminal`). Returns what to tell the user, or why it could not.
    pub jump: Jump,
    /// Starts an agent (by kind, such as `claude-code`), with a model or its own default, in
    /// a Vyne terminal in a directory, with a first prompt; on a host over ssh, in a clone
    /// of the project there, when one is given. Returns what to tell the user, or why it
    /// could not.
    pub start: Start,
    /// The ACP agents Vyne can start, with the version each was given.
    pub acp: Arc<dyn Fn() -> Vec<AcpAgent> + Send + Sync>,
    /// The machines an agent can run on. It may run `tailscale status`, so the window calls
    /// it from its job thread.
    pub machines: Arc<dyn Fn() -> Vec<Machine> + Send + Sync>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Host")
    }
}

/// What a Board window opens on.
#[derive(Clone, Debug)]
pub struct Options {
    /// What the host does for the window, if it does anything.
    pub host: Option<Host>,
    /// The project asked for: by id, or by name.
    pub project: Option<ProjectId>,
    /// A card to open, from a `vyne://board/<project>/<card>` link.
    pub card: Option<CardId>,
    /// The engine's socket.
    pub engine: PathBuf,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod screens;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod screens_work;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod window;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use window::{Dock, DockEvent, DockKind, open, set_look};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_scales_the_design_and_follows_the_appearance_vyne_is_set_to() {
        let look = Look {
            size: 21.,
            line: 33.,
            ..Look::default()
        };
        let p = look.palette(true);
        assert_eq!((p.bg, p.text_scale, p.row_scale), (NIGHT.bg, 1.5, 1.5));
        assert_eq!(look.palette(false).bg, DAY.bg);
        let set = Look {
            dark: Some(false),
            ..look
        };
        assert_eq!(set.palette(true).bg, DAY.bg);
        assert_eq!(Look::default().palette(true).text_scale, 1.);
    }
}
