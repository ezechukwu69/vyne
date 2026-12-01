//! Popups: windows that are put away and brought back, their buffers kept. See
//! `docs/features/display-rules.md`.
//!
//! A session has one popup up at most, at an edge of its room as a panel is, or
//! floating over the other windows. It shows only the buffer popped up: another goes
//! to the window the keyboard came from.

use super::windows::{Edge, WindowId};
use super::{BufferId, Editor, Session, SessionId};

/// The percent of the room that a popup at an edge gets unless said otherwise.
const EDGE_SIZE: u8 = 30;
/// The percent of the lines that a floating popup gets unless said otherwise.
const FLOAT_SIZE: u8 = 60;

/// Where a popup comes up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupPlace {
    /// At an edge, taking room from the other windows.
    Edge(Edge),
    /// Over the other windows, which keep their room.
    Float,
}

/// A buffer that has been popped up, and how.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Popup {
    pub(super) buffer: BufferId,
    pub(super) place: PopupPlace,
    pub(super) size: u8,
    /// The size it was popped up with, which balancing goes back to.
    pub(super) spawned: u8,
}

/// A session's popups.
#[derive(Debug, Default)]
pub(crate) struct Popups {
    /// Every buffer popped up, in the order first popped up, which cycling follows.
    pub(super) known: Vec<Popup>,
    /// The one popped up last, which is the one up if any is.
    pub(super) latest: Option<BufferId>,
    /// The window of the one that is up.
    pub(super) up: Option<WindowId>,
}

impl Popups {
    /// The one popped up last, or up now.
    pub(super) fn latest(&self) -> Option<Popup> {
        let latest = self.latest?;
        self.known.iter().copied().find(|p| p.buffer == latest)
    }

    /// The one after the one popped up last, around from the end.
    fn next(&self) -> Option<Popup> {
        let here = self
            .known
            .iter()
            .position(|p| Some(p.buffer) == self.latest);
        let next = here.map_or(0, |here| (here + 1) % self.known.len());
        self.known.get(next).copied()
    }

    /// Forgets a buffer, the one before it taking its turn as the latest.
    pub(super) fn forget(&mut self, buffer: BufferId) {
        let Some(at) = self.known.iter().position(|p| p.buffer == buffer) else {
            return;
        };
        self.known.remove(at);
        if self.latest == Some(buffer) {
            let before = at.checked_sub(1).or(self.known.len().checked_sub(1));
            self.latest = before.map(|before| self.known[before].buffer);
        }
    }
}

impl Session {
    /// The window of the popup that is up, if one is.
    pub fn popup(&self) -> Option<WindowId> {
        self.popups.up
    }

    /// The popup popped up last, or up now, to change.
    pub(super) fn latest_popup(&mut self) -> Option<&mut Popup> {
        let latest = self.popups.latest?;
        self.popups.known.iter_mut().find(|p| p.buffer == latest)
    }

    /// The window floating over the others and the percent of the lines it gets, if
    /// the popup that is up floats.
    pub fn floating(&self) -> Option<(WindowId, u8)> {
        let latest = self.popups.latest()?;
        let window = self.popups.up?;
        (latest.place == PopupPlace::Float).then_some((window, latest.size))
    }
}

impl Editor {
    /// Pops a buffer up where a rule says, in place of any popup that is up. Returns
    /// its window, which does not take the keyboard, or none if there is no room.
    pub(super) fn pop_up(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        place: PopupPlace,
        size: Option<u8>,
    ) -> Option<WindowId> {
        let size = size.unwrap_or(match place {
            PopupPlace::Edge(_) => EDGE_SIZE,
            PopupPlace::Float => FLOAT_SIZE,
        });
        // A client that cannot draw one over the others has it at the bottom.
        let place = match place {
            PopupPlace::Float if !self.sessions.get(&session)?.floats => {
                PopupPlace::Edge(Edge::Bottom)
            }
            place => place,
        };
        let popup = Popup {
            buffer,
            place,
            size,
            spawned: size,
        };
        if !self.raise(session, popup) {
            return None;
        }
        self.sessions.get(&session)?.popup()
    }

    /// Puts a popup up, in place of any that is. Returns whether there was room; if
    /// there was none, what was up before stays so.
    fn raise(&mut self, session: SessionId, mut popup: Popup) -> bool {
        // One popped up as before keeps the size it was since given.
        let state = self.sessions.get(&session);
        let mut known = state.iter().flat_map(|state| &state.popups.known);
        if let Some(known) = known.find(|known| known.buffer == popup.buffer)
            && (known.place, known.spawned) == (popup.place, popup.spawned)
        {
            popup.size = known.size;
        }
        if !self.fits(session, popup) {
            return false;
        }
        self.hide_popup(session);
        let Ok(window) = self.add_window(session, None) else {
            return false;
        };
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        let popups = &mut state.popups;
        match popups.known.iter_mut().find(|p| p.buffer == popup.buffer) {
            Some(known) => *known = popup,
            None => popups.known.push(popup),
        }
        popups.latest = Some(popup.buffer);
        popups.up = Some(window);
        self.arrange(session);
        self.in_window(session, window, |editor| {
            editor.put(session, popup.buffer);
            // What the window copied from has nothing to do with the popup.
            if let Some(state) = editor.sessions.get_mut(&session) {
                state.window.previous.clear();
            }
        });
        true
    }

    /// Puts away the popup that is up, keeping its buffer. The keyboard, if it was
    /// there, goes back where it came from.
    pub(super) fn hide_popup(&mut self, session: SessionId) {
        let window = self.sessions.get(&session).and_then(Session::popup);
        if let Some(window) = window {
            self.close_one(session, window);
        }
    }

    /// Puts the popup up or away. One brought up takes the keyboard.
    pub(super) fn toggle_popup(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        if state.popup().is_some() {
            self.hide_popup(session);
            return Ok(());
        }
        let latest = state.popups.latest();
        self.summon(session, latest)
    }

    /// Brings up the popup after the one up, or with none up the latest.
    pub(super) fn cycle_popup(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        let wanted = match state.popup() {
            Some(_) => state.popups.next(),
            None => state.popups.latest(),
        };
        self.summon(session, wanted)
    }

    /// Puts up a popup the user asked for, and gives it the keyboard.
    fn summon(&mut self, session: SessionId, popup: Option<Popup>) -> Result<(), &'static str> {
        let popup = popup.ok_or("There is no popup to show")?;
        let state = self.sessions.get(&session);
        let there = state.is_some_and(|state| {
            state.popup().is_some() && state.popups.latest == Some(popup.buffer)
        });
        if !there && !self.raise(session, popup) {
            return Err("There is no room for the popup");
        }
        if let Some(window) = self.sessions.get(&session).and_then(Session::popup) {
            self.leave_for(session, window);
        }
        Ok(())
    }
}
