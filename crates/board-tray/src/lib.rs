//! The tray and menu-bar icon of the engine: the number of live sessions, the number of
//! Needs You cards, Open Board, Pause sync and Quit (docs/board/CLAUDE.md, "UI").
//!
//! The menu is the platform's own, so the keyboard reaches it as the platform allows
//! (on macOS, Control-F8 focuses the menu bar). Each action here is also a command of the
//! Board window (M37's Board window items), through the same engine commands.
//!
//! On macOS the event loop must run on the main thread, and [`run`] does not return
//! until Quit. Elsewhere there is no tray yet, and it says so.

use board_ipc::Status;

/// What the tray asks of whoever runs it. All run on the tray's own thread, so none may
/// take long.
pub struct Actions {
    /// What the engine says of itself, or nothing if it does not answer.
    pub status: Box<dyn Fn() -> Option<Status> + Send + 'static>,
    /// Opens a Board window.
    pub open_board: Box<dyn FnMut()>,
    /// Opens an editor window: on macOS, when Vyne is opened from the Dock or the
    /// Finder while the engine, which runs the app's own program, counts as Vyne running.
    pub open_editor: Box<dyn FnMut()>,
    /// Pauses or resumes syncing.
    pub pause: Box<dyn FnMut(bool)>,
    /// Stops the engine. The tray ends after it.
    pub quit: Box<dyn FnMut()>,
}

/// The words of the menu's first lines, apart from the drawing so that they are tested.
pub fn summary(status: Option<&Status>) -> (String, String) {
    match status {
        None => ("Engine not answering".to_owned(), "Needs You: -".to_owned()),
        Some(status) => (
            match status.sessions {
                1 => "1 agent session".to_owned(),
                n => format!("{n} agent sessions"),
            },
            format!("Needs You: {}", status.needs_you),
        ),
    }
}

#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "macos")]
pub use mac::run;

/// Without a tray for this platform, the engine runs without one.
#[cfg(not(target_os = "macos"))]
pub fn run(_: Actions) -> Result<(), String> {
    Err("the tray icon is built for macOS only so far".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_says_how_many_sessions_and_cards_wait() {
        let status = |sessions, needs_you| Status {
            pid: 1,
            sessions,
            needs_you,
            paused: false,
        };
        assert_eq!(
            summary(Some(&status(1, 0))),
            ("1 agent session".to_owned(), "Needs You: 0".to_owned())
        );
        assert_eq!(summary(Some(&status(3, 2))).0, "3 agent sessions");
        assert_eq!(summary(None).0, "Engine not answering");
    }
}
