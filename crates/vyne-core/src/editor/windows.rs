//! A session's windows: how its room is divided among them, and which has the focus.
//!
//! The window with the focus is [`Session::window`], and is what commands act on.
//! The rest are kept beside it, and a [`Layout`] says where each of them is.

use super::{BufferId, Editor, Effect, Session, SessionId, Window};
use crate::buffer::ViewId;

/// The most windows a session may have.
pub const WINDOWS: usize = 16;
/// The fewest lines of text a window made by dividing one in two may show.
const LEAST: usize = 2;
/// The lines a window above another gives up for the line that says what it shows.
const STATUS: usize = 1;
/// The percent of the room divided that the new window gets unless said otherwise.
pub(super) const HALF: u8 = 50;

/// How a window came to be, if a [rule](super::display) made it for a buffer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Made {
    pub(super) buffer: BufferId,
    /// The window that had the focus then, which gets it back.
    from: WindowId,
}

/// What tells one of a session's windows from the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(pub u64);

/// Where the second of two windows is, as seen from the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Divide {
    Below,
    Right,
}

/// What a script asks to be done with the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    /// Divide the window with the focus in two, both showing its buffer.
    Split(Divide),
    /// Close the window with the focus.
    Delete,
    /// Close every window but the one with the focus.
    DeleteOthers,
    /// Move the focus this many windows on, in order, around from the last.
    Other(i64),
    /// Move the focus to the next window, dividing the only one first.
    UseOther,
    /// Put away what the window with the focus shows: close the window if it was
    /// made for it, and otherwise show what it showed before.
    Quit,
}

/// How a session's room is divided among its windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layout {
    Window(WindowId),
    /// Two parts.
    Split {
        divide: Divide,
        /// The percent of the room that the second part gets.
        share: u8,
        first: Box<Layout>,
        second: Box<Layout>,
    },
}

impl Window {
    /// Whether a rule made this window to show a buffer.
    pub(super) fn was_made_for(&self, id: BufferId) -> bool {
        self.made.is_some_and(|made| made.buffer == id)
    }
}

impl Layout {
    /// The windows in order: from left to right and from top to bottom.
    pub fn windows(&self) -> Vec<WindowId> {
        match self {
            Layout::Window(id) => vec![*id],
            Layout::Split { first, second, .. } => {
                let mut windows = first.windows();
                windows.extend(second.windows());
                windows
            }
        }
    }

    /// Puts a new window beside one, in the room that one had, `share` percent of
    /// which it gets.
    fn split(&mut self, id: WindowId, divide: Divide, share: u8, new: WindowId) {
        match self {
            Layout::Window(found) if *found == id => {
                *self = Layout::Split {
                    divide,
                    share,
                    first: Box::new(Layout::Window(id)),
                    second: Box::new(Layout::Window(new)),
                };
            }
            Layout::Window(_) => {}
            Layout::Split { first, second, .. } => {
                first.split(id, divide, share, new);
                second.split(id, divide, share, new);
            }
        }
    }

    /// Takes a window out, giving its room to what shared it. Returns the first of
    /// the windows that got the room. The only window stays.
    fn remove(&mut self, id: WindowId) -> Option<WindowId> {
        let Layout::Split { first, second, .. } = self else {
            return None;
        };
        let rest = match (&**first, &**second) {
            (Layout::Window(found), _) if *found == id => (**second).clone(),
            (_, Layout::Window(found)) if *found == id => (**first).clone(),
            _ => return first.remove(id).or_else(|| second.remove(id)),
        };
        let heir = rest.windows().first().copied();
        *self = rest;
        heir
    }

    /// Says how many lines of text each window shows, of `rows` in all. A window
    /// shows one at least, however little room there is.
    fn arrange(&self, rows: usize, each: &mut impl FnMut(WindowId, usize)) {
        match self {
            Layout::Window(id) => each(*id, rows.max(1)),
            Layout::Split {
                divide,
                share,
                first,
                second,
            } => match divide {
                Divide::Right => {
                    first.arrange(rows, each);
                    second.arrange(rows, each);
                }
                Divide::Below => {
                    let shared = rows.saturating_sub(STATUS);
                    // Neither part is left with next to nothing.
                    let least = LEAST.min(shared / 2);
                    let below = shared.saturating_mul(usize::from(*share)) / 100;
                    let below = below.clamp(least, shared - least);
                    first.arrange(shared - below, each);
                    second.arrange(below, each);
                }
            },
        }
    }
}

impl Session {
    /// How the session's windows are laid out.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Every window of the session, the one with the focus first.
    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        std::iter::once(&self.window).chain(&self.others)
    }

    pub(super) fn windows_mut(&mut self) -> impl Iterator<Item = &mut Window> {
        std::iter::once(&mut self.window).chain(&mut self.others)
    }

    /// Gives the window of this number the focus. Returns whether there is one.
    fn focus(&mut self, id: WindowId) -> bool {
        if self.window.id == id {
            return true;
        }
        let Some(found) = self.others.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        std::mem::swap(&mut self.window, found);
        true
    }
}

impl Editor {
    /// Gives every window of a session its share of the session's lines, and brings
    /// each cursor into view.
    pub(super) fn arrange(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let mut shares = Vec::new();
        state
            .layout
            .arrange(state.height, &mut |id, rows| shares.push((id, rows)));
        for window in state.windows_mut() {
            if let Some(&(_, rows)) = shares.iter().find(|(id, _)| *id == window.id) {
                window.rows = rows;
            }
        }
        for (id, _) in shares {
            self.in_window(session, id, |editor| editor.follow(session));
        }
    }

    /// Does something as though a window of a session had the focus, which it does
    /// not keep. What is done must not close windows.
    pub(super) fn in_window(
        &mut self,
        session: SessionId,
        id: WindowId,
        act: impl FnOnce(&mut Self),
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let focused = state.window.id;
        if !state.focus(id) {
            return;
        }
        act(self);
        if let Some(state) = self.sessions.get_mut(&session) {
            state.focus(focused);
        }
    }

    pub(super) fn change_windows(
        &mut self,
        session: SessionId,
        action: WindowAction,
        effects: &mut Vec<Effect>,
    ) {
        let done = match action {
            WindowAction::Split(divide) => {
                let split = self.split_window(session, divide, HALF, None);
                split.map(drop)
            }
            WindowAction::Quit => {
                self.quit_window(session);
                Ok(())
            }
            WindowAction::Delete => self.delete_window(session),
            WindowAction::DeleteOthers => {
                self.delete_other_windows(session);
                Ok(())
            }
            WindowAction::Other(steps) => {
                self.other_window(session, steps);
                Ok(())
            }
            WindowAction::UseOther => {
                let alone = self
                    .sessions
                    .get(&session)
                    .is_some_and(|state| state.others.is_empty());
                // A window too short to divide is divided the other way.
                if alone
                    && self
                        .split_window(session, Divide::Below, HALF, None)
                        .is_err()
                {
                    // The one window there is serves if it cannot be divided at all.
                    let _ = self.split_window(session, Divide::Right, HALF, None);
                }
                self.other_window(session, 1);
                Ok(())
            }
        };
        if let Err(why) = done {
            let text = why.to_owned();
            effects.push(Effect::Message { session, text });
        }
    }

    /// Divides the window with the focus, which keeps it. The new window shows the
    /// same place in the same buffer, and gets `share` percent of the room. One made
    /// for a buffer, which it is to show next, says so.
    pub(super) fn split_window(
        &mut self,
        session: SessionId,
        divide: Divide,
        share: u8,
        made: Option<BufferId>,
    ) -> Result<WindowId, &'static str> {
        let Some(state) = self.sessions.get_mut(&session) else {
            return Err("The session has ended");
        };
        if state.others.len() + 1 >= WINDOWS {
            return Err("There are too many windows");
        }
        let old = &state.window;
        if divide == Divide::Below && old.rows < 2 * LEAST + STATUS {
            return Err("This window is too small to split");
        }
        self.next_window += 1;
        let new = Window {
            id: WindowId(self.next_window),
            view: ViewId(self.next_view + 1),
            anchor: ViewId(self.next_view + 2),
            mark: ViewId(self.next_view + 3),
            buffer: old.buffer,
            rows: old.rows,
            offsets: old.offsets.clone(),
            goal: None,
            mark_active: false,
            rings: Default::default(),
            previous: old.previous.clone(),
            made: made.map(|buffer| Made {
                buffer,
                from: old.id,
            }),
        };
        self.next_view += 3;
        let buffer = &mut self
            .buffers
            .get_mut(&old.buffer)
            .expect("a window shows an open buffer")
            .buffer;
        for (from, to) in [(old.view, new.view), (old.anchor, new.anchor)] {
            let selection = buffer.selection(from);
            let selection = selection
                .expect("a window's views are attached to its buffer")
                .clone();
            buffer.attach_view(to);
            buffer
                .set_selection(to, buffer.version(), selection)
                .expect("a selection fits the text it was taken from");
        }
        if let Some(mark) = buffer.selection(old.mark).cloned() {
            buffer.attach_view(new.mark);
            buffer
                .set_selection(new.mark, buffer.version(), mark)
                .expect("a selection fits the text it was taken from");
        }
        let id = new.id;
        state.layout.split(old.id, divide, share, id);
        state.others.push(new);
        self.arrange(session);
        Ok(id)
    }

    fn quit_window(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let shown = state.window.buffer;
        let made = state.window.made.filter(|made| made.buffer == shown);
        match made.filter(|_| !state.others.is_empty()) {
            Some(made) => {
                // The only window is not closed, and this is not it.
                let _ = self.delete_window(session);
                self.leave_for(session, made.from);
            }
            None => self.show_previous(session),
        }
    }

    /// Closes a window of a session, which need not have the focus. The only window
    /// stays.
    pub(super) fn close_one(&mut self, session: SessionId, id: WindowId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let focused = state.window.id;
        if focused == id {
            let from = state.window.made.map(|made| made.from);
            if self.delete_window(session).is_ok()
                && let Some(from) = from
            {
                self.leave_for(session, from);
            }
            return;
        }
        if !state.focus(id) {
            return;
        }
        let _ = self.delete_window(session);
        if let Some(state) = self.sessions.get_mut(&session) {
            state.focus(focused);
        }
    }

    fn delete_window(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        let gone = state.window.id;
        let Some(heir) = state.layout.remove(gone) else {
            return Err("This is the only window");
        };
        state.focus(heir);
        state.window.goal = None;
        state.typing = None;
        let at = state.others.iter().position(|window| window.id == gone);
        let window = state
            .others
            .swap_remove(at.expect("it had the focus until now"));
        self.close_window(&window);
        self.arrange(session);
        Ok(())
    }

    fn delete_other_windows(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.layout = Layout::Window(state.window.id);
        for window in std::mem::take(&mut state.others) {
            self.close_window(&window);
        }
        self.arrange(session);
    }

    fn other_window(&mut self, session: SessionId, steps: i64) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let order = state.layout.windows();
        let here = order.iter().position(|&id| id == state.window.id);
        let here = here.expect("the focused window is laid out");
        let count = order.len() as i64;
        let there = (here as i64 + steps.rem_euclid(count)) % count;
        self.leave_for(session, order[there as usize]);
    }

    /// Gives a window the focus as the user chose it, which ends the keys typed of a
    /// sequence and anything else begun in the window left.
    pub(super) fn focus_window(&mut self, session: SessionId, id: WindowId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.window.id == id || !state.windows().any(|window| window.id == id) {
            return;
        }
        state.pending.clear();
        state.menu = None;
        state.reading = None;
        state.argument = None;
        state.last = None;
        self.leave_for(session, id);
    }

    /// Moves the focus to another window of the session.
    pub(super) fn leave_for(&mut self, session: SessionId, id: WindowId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.window.id == id || !state.focus(id) {
            return;
        }
        // What was being done in the window left is over.
        state.window.goal = None;
        state.typing = None;
        self.follow(session);
    }

    /// Detaches the views of a window that is no more.
    pub(super) fn close_window(&mut self, window: &Window) {
        for open in self.buffers.values_mut() {
            open.buffer.detach_view(window.view);
            open.buffer.detach_view(window.anchor);
            open.buffer.detach_view(window.mark);
        }
        for (id, ring) in &window.rings {
            if let Some(open) = self.buffers.get_mut(id) {
                for &view in ring {
                    open.buffer.detach_view(view);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64) -> Layout {
        Layout::Window(WindowId(id))
    }

    fn shares(layout: &Layout, rows: usize) -> Vec<usize> {
        let mut shares = Vec::new();
        layout.arrange(rows, &mut |_, rows| shares.push(rows));
        shares
    }

    #[test]
    fn windows_share_the_lines_less_one_for_each_above_another() {
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Below, HALF, WindowId(2));
        assert_eq!(shares(&layout, 20), [10, 9]);
        layout.split(WindowId(2), Divide::Right, HALF, WindowId(3));
        assert_eq!(shares(&layout, 20), [10, 9, 9]);
        layout.split(WindowId(1), Divide::Below, HALF, WindowId(4));
        assert_eq!(shares(&layout, 20), [5, 4, 9, 9]);
        assert_eq!(layout.windows(), [1, 4, 2, 3].map(WindowId));
        // However little room there is, each shows a line.
        assert_eq!(shares(&layout, 1), [1, 1, 1, 1]);
    }

    #[test]
    fn a_share_other_than_half_leaves_both_parts_a_line_or_two() {
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Below, 25, WindowId(2));
        assert_eq!(shares(&layout, 21), [15, 5]);
        assert_eq!(shares(&layout, 6), [3, 2]);
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Below, 99, WindowId(2));
        assert_eq!(shares(&layout, 21), [2, 18]);
    }

    #[test]
    fn a_window_taken_out_leaves_its_room_to_its_neighbour() {
        let mut layout = window(1);
        assert_eq!(layout.remove(WindowId(1)), None);
        layout.split(WindowId(1), Divide::Below, HALF, WindowId(2));
        layout.split(WindowId(2), Divide::Right, HALF, WindowId(3));
        assert_eq!(layout.remove(WindowId(1)), Some(WindowId(2)));
        assert_eq!(layout.windows(), [2, 3].map(WindowId));
        assert_eq!(layout.remove(WindowId(3)), Some(WindowId(2)));
        assert_eq!(layout, window(2));
    }
}
