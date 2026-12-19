//! A session's windows: how its room is divided among them, and which has the focus.
//!
//! The window with the focus is [`Session::window`], and is what commands act on.
//! The rest are kept beside it, and a [`Layout`] says where each of them is.
//!
//! A [rule](super::display) may keep a panel at an edge of the room. Panels are held
//! apart from the windows that are split and closed among themselves, and are put
//! around them when the layout is asked for, so they stay at their edges.

use std::collections::BTreeMap;

use super::popups::{Popup, PopupPlace};
use super::tabs::TAB_ROWS;
use super::{BufferId, Editor, Effect, Session, SessionId, Size, Window};
use crate::buffer::ViewId;

/// The most windows a session may have.
pub const WINDOWS: usize = 16;
/// The fewest lines of text a window made by dividing one in two may show.
const LEAST: usize = 2;
/// The lines a window above another gives up for the line that says what it shows.
const STATUS: usize = 1;
/// The whole of a room that is shared. A part of it is counted in ten-thousandths, so
/// that any number of its lines or columns can be said exactly.
pub const WHOLE: u16 = 10_000;
/// The part of the room divided that the new window gets unless said otherwise.
pub(super) const HALF: u16 = WHOLE / 2;
/// The part of the room that a panel gets unless said otherwise.
const PANEL: u16 = WHOLE / 4;
/// The most of a room that a part beside another is given, and the least.
const MOST: u16 = WHOLE / 100 * 95;
const FEWEST: u16 = WHOLE - MOST;
/// More lines, or percent, than there are to take or give.
const ALL: i64 = 10_000;

/// A percent of a room.
pub(super) fn of_percent(percent: u8) -> u16 {
    u16::from(percent.min(100)) * (WHOLE / 100)
}

/// A part of a room to the nearest percent, which leaves the other part one.
pub fn percent_of(share: u16) -> u8 {
    ((u32::from(share) + 50) / 100).clamp(1, 99) as u8
}

/// The least share of `room` that comes to `part` of it.
fn share_for(part: usize, room: usize) -> u16 {
    let whole = usize::from(WHOLE);
    part.saturating_mul(whole).div_ceil(room.max(1)).min(whole) as u16
}

/// How a window came to be, if a [rule](super::display) made it for a buffer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Made {
    pub(super) buffer: BufferId,
    /// The window that had the focus then, which gets it back.
    from: WindowId,
}

/// Where among the other windows one was: how the room it shared was divided, and
/// the windows that shared it.
#[derive(Clone, Debug)]
pub(super) struct Spot {
    divide: Divide,
    share: u16,
    spawned: u16,
    /// Whether it was the second of the two parts.
    second: bool,
    beside: Vec<WindowId>,
}

/// Where a window popped out came from, which docking the popup puts it back to.
#[derive(Clone, Debug)]
pub(super) struct Home {
    seat: Seat,
    made: Option<Made>,
}

#[derive(Clone, Debug)]
enum Seat {
    /// At an edge, with the share it had and the one it was made with.
    Panel(Edge, u16, u16),
    Among(Spot),
}

/// An edge of a session's room at which a panel may be kept. Panels are put around
/// the other windows in this order, so one at the top or bottom spans those at the
/// sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    /// The way a window here is divided from the others.
    pub(super) fn way(self) -> Divide {
        match self {
            Edge::Left | Edge::Right => Divide::Right,
            Edge::Top | Edge::Bottom => Divide::Below,
        }
    }
}

/// A window kept at an edge: there is one at most at each.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Panel {
    window: WindowId,
    /// The share it gets of the room it is put beside.
    size: u16,
    /// The share it was made with, which balancing goes back to.
    spawned: u16,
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
    /// Make the window with the focus a floating popup, or float the popup it is.
    PopOut,
    /// Make the popup that is up a panel or an ordinary window again.
    Dock,
    /// Have the popup that is up come up here instead.
    MovePopup(PopupPlace),
    /// Put the [popup](super::popups) up, or away.
    TogglePopup,
    /// Bring up the popup after the one that is up.
    CyclePopup,
    /// Move the focus to the window of this number.
    Select(WindowId),
    /// Move the focus to the window on this side of the one that has it.
    Toward(Edge),
    /// Give the window with the focus more room, or less if negative, from the
    /// nearest part beside it that way: lines below, and a percent to the right.
    Resize(Divide, i64),
    /// Give the window with the focus all the room it can have one way, or both.
    Maximize(Option<Divide>),
    /// Leave the window with the focus the least room one way, or both.
    Minimize(Option<Divide>),
    /// Give every division the share it was made with.
    Balance,
    /// Move the division beside the window with the focus, so that it shows this
    /// many columns of text.
    Width(usize),
}

/// What a script is told of one of the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowState {
    pub id: WindowId,
    pub buffer: BufferId,
    /// The lines of text it shows.
    pub rows: usize,
    /// The columns of text it has room for, or 0 if its client has not said.
    pub columns: usize,
    /// The first line it shows, counted from zero.
    pub first: usize,
    pub focused: bool,
}

/// How a session's room is divided among its windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layout {
    Window(WindowId),
    /// Two parts.
    Split {
        divide: Divide,
        /// How much of the room the second part gets, of [`WHOLE`].
        share: u16,
        /// The share it was made with, which balancing goes back to.
        spawned: u16,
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

    /// Where each window is, as its left, top, right and bottom in a room that goes
    /// from zero to one each way.
    fn places(&self, room: [f32; 4], found: &mut Vec<(WindowId, [f32; 4])>) {
        match self {
            Layout::Window(id) => found.push((*id, room)),
            Layout::Split {
                divide,
                share,
                first,
                second,
                ..
            } => {
                let [left, top, right, bottom] = room;
                let kept = f32::from(WHOLE.saturating_sub(*share)) / f32::from(WHOLE);
                let (one, two) = match divide {
                    Divide::Right => {
                        let at = left + (right - left) * kept;
                        ([left, top, at, bottom], [at, top, right, bottom])
                    }
                    Divide::Below => {
                        let at = top + (bottom - top) * kept;
                        ([left, top, right, at], [left, at, right, bottom])
                    }
                };
                first.places(one, found);
                second.places(two, found);
            }
        }
    }

    /// The nearest window on one side of a window, of those that share some of its
    /// edge there the one furthest left or up.
    fn beside_of(&self, id: WindowId, side: Edge) -> Option<WindowId> {
        const CLOSE: f32 = 0.001;
        let mut all = Vec::new();
        self.places([0.0, 0.0, 1.0, 1.0], &mut all);
        let here = all.iter().find(|(found, _)| *found == id)?.1;
        // Along the way gone, and across it.
        let (along, across) = match side {
            Edge::Left | Edge::Right => (0, 1),
            Edge::Top | Edge::Bottom => (1, 0),
        };
        let away = |there: [f32; 4]| match side {
            Edge::Left | Edge::Top => here[along] - there[along + 2],
            Edge::Right | Edge::Bottom => there[along] - here[along + 2],
        };
        let found = all.iter().filter(|(_, there)| {
            let shared = there[across + 2].min(here[across + 2]) - there[across].max(here[across]);
            away(*there) > -CLOSE && shared > CLOSE
        });
        let nearest = found.min_by(|(_, one), (_, two)| {
            let by = away(*one).total_cmp(&away(*two));
            by.then(one[across].total_cmp(&two[across]))
        });
        nearest.map(|&(id, _)| id)
    }

    /// These windows with a panel beside them.
    fn beside(self, edge: Edge, panel: Panel) -> Layout {
        let rest = Box::new(self);
        let window = Box::new(Layout::Window(panel.window));
        let other = WHOLE.saturating_sub(panel.size);
        let (divide, share, first, second) = match edge {
            Edge::Left => (Divide::Right, other, window, rest),
            Edge::Right => (Divide::Right, panel.size, rest, window),
            Edge::Top => (Divide::Below, other, window, rest),
            Edge::Bottom => (Divide::Below, panel.size, rest, window),
        };
        Layout::Split {
            divide,
            share,
            spawned: share,
            first,
            second,
        }
    }

    /// Puts a new window beside one, in the room that one had, `share` of which it
    /// gets.
    fn split(&mut self, id: WindowId, divide: Divide, share: u16, new: WindowId) {
        match self {
            Layout::Window(found) if *found == id => {
                *self = Layout::Split {
                    divide,
                    share,
                    spawned: share,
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

    /// Where a window is among the others. The only window is nowhere among them.
    fn spot(&self, id: WindowId) -> Option<Spot> {
        let Layout::Split {
            divide,
            share,
            spawned,
            first,
            second,
        } = self
        else {
            return None;
        };
        let here = |part: &Layout| *part == Layout::Window(id);
        let (is_second, beside) = match (here(first), here(second)) {
            (true, _) => (false, second),
            (_, true) => (true, first),
            _ => return first.spot(id).or_else(|| second.spot(id)),
        };
        Some(Spot {
            divide: *divide,
            share: *share,
            spawned: *spawned,
            second: is_second,
            beside: beside.windows(),
        })
    }

    /// Puts a window back beside the part made of the windows it was beside, if
    /// there is still such a part. Returns whether there is.
    fn put_back(&mut self, spot: &Spot, id: WindowId) -> bool {
        if self.windows() == spot.beside {
            let beside = Box::new(self.clone());
            let window = Box::new(Layout::Window(id));
            let (first, second) = match spot.second {
                true => (beside, window),
                false => (window, beside),
            };
            *self = Layout::Split {
                divide: spot.divide,
                share: spot.share,
                spawned: spot.spawned,
                first,
                second,
            };
            return true;
        }
        match self {
            Layout::Window(_) => false,
            Layout::Split { first, second, .. } => {
                first.put_back(spot, id) || second.put_back(spot, id)
            }
        }
    }

    /// Puts a window back where it was, or if what it was beside has changed since,
    /// beside one of those windows that is left, or else the first window.
    fn restore(&mut self, spot: &Spot, id: WindowId) {
        if self.put_back(spot, id) {
            return;
        }
        let windows = self.windows();
        let left = spot.beside.iter().find(|&one| windows.contains(one));
        let Some(&beside) = left.or(windows.first()) else {
            return;
        };
        let spot = Spot {
            beside: vec![beside],
            ..spot.clone()
        };
        self.put_back(&spot, id);
    }

    /// The lines these windows take up, going by what each shows.
    fn lines(&self, rows: &impl Fn(WindowId) -> usize) -> usize {
        match self {
            Layout::Window(id) => rows(*id),
            Layout::Split {
                divide,
                first,
                second,
                ..
            } => match divide {
                Divide::Right => first.lines(rows),
                Divide::Below => first.lines(rows) + STATUS + second.lines(rows),
            },
        }
    }

    /// Moves the nearest division that runs the way `wanted` says and has the window
    /// on one side, so that the window's side gets `by` more. Returns whether there
    /// is such a division.
    fn resize(
        &mut self,
        id: WindowId,
        wanted: Divide,
        by: i64,
        rows: &impl Fn(WindowId) -> usize,
    ) -> bool {
        let lines = self.lines(rows);
        let Layout::Split {
            divide,
            share,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        let in_second = second.windows().contains(&id);
        let child = if in_second { &mut *second } else { &mut *first };
        if child.resize(id, wanted, by, rows) {
            return true;
        }
        if *divide != wanted || !child.windows().contains(&id) {
            return false;
        }
        // What the second part gains is what the first loses.
        let by = if in_second { by } else { by.saturating_neg() };
        *share = match wanted {
            // Side by side, what is asked for is percents of the width.
            Divide::Right => i64::from(*share)
                .saturating_add(by.saturating_mul(i64::from(WHOLE / 100)))
                .clamp(i64::from(FEWEST), i64::from(MOST)) as u16,
            Divide::Below => {
                let shared = lines.saturating_sub(STATUS).max(1);
                let below = second.lines(rows) as i64;
                share_of(first, second, below.saturating_add(by), shared)
            }
        };
        true
    }

    /// The fewest lines these windows can be given and each still show its least.
    fn fewest(&self) -> usize {
        match self {
            Layout::Window(_) => LEAST,
            Layout::Split {
                divide,
                first,
                second,
                ..
            } => match divide {
                Divide::Right => first.fewest().max(second.fewest()),
                Divide::Below => first.fewest() + STATUS + second.fewest(),
            },
        }
    }

    /// Moves every division that runs the way `wanted` says and has the window on one
    /// side, outermost first, so that the window's side gets all the room it can of
    /// `rows` lines. Returns whether there is such a division.
    fn maximize(&mut self, id: WindowId, wanted: Divide, rows: usize) -> bool {
        let Layout::Split {
            divide,
            share,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        let in_second = second.windows().contains(&id);
        if !in_second && !first.windows().contains(&id) {
            return false;
        }
        let moved = *divide == wanted;
        if moved {
            *share = match wanted {
                Divide::Right if in_second => MOST,
                Divide::Right => FEWEST,
                Divide::Below => {
                    let shared = rows.saturating_sub(STATUS).max(1);
                    let other = if in_second { &*first } else { &*second };
                    let other = other.fewest().min(shared);
                    let below = if in_second { shared - other } else { other };
                    share_for(below, shared)
                }
            };
        }
        let rows = match *divide {
            Divide::Right => rows,
            Divide::Below => {
                let (above, below) = parts(rows, *share);
                if in_second { below } else { above }
            }
        };
        let child = if in_second { second } else { first };
        child.maximize(id, wanted, rows) || moved
    }

    /// The share of the division whose second part starts with the window `before`.
    /// There is one such division at most.
    fn share_mut(&mut self, before: WindowId) -> Option<&mut u16> {
        let Layout::Split {
            share,
            first,
            second,
            ..
        } = self
        else {
            return None;
        };
        if second.windows().first() == Some(&before) {
            return Some(share);
        }
        first.share_mut(before).or_else(|| second.share_mut(before))
    }

    /// Has the division that gave a window its room go back to the share it has now.
    fn keep_made(&mut self, id: WindowId) {
        if let Layout::Split {
            share,
            spawned,
            first,
            second,
            ..
        } = self
        {
            if **second == Layout::Window(id) {
                *spawned = *share;
            }
            first.keep_made(id);
            second.keep_made(id);
        }
    }

    /// The share nearest `wanted` that the division before a window can have, these
    /// windows being given `rows` lines.
    fn fitted(&self, before: WindowId, wanted: u16, rows: usize) -> Option<u16> {
        let Layout::Split {
            divide,
            share,
            first,
            second,
            ..
        } = self
        else {
            return None;
        };
        if second.windows().first() == Some(&before) {
            return Some(match divide {
                Divide::Right => wanted.clamp(FEWEST, MOST),
                Divide::Below => {
                    let shared = rows.saturating_sub(STATUS).max(1);
                    let below = shared * usize::from(wanted.min(WHOLE)) / usize::from(WHOLE);
                    share_of(first, second, below as i64, shared)
                }
            });
        }
        let (one, two) = match divide {
            Divide::Right => (rows, rows),
            Divide::Below => parts(rows, *share),
        };
        first
            .fitted(before, wanted, one)
            .or_else(|| second.fitted(before, wanted, two))
    }

    /// The innermost division between windows side by side that has a window on one
    /// side, these windows being `room` columns wide: the window its second part
    /// starts with, whether the window is in that part, and the columns the two
    /// parts share.
    fn across(&self, id: WindowId, room: usize) -> Option<(WindowId, bool, usize)> {
        let Layout::Split {
            divide,
            share,
            first,
            second,
            ..
        } = self
        else {
            return None;
        };
        let after = second.windows().contains(&id);
        if !after && !first.windows().contains(&id) {
            return None;
        }
        let child = if after { second } else { first };
        // As a client counts them, rounding down what the second part gets.
        let two = room.saturating_mul(usize::from(*share)) / usize::from(WHOLE);
        let right = *divide == Divide::Right;
        let inner = match (right, after) {
            (false, _) => room,
            (true, true) => two,
            (true, false) => room.saturating_sub(two),
        };
        child.across(id, inner).or_else(|| {
            let before = *second.windows().first()?;
            right.then_some((before, after, room))
        })
    }

    /// Gives every division the share it was made with.
    fn balance(&mut self) {
        if let Layout::Split {
            share,
            spawned,
            first,
            second,
            ..
        } = self
        {
            *share = *spawned;
            first.balance();
            second.balance();
        }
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
                ..
            } => match divide {
                Divide::Right => {
                    first.arrange(rows, each);
                    second.arrange(rows, each);
                }
                Divide::Below => {
                    let (above, below) = parts(rows, *share);
                    first.arrange(above, each);
                    second.arrange(below, each);
                }
            },
        }
    }
}

impl Session {
    /// How the session's windows are laid out, panels and a popup at an edge and
    /// all. A floating popup is [over them](Session::floating).
    pub fn layout(&self) -> Layout {
        let windows = around(&self.layout, &self.panels);
        match self.popups.latest().zip(self.popup()) {
            Some((
                Popup {
                    place: PopupPlace::Edge(edge),
                    size,
                    ..
                },
                window,
            )) => windows.beside(
                edge,
                Panel {
                    window,
                    size,
                    spawned: size,
                },
            ),
            _ => windows,
        }
    }

    /// Every window in the order the focus goes round them: as they are laid out,
    /// then one that floats.
    pub fn order(&self) -> Vec<WindowId> {
        let mut order = self.layout().windows();
        order.extend(self.floating().map(|(window, _)| window));
        order
    }

    /// Whether a window is a panel or a popup, which are not split and are never the
    /// only one.
    pub(super) fn is_aside(&self, id: WindowId) -> bool {
        self.edge_of(id).is_some() || self.popup() == Some(id)
    }

    /// Gives panels and a popup at an edge the sizes they have in a layout made
    /// from [`Session::layout`].
    fn keep_sizes(&mut self, shown: &Layout) {
        let Layout::Split {
            share,
            first,
            second,
            ..
        } = shown
        else {
            return;
        };
        for (part, size) in [(first, WHOLE.saturating_sub(*share)), (second, *share)] {
            let Layout::Window(id) = **part else {
                self.keep_sizes(part);
                continue;
            };
            if let Some(edge) = self.edge_of(id) {
                if let Some(panel) = self.panels.get_mut(&edge) {
                    panel.size = size;
                }
            } else if self.popup() == Some(id)
                && let Some(popup) = self.latest_popup()
            {
                popup.size = size;
            }
        }
    }

    /// Has the share a window has now, one way, be the one it was made with.
    fn keep_made(&mut self, id: WindowId, way: Divide) {
        if let Some(edge) = self.edge_of(id) {
            if let Some(panel) = self.panels.get_mut(&edge) {
                panel.spawned = panel.size;
            }
        } else if self.popup() == Some(id) {
            if let Some(popup) = self.latest_popup() {
                match (popup.place, way) {
                    (PopupPlace::Float, Divide::Right) => popup.wide_spawned = popup.wide,
                    _ => popup.spawned = popup.size,
                }
            }
        } else {
            self.layout.keep_made(id);
        }
    }

    /// Gives every division, panel and popup the share it was made with.
    fn balance(&mut self) {
        self.layout.balance();
        for panel in self.panels.values_mut() {
            panel.size = panel.spawned;
        }
        for popup in &mut self.popups.known {
            popup.size = popup.spawned;
            popup.wide = popup.wide_spawned;
        }
    }

    /// The edge a window is kept at, if it is a panel.
    pub fn edge_of(&self, id: WindowId) -> Option<Edge> {
        let mut panels = self.panels.iter();
        panels.find_map(|(&edge, panel)| (panel.window == id).then_some(edge))
    }

    /// The next window that is neither panel nor popup after the one with the focus,
    /// or the first such if that is one of those. None if the focus is in the only
    /// one.
    pub(super) fn next_main(&self) -> Option<WindowId> {
        let order = self.layout.windows();
        match order.iter().position(|&id| id == self.window.id) {
            Some(here) => {
                let next = order[(here + 1) % order.len()];
                (next != self.window.id).then_some(next)
            }
            None => order.first().copied(),
        }
    }

    /// How many windows there are that are neither panels nor popups.
    pub(super) fn main_windows(&self) -> usize {
        self.layout.windows().len()
    }

    /// The window a buffer shown unasked may take over: never the first, at the left
    /// or the top, which is the user's own, nor the one with the focus if that is to
    /// be kept. One made for a buffer comes before others, and then one without the
    /// focus.
    pub(super) fn spare(&self, keeps: bool) -> Option<WindowId> {
        let focused = self.window.id;
        let rest = self.layout.windows().into_iter().skip(1);
        let free = rest.filter(|&id| !(keeps && id == focused));
        free.max_by_key(|&id| {
            let mut windows = self.windows();
            let made = windows.any(|window| window.id == id && window.made.is_some());
            (made, id != focused)
        })
    }

    /// Every window of the session, the one with the focus first.
    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        std::iter::once(&self.window).chain(&self.others)
    }

    pub(super) fn windows_mut(&mut self) -> impl Iterator<Item = &mut Window> {
        std::iter::once(&mut self.window).chain(&mut self.others)
    }

    /// Gives the window of this number the focus. Returns whether there is one.
    pub(super) fn focus(&mut self, id: WindowId) -> bool {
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

/// The columns a panel leaves to the window beside it, where it is asked to be wider than the room allows.
const ASIDE_LEAVES: usize = 30;

impl Editor {
    /// Gives every window of a session its share of the session's lines, and brings
    /// each cursor into view.
    pub(super) fn arrange(&mut self, session: SessionId) {
        let wanted = self.tab_lines_wanted();
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let mut shares = Vec::new();
        state
            .layout()
            .arrange(state.height, &mut |id, rows| shares.push((id, rows)));
        if let Some((window, size)) = state.floating() {
            shares.push((window, float_rows(state.height, size)));
        }
        // Panels and popups have none, and a window too low keeps its lines.
        let tabbed = match wanted && state.tab_lines {
            true => state.layout.windows(),
            false => Vec::new(),
        };
        for window in state.windows_mut() {
            if let Some(&(_, rows)) = shares.iter().find(|(id, _)| *id == window.id) {
                window.tab_line = tabbed.contains(&window.id) && rows >= TAB_ROWS + LEAST;
                window.rows = rows - if window.tab_line { TAB_ROWS } else { 0 };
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
            WindowAction::PopOut => self.pop_out(session),
            WindowAction::Dock => self.dock_popup(session),
            WindowAction::MovePopup(place) => self.move_popup(session, place),
            WindowAction::TogglePopup => self.toggle_popup(session),
            WindowAction::CyclePopup => self.cycle_popup(session),
            WindowAction::Select(id) => self.select_window(session, id),
            WindowAction::Toward(side) => {
                let state = self.sessions.get(&session);
                let beside =
                    state.and_then(|state| state.layout().beside_of(state.window.id, side));
                match beside {
                    Some(id) => self.select_window(session, id),
                    None => Ok(()),
                }
            }
            WindowAction::Resize(divide, by) => self.resize_window(session, divide, by),
            WindowAction::Maximize(way) => self.stretch_window(session, way, true),
            WindowAction::Minimize(way) => self.stretch_window(session, way, false),
            WindowAction::Balance => {
                if let Some(state) = self.sessions.get_mut(&session) {
                    state.balance();
                    self.arrange(session);
                }
                Ok(())
            }
            WindowAction::Width(columns) => self.set_width(session, columns),
            WindowAction::Delete => self.delete_window(session),
            WindowAction::DeleteOthers => self.delete_other_windows(session),
            WindowAction::Other(steps) => {
                self.other_window(session, steps);
                Ok(())
            }
            WindowAction::UseOther => {
                let alone = self
                    .sessions
                    .get(&session)
                    .is_some_and(|state| state.next_main().is_none());
                // A window too short to divide is divided the other way.
                if alone
                    && self
                        .split_window(session, Divide::Below, HALF, None)
                        .is_err()
                {
                    // The one window there is serves if it cannot be divided at all.
                    let _ = self.split_window(session, Divide::Right, HALF, None);
                }
                let next = self.sessions.get(&session).and_then(Session::next_main);
                if let Some(next) = next {
                    self.leave_for(session, next);
                }
                Ok(())
            }
        };
        if let Err(why) = done {
            let text = why.to_owned();
            effects.push(Effect::Message { session, text });
        }
    }

    /// Divides the window with the focus, which keeps it. The new window shows the
    /// same place in the same buffer, and gets `share` of the room. One made
    /// for a buffer, which it is to show next, says so.
    pub(super) fn split_window(
        &mut self,
        session: SessionId,
        divide: Divide,
        share: u16,
        made: Option<BufferId>,
    ) -> Result<WindowId, &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Err("The session has ended");
        };
        if state.others.len() + 1 >= WINDOWS {
            return Err("There are too many windows");
        }
        let old = &state.window;
        if state.edge_of(old.id).is_some() {
            return Err("A panel cannot be split");
        }
        if state.popup() == Some(old.id) {
            return Err("A popup cannot be split");
        }
        if divide == Divide::Below && old.lines_taken() < 2 * LEAST + STATUS {
            return Err("This window is too small to split");
        }
        let old = old.id;
        let id = self.add_window(session, made)?;
        if let Some(state) = self.sessions.get_mut(&session) {
            state.layout.split(old, divide, share, id);
        }
        self.arrange(session);
        Ok(id)
    }

    /// Makes a panel at an edge for a buffer, which it shows. None if there is no
    /// room for it.
    pub(super) fn make_panel(
        &mut self,
        session: SessionId,
        edge: Edge,
        asked: Option<Size>,
        buffer: BufferId,
    ) -> Option<WindowId> {
        let state = self.sessions.get(&session)?;
        if state.others.len() + 1 >= WINDOWS || state.panels.contains_key(&edge) {
            return None;
        }
        let size = match asked {
            Some(Size::Percent(percent)) => of_percent(percent),
            _ => PANEL,
        };
        // Every window is to be left with a line or two.
        let mut panels = state.panels.clone();
        let window = WindowId(self.next_window + 1);
        let spawned = size;
        panels.insert(
            edge,
            Panel {
                window,
                size,
                spawned,
            },
        );
        if !fit(&around(&state.layout, &panels), state.height) {
            return None;
        }
        let id = self.add_window(session, Some(buffer)).ok()?;
        let state = self.sessions.get_mut(&session)?;
        let panel = Panel {
            window: id,
            size,
            spawned,
        };
        state.panels.insert(edge, panel);
        self.arrange(session);
        self.in_window(session, id, |editor| {
            editor.show(session, buffer);
            // What the window copied from has nothing to do with the panel.
            if let Some(state) = editor.sessions.get_mut(&session) {
                state.window.previous.clear();
            }
        });
        self.size_made(session, id, &[edge.way()], asked);
        Some(id)
    }

    /// Whether there is room to put a popup up, any that is up being put away.
    pub(super) fn fits(&self, session: SessionId, popup: Popup) -> bool {
        let Some(state) = self.sessions.get(&session) else {
            return false;
        };
        if state.others.len() + 1 - usize::from(state.popup().is_some()) >= WINDOWS {
            return false;
        }
        match popup.place {
            PopupPlace::Float => state.height > LEAST + STATUS,
            PopupPlace::Edge(edge) => {
                let window = WindowId(self.next_window + 1);
                let panel = Panel {
                    window,
                    size: popup.size,
                    spawned: popup.size,
                };
                let windows = around(&state.layout, &state.panels).beside(edge, panel);
                fit(&windows, state.height)
            }
        }
    }

    /// Adds a window like the one with the focus, which is yet to be given a place.
    pub(super) fn add_window(
        &mut self,
        session: SessionId,
        made: Option<BufferId>,
    ) -> Result<WindowId, &'static str> {
        let Some(state) = self.sessions.get_mut(&session) else {
            return Err("The session has ended");
        };
        let old = &state.window;
        self.next_window += 1;
        let mut new = Window {
            id: WindowId(self.next_window),
            view: ViewId(self.next_view + 1),
            anchor: ViewId(self.next_view + 2),
            mark: ViewId(self.next_view + 3),
            buffer: old.buffer,
            rows: old.rows,
            columns: old.columns,
            margin: old.margin,
            awaited: None,
            offsets: old.offsets.clone(),
            goal: None,
            mark_active: false,
            snippet: None,
            rings: Default::default(),
            folds: Default::default(),
            made_folds: Default::default(),
            previous: old.previous.clone(),
            tabs: old.tabs.clone(),
            preview: None,
            tab_line: false,
            made: made.map(|buffer| Made {
                buffer,
                from: old.id,
            }),
        };
        self.next_view += 3;
        let open = self
            .buffers
            .get_mut(&old.buffer)
            .expect("a window shows an open buffer");
        // It folds what the one it is made from does.
        let folds = old.folds_of(open);
        super::folds::copy_made(old, &mut new, open, &mut self.next_view);
        super::folds::put(&mut new, open, &folds, &mut self.next_view);
        let buffer = &mut open.buffer;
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
        state.others.push(new);
        Ok(id)
    }

    /// Takes the window with the focus, which is not a popup, out of its place and
    /// makes it the popup, floating where the client can draw that and otherwise at
    /// the bottom. What it shows, and where in it, goes with it.
    pub(super) fn take_out(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        let id = state.window.id;
        let panel = state.edge_of(id);
        if panel.is_none() && state.main_windows() == 1 {
            return self.take_out_only(session);
        }
        let place = match state.floats {
            true => PopupPlace::Float,
            false => PopupPlace::Edge(Edge::Bottom),
        };
        let mut layout = state.layout.clone();
        let mut panels = state.panels.clone();
        let taken = match panel {
            Some(edge) => panels.remove(&edge).map(|panel| {
                let seat = Seat::Panel(edge, panel.size, panel.spawned);
                (seat, layout.windows()[0])
            }),
            None => {
                let spot = layout.spot(id);
                let heir = layout.remove(id);
                spot.zip(heir).map(|(spot, heir)| (Seat::Among(spot), heir))
            }
        };
        let Some((seat, heir)) = taken else {
            return Ok(());
        };
        let popup = Popup::popped_out(state.window.buffer, place);
        // Another popup that is up makes way, so only this one needs room.
        let room = match place {
            PopupPlace::Float => state.height > LEAST + STATUS,
            PopupPlace::Edge(edge) => {
                let at = Panel {
                    window: id,
                    size: popup.size,
                    spawned: popup.size,
                };
                fit(&around(&layout, &panels).beside(edge, at), state.height)
            }
        };
        if !room {
            return Err("There is no room for the popup");
        }
        // It is not the window with the focus, so that stays where it is.
        self.hide_popup(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        state.panels = panels;
        state.layout = layout;
        let made = state.window.made;
        // The keyboard goes back to the window this one was made from, if that is
        // still there.
        let from = made
            .map(|made| made.from)
            .filter(|&from| from != id && state.others.iter().any(|window| window.id == from));
        state.window.made = Some(Made {
            buffer: popup.buffer,
            from: from.unwrap_or(heir),
        });
        state.popups.keep(popup);
        state.popups.homes.insert(popup.buffer, Home { seat, made });
        state.popups.up = Some(id);
        self.arrange(session);
        Ok(())
    }

    /// Moves the window with the focus to one edge of the others, taking the whole of
    /// that side and half the room, as Vim's `CTRL-W H` does. A panel stays put, and
    /// the only window has nowhere to go.
    pub(super) fn move_window(
        &mut self,
        session: SessionId,
        edge: Edge,
    ) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        let id = state.window.id;
        if state.edge_of(id).is_some() {
            return Err("A panel stays at its edge");
        }
        if state.main_windows() == 1 {
            return Ok(());
        }
        let mut layout = state.layout.clone();
        if layout.remove(id).is_none() {
            return Ok(());
        }
        let half = WHOLE / 2;
        let panel = Panel {
            window: id,
            size: half,
            spawned: half,
        };
        let layout = layout.beside(edge, panel);
        if !fit(&around(&layout, &state.panels), state.height) {
            return Err("There is no room for the window there");
        }
        if let Some(state) = self.sessions.get_mut(&session) {
            state.layout = layout;
        }
        self.arrange(session);
        Ok(())
    }

    /// Takes out the only window that is not a panel: a window beside it shows what
    /// it showed before, as `previous-buffer` would, and it is popped out from there.
    fn take_out_only(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        let only = match state.panels.is_empty() {
            true => "This is the only window",
            false => "This is the only window that is not a panel",
        };
        let shown = state.window.buffer;
        let mut earlier = state.window.previous.iter();
        if !earlier.any(|id| *id != shown && self.buffers.contains_key(id)) {
            return Err(only);
        }
        // A window too short to divide is divided the other way.
        let left = [Divide::Below, Divide::Right]
            .into_iter()
            .find_map(|divide| self.split_window(session, divide, HALF, None).ok())
            .ok_or("There is no room for the popup")?;
        self.in_window(session, left, |editor| editor.show_previous(session));
        let taken = self.take_out(session);
        if taken.is_err() {
            self.close_one(session, left);
        }
        taken
    }

    /// Makes the popup that is up what it was before it was popped out. One that was
    /// always a popup becomes a panel at its edge, or the bottom if it floats.
    pub(super) fn dock_popup(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        let (Some(id), Some(popup)) = (state.popup(), state.popups.latest()) else {
            return Err("No popup is up");
        };
        let home = state.popups.homes.get(&popup.buffer).cloned();
        let home = home.unwrap_or_else(|| {
            let (edge, size) = match popup.place {
                PopupPlace::Edge(edge) => (edge, popup.size),
                PopupPlace::Float => (Edge::Bottom, PANEL),
            };
            let mut windows = state.windows();
            let window = windows.find(|window| window.id == id);
            Home {
                seat: Seat::Panel(edge, size, size),
                made: window.and_then(|window| window.made),
            }
        });
        let mut layout = state.layout.clone();
        let mut panels = state.panels.clone();
        match &home.seat {
            &Seat::Panel(edge, size, spawned) => {
                let panel = Panel {
                    window: id,
                    size,
                    spawned,
                };
                if panels.insert(edge, panel).is_some() {
                    return Err("There is a panel at that edge already");
                }
            }
            Seat::Among(spot) => layout.restore(spot, id),
        }
        if !fit(&around(&layout, &panels), state.height) {
            return Err("There is no room to dock the popup");
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        state.layout = layout;
        state.panels = panels;
        state.popups.up = None;
        state.popups.forget(popup.buffer);
        if let Some(window) = state.windows_mut().find(|window| window.id == id) {
            window.made = home.made;
        }
        self.arrange(session);
        Ok(())
    }

    fn quit_window(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        if state.popup() == Some(state.window.id) {
            self.hide_popup(session);
            return;
        }
        let shown = state.window.buffer;
        let made = state.window.made.filter(|made| made.buffer == shown);
        // A panel with nothing earlier to go back to is done with too.
        let spent = state.edge_of(state.window.id).is_some()
            && !state
                .window
                .previous
                .iter()
                .any(|&earlier| earlier != shown);
        let from = state.window.made.map(|made| made.from);
        // The only window that is not a panel is not closed.
        if (made.is_some() || spent) && self.delete_window(session).is_ok() {
            if let Some(from) = from {
                self.leave_for(session, from);
            }
        } else {
            self.show_previous(session);
            // What was quit is not what the next quit goes back to, or two buffers
            // that replaced each other would take turns for ever.
            if let Some(state) = self.sessions.get_mut(&session)
                && state.window.buffer != shown
            {
                state.window.previous.retain(|&earlier| earlier != shown);
            }
        }
    }

    /// Closes the panel at the bottom if it shows a buffer of one of these names, else
    /// shows one of them there, leaving the keyboard where it is: the one the panel
    /// showed when it was closed, at the share it had then, else the first there is.
    pub(super) fn toggle_bottom_panel(
        &mut self,
        session: SessionId,
        names: &[String],
    ) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        // Nothing but the window with the keyboard would be seen.
        if state.one_window {
            return Err("This client draws one window, so it has no panels");
        }
        let shut = state.shut;
        let there = state.panels.get(&Edge::Bottom).map(|panel| panel.window);
        let shown = state.windows().find(|window| Some(window.id) == there);
        let named = |id: BufferId| {
            let open = self.buffers.get(&id);
            open.is_some_and(|open| names.contains(&open.name))
        };
        if let Some(window) = shown
            && named(window.buffer)
        {
            let window = window.id;
            self.close_one(session, window);
            return Ok(());
        }
        let found = |name: &String| {
            let mut buffers = self.buffers.iter();
            buffers.find_map(|(&id, open)| (open.name == *name).then_some(id))
        };
        let last = shut.map(|(id, _)| id).filter(|&id| named(id));
        let buffer = last.or_else(|| names.iter().find_map(found));
        let buffer = buffer.ok_or("There is nothing to show yet")?;
        let window = match there {
            Some(window) => {
                self.in_window(session, window, |editor| editor.show(session, buffer));
                window
            }
            None => {
                let made = self.make_panel(session, Edge::Bottom, None, buffer);
                let window = made.ok_or("There is no room for a panel")?;
                if let Some((_, share)) = shut
                    && let Some(state) = self.sessions.get_mut(&session)
                    && let Some(panel) = state.panels.get_mut(&Edge::Bottom)
                {
                    panel.size = share;
                    self.arrange(session);
                }
                window
            }
        };
        let follows = self.buffers.get(&buffer).and_then(|open| open.following);
        let state = self.sessions.get(&session);
        let view = state.and_then(|state| {
            let mut windows = state.windows();
            windows.find_map(|one| (one.id == window).then_some(one.view))
        });
        if follows == Some(true)
            && let Some(view) = view
        {
            self.put_at_end(buffer, vec![(session, window, view)]);
        }
        Ok(())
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
        let heir = if state.is_aside(gone) {
            if let Some(edge) = state.edge_of(gone) {
                let panel = state.panels.remove(&edge);
                // Only a followed log, such as a debug session's output, says what
                // size the pane of those comes back at.
                let shown = self.buffers.get(&state.window.buffer);
                if edge == Edge::Bottom && shown.is_some_and(|open| open.following.is_some()) {
                    state.shut = panel.map(|panel| (state.window.buffer, panel.size));
                }
            } else {
                state.popups.up = None;
            }
            // The keyboard goes back where it was, if that is still there.
            let from = state.window.made.map(|made| made.from);
            let from = from.filter(|&from| state.others.iter().any(|w| w.id == from));
            from.or_else(|| state.layout.windows().first().copied())
                .expect("there is a window that is neither panel nor popup")
        } else {
            state
                .layout
                .remove(gone)
                .ok_or(match state.panels.is_empty() {
                    true => "This is the only window",
                    false => "This is the only window that is not a panel",
                })?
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

    /// Closes every window but the one with the focus and the panels, and puts away
    /// a popup.
    fn delete_other_windows(&mut self, session: SessionId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        if state.edge_of(state.window.id).is_some() {
            return Err("A panel cannot be the only window");
        }
        if state.popup() == Some(state.window.id) {
            return Err("A popup cannot be the only window");
        }
        self.hide_popup(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        state.layout = Layout::Window(state.window.id);
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut state.others)
            .into_iter()
            .partition(|window| state.panels.values().any(|p| p.window == window.id));
        state.others = kept;
        for window in gone {
            self.close_window(&window);
        }
        self.arrange(session);
        Ok(())
    }

    fn other_window(&mut self, session: SessionId, steps: i64) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let order = state.order();
        let here = order.iter().position(|&id| id == state.window.id);
        let here = here.expect("the focused window is laid out");
        let count = order.len() as i64;
        let there = (here as i64 + steps.rem_euclid(count)) % count;
        self.leave_for(session, order[there as usize]);
    }

    fn select_window(&mut self, session: SessionId, id: WindowId) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get(&session) else {
            return Ok(());
        };
        if !state.order().contains(&id) {
            return Err("There is no such window");
        }
        self.leave_for(session, id);
        Ok(())
    }

    fn resize_window(
        &mut self,
        session: SessionId,
        divide: Divide,
        by: i64,
    ) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        let id = state.window.id;
        if let Some((window, size)) = state.floating()
            && window == id
        {
            let height = state.height;
            if let Some(popup) = state.latest_popup() {
                match divide {
                    Divide::Below => popup.size = float_size(height, size, by),
                    // Percents of the width, as between windows side by side.
                    Divide::Right => {
                        let by = by.saturating_mul(i64::from(WHOLE / 100));
                        popup.wide = float_wide(i64::from(popup.wide).saturating_add(by));
                    }
                }
            }
            self.arrange(session);
            return Ok(());
        }
        let shares: Vec<(WindowId, usize)> = state
            .windows()
            .map(|window| (window.id, window.lines_taken()))
            .collect();
        let rows = |id| {
            let found = shares.iter().find(|share| share.0 == id);
            found.map_or(1, |share| share.1)
        };
        // A panel's divisions are those it is put beside the others with.
        let aside = state.is_aside(id);
        let mut shown = state.layout();
        let layout = match aside {
            true => &mut shown,
            false => &mut state.layout,
        };
        if !layout.resize(id, divide, by, &rows) {
            return Err("No window beside this one to take room from");
        }
        if aside {
            state.keep_sizes(&shown);
        }
        self.arrange(session);
        Ok(())
    }

    /// Gives the window with the focus the most room, or the least, one way or both.
    /// The most takes from every part beside it; the least gives to the nearest.
    fn stretch_window(
        &mut self,
        session: SessionId,
        way: Option<Divide>,
        most: bool,
    ) -> Result<(), &'static str> {
        let mut moved = Err("No window beside this one to take room from");
        for divide in [Divide::Below, Divide::Right] {
            if way.is_some_and(|way| way != divide) {
                continue;
            }
            let state = self.sessions.get(&session);
            let aside = state.is_some_and(|state| state.is_aside(state.window.id));
            let done = match (most, aside) {
                (true, false) => self.maximize_window(session, divide),
                // More than any part has to give.
                (true, true) => self.resize_window(session, divide, ALL),
                (false, _) => self.resize_window(session, divide, -ALL),
            };
            // One way is enough when both were asked for.
            moved = moved.or(done);
        }
        moved
    }

    fn maximize_window(&mut self, session: SessionId, divide: Divide) -> Result<(), &'static str> {
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        let id = state.window.id;
        // What the panels leave: the lines of the windows that are not panels.
        let height = state.height;
        let mut shown = BTreeMap::new();
        state.layout().arrange(height, &mut |id, rows| {
            shown.insert(id, rows);
        });
        let rows = |id| shown.get(&id).copied().unwrap_or(1);
        let room = state.layout.lines(&rows);
        if !state.layout.maximize(id, divide, room) {
            return Err("No window beside this one to take room from");
        }
        self.arrange(session);
        Ok(())
    }

    /// Moves the division before a window, as a pointer drags it, so that what is
    /// after it gets `share` of the room the two parts have, or as near to
    /// that as leaves each some. A window with no division before it is ignored.
    pub(super) fn divide_windows(&mut self, session: SessionId, before: WindowId, share: u16) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let mut shown = state.layout();
        let Some(share) = shown.fitted(before, share, state.height) else {
            return;
        };
        if let Some(found) = state.layout.share_mut(before) {
            *found = share;
        } else {
            // A division that a panel or a popup is put beside the others with.
            if let Some(found) = shown.share_mut(before) {
                *found = share;
            }
            state.keep_sizes(&shown);
        }
        self.arrange(session);
    }

    /// Moves the division beside the window with the focus so that it shows
    /// `wanted` columns of text, or as near to that as leaves the other part some.
    fn set_width(&mut self, session: SessionId, wanted: usize) -> Result<(), &'static str> {
        const ALONE: &str = "No window beside this one to take room from";
        let Some(state) = self.sessions.get_mut(&session) else {
            return Ok(());
        };
        let id = state.window.id;
        if state.width == 0 || state.window.columns == 0 {
            return Err("How wide the windows are is not known");
        }
        if state.floating().is_some_and(|(window, _)| window == id) {
            let room = state.width;
            let (columns, margin) = (state.window.columns, state.window.margin);
            if let Some(popup) = state.latest_popup() {
                // What a client draws round it, which its text does without.
                let whole = room * usize::from(popup.wide) / usize::from(WHOLE);
                let around = whole.saturating_sub(columns + margin);
                let whole = wanted.saturating_add(margin).saturating_add(around);
                popup.wide = float_wide(i64::from(share_for(whole, room)));
            }
            self.arrange(session);
            return Ok(());
        }
        let found = state.layout().across(id, state.width);
        let (before, after, room) = found.ok_or(ALONE)?;
        // Only a panel or popup moves a division that it was put there with.
        if !state.is_aside(id) && state.layout.share_mut(before).is_none() {
            return Err(ALONE);
        }
        let mut whole = wanted.saturating_add(state.window.margin).min(room);
        // A panel leaves the text beside it a width to work in; where that would leave the panel
        // less than half, it takes the whole room instead.
        if state.is_aside(id) && whole + ASIDE_LEAVES > room {
            let beside = room.saturating_sub(ASIDE_LEAVES);
            whole = if beside * 2 >= room { beside } else { room };
        }
        // The share is of what is after the division.
        let two = if after { whole } else { room - whole };
        self.divide_windows(session, before, share_for(two, room));
        Ok(())
    }

    /// Gives a window just made the size a rule asked for, in the ways it can be
    /// sized where it was placed. Its margin is the one of the window it was made
    /// from until its client says, so columns wait for that too.
    pub(super) fn size_made(
        &mut self,
        session: SessionId,
        window: WindowId,
        ways: &[Divide],
        asked: Option<Size>,
    ) {
        if let Some(Size::Cells { columns, .. }) = asked
            && ways.contains(&Divide::Right)
            && let Some(state) = self.sessions.get_mut(&session)
            && let Some(found) = state.windows_mut().find(|found| found.id == window)
        {
            found.awaited = columns;
        }
        self.size_now(session, window, ways, asked);
    }

    /// Gives a window the lines or columns asked for, where they are counted the way
    /// it was placed, or as near to that as leaves the others some. That is then the
    /// share it was made with. A width that is not known, or the other measure,
    /// leaves it as it is.
    pub(super) fn size_now(
        &mut self,
        session: SessionId,
        window: WindowId,
        ways: &[Divide],
        asked: Option<Size>,
    ) {
        let Some(Size::Cells { lines, columns }) = asked else {
            return;
        };
        self.in_window(session, window, |editor| {
            for &way in ways {
                let state = editor.sessions.get(&session);
                let Some(rows) = state.map(|state| state.window.rows) else {
                    return;
                };
                let sized = match (way, lines, columns) {
                    (Divide::Below, Some(lines), _) => {
                        let by = lines as i64 - rows as i64;
                        editor.resize_window(session, way, by)
                    }
                    (Divide::Right, _, Some(columns)) => editor.set_width(session, columns),
                    _ => continue,
                };
                if sized.is_ok()
                    && let Some(state) = editor.sessions.get_mut(&session)
                {
                    state.keep_made(window, way);
                }
            }
        });
    }

    /// Gives the floating popup of a window the shares a pointer asks for as it drags
    /// its edges. A window that does not float is ignored.
    pub(super) fn size_float(
        &mut self,
        session: SessionId,
        window: WindowId,
        width: Option<u16>,
        height: Option<u16>,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.floating().is_none_or(|(float, _)| float != window) {
            return;
        }
        let lines = state.height;
        if let Some(popup) = state.latest_popup() {
            if let Some(width) = width {
                popup.wide = float_wide(i64::from(width));
            }
            if let Some(height) = height {
                // As many lines as that comes to, and no fewer than it may have.
                let wanted = float_rows(lines, height.min(WHOLE));
                let by = wanted as i64 - float_rows(lines, popup.size) as i64;
                popup.size = float_size(lines, popup.size, by);
            }
        }
        self.arrange(session);
    }

    /// What a script is told of a session's windows, in the order the focus goes
    /// round them.
    pub(super) fn window_states(&self, session: SessionId) -> Vec<WindowState> {
        let Some(state) = self.sessions.get(&session) else {
            return Vec::new();
        };
        let found = |id| state.windows().find(|window| window.id == id);
        let order = state.order().into_iter().filter_map(found);
        order
            .map(|window| WindowState {
                id: window.id,
                buffer: window.buffer,
                rows: window.rows,
                columns: window.columns,
                first: self.first_line_of(window).unwrap_or(0),
                focused: window.id == state.window.id,
            })
            .collect()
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
        for (id, &view) in &window.folds {
            if let Some(open) = self.buffers.get_mut(id) {
                open.buffer.detach_view(view);
            }
        }
        for (id, made) in &window.made_folds {
            if let Some(open) = self.buffers.get_mut(id) {
                for &(view, _) in made {
                    open.buffer.detach_view(view);
                }
            }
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

/// The share that gives the second of two parts `below` of the `shared` lines, or as
/// near to that as leaves each the fewest it can show.
fn share_of(first: &Layout, second: &Layout, below: i64, shared: usize) -> u16 {
    let half = shared / 2;
    let low = second.fewest().min(half);
    let high = shared - first.fewest().min(half);
    let below = below.clamp(low as i64, high as i64) as usize;
    share_for(below, shared)
}

/// The lines of text that a part above another and the one below it get of `rows`,
/// the one below `share` of them.
fn parts(rows: usize, share: u16) -> (usize, usize) {
    let shared = rows.saturating_sub(STATUS);
    // Neither part is left with next to nothing.
    let least = LEAST.min(shared / 2);
    let below = shared.saturating_mul(usize::from(share)) / usize::from(WHOLE);
    let below = below.clamp(least, shared - least);
    (shared - below, below)
}

/// The lines of text a floating popup shows, of `height` in all.
fn float_rows(height: usize, size: u16) -> usize {
    let lines = height.saturating_mul(usize::from(size)) / usize::from(WHOLE);
    lines.saturating_sub(STATUS).max(1)
}

/// The share of `height` lines that makes a floating popup of `size` show `by`
/// more lines.
fn float_size(height: usize, size: u16, by: i64) -> u16 {
    let most = height.saturating_sub(STATUS).max(1);
    let lines = (float_rows(height, size) as i64).saturating_add(by);
    let lines = lines.clamp(LEAST.min(most) as i64, most as i64) as usize;
    share_for(lines + STATUS, height)
}

/// A share of the width that a floating popup may take: a fifth at least.
fn float_wide(wide: i64) -> u16 {
    wide.clamp(i64::from(WHOLE / 5), i64::from(WHOLE)) as u16
}

/// Whether every window of a layout of so many lines has a line or two to show.
fn fit(layout: &Layout, height: usize) -> bool {
    let mut fits = true;
    layout.arrange(height, &mut |_, rows| fits &= rows >= LEAST);
    fits
}

/// Windows with panels put around them.
fn around(windows: &Layout, panels: &BTreeMap<Edge, Panel>) -> Layout {
    let panels = panels.iter();
    panels.fold(windows.clone(), |inner, (&edge, &panel)| {
        inner.beside(edge, panel)
    })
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
    fn the_window_beside_one_is_the_nearest_that_shares_its_edge() {
        // 1 left of 2 over 3.
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Right, HALF, WindowId(2));
        layout.split(WindowId(2), Divide::Below, HALF, WindowId(3));
        let to = |from, side| layout.beside_of(WindowId(from), side).map(|id| id.0);
        assert_eq!(to(1, Edge::Right), Some(2));
        assert_eq!(to(3, Edge::Left), Some(1));
        assert_eq!(to(3, Edge::Top), Some(2));
        assert_eq!(to(2, Edge::Bottom), Some(3));
        assert_eq!(to(1, Edge::Left), None);
        assert_eq!(to(1, Edge::Bottom), None);
    }

    #[test]
    fn a_share_other_than_half_leaves_both_parts_a_line_or_two() {
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Below, of_percent(25), WindowId(2));
        assert_eq!(shares(&layout, 21), [15, 5]);
        assert_eq!(shares(&layout, 6), [3, 2]);
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Below, of_percent(99), WindowId(2));
        assert_eq!(shares(&layout, 21), [2, 18]);
    }

    #[test]
    fn resizing_moves_the_nearest_division_and_stops_at_the_least() {
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Below, HALF, WindowId(2));
        let rows = |layout: &Layout, total| {
            let mut found = BTreeMap::new();
            layout.arrange(total, &mut |id, rows| {
                found.insert(id, rows);
            });
            found
        };
        for (id, by, expected) in [
            (1, 3, [23, 16]),
            (2, 1, [22, 17]),
            (1, -100, [2, 37]),
            (1, 100, [37, 2]),
        ] {
            let shown = rows(&layout, 40);
            assert!(layout.resize(WindowId(id), Divide::Below, by, &|id| shown[&id]));
            assert_eq!(
                rows(&layout, 40).into_values().collect::<Vec<_>>(),
                expected
            );
        }
        assert!(!layout.resize(WindowId(1), Divide::Right, 1, &|_| 1));
    }

    #[test]
    fn a_window_is_maximized_past_every_division_and_balanced_back() {
        // 1 beside 2 beside 3, with 3 over 4 made a quarter.
        let mut layout = window(1);
        layout.split(WindowId(1), Divide::Right, HALF, WindowId(2));
        layout.split(WindowId(2), Divide::Right, HALF, WindowId(3));
        layout.split(WindowId(1), Divide::Below, HALF, WindowId(5));
        layout.split(WindowId(3), Divide::Below, 25, WindowId(4));
        layout.split(WindowId(4), Divide::Below, HALF, WindowId(6));
        let spawned = layout.clone();
        let rows = |layout: &Layout| {
            let mut found = BTreeMap::new();
            layout.arrange(40, &mut |id, rows| {
                found.insert(id.0, rows);
            });
            found
        };
        // Both divisions above it give it all but the others' least.
        assert!(layout.maximize(WindowId(6), Divide::Below, 40));
        let shown = rows(&layout);
        assert_eq!([shown[&3], shown[&4], shown[&6]], [2, 2, 34]);
        // Both to its left give it all but a twentieth each.
        assert!(layout.maximize(WindowId(3), Divide::Right, 40));
        let mut places = Vec::new();
        layout.places([0.0, 0.0, 1.0, 1.0], &mut places);
        let three = places
            .iter()
            .find(|found| found.0 == WindowId(3))
            .unwrap()
            .1;
        assert!(three[2] - three[0] > 0.89, "{three:?}");
        assert!(!window(1).maximize(WindowId(1), Divide::Below, 40));
        layout.balance();
        assert_eq!(layout, spawned);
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
