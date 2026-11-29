//! Where buffers are shown: rules that scripts declare as data, so that what the
//! editor shows by itself, such as a file just read, follows them without waiting for
//! a script. See `docs/features/display-rules.md`.

use regex::Regex;

use super::windows::{Divide, HALF, WindowId};
use super::{BufferId, Editor, SessionId};

/// Which buffers a rule is about.
#[derive(Clone, Debug)]
pub enum BufferMatch {
    Any,
    /// The buffer of this name.
    Name(String),
    /// Buffers whose names this matches somewhere.
    Pattern(Regex),
    /// Buffers edited in this major mode, or with this minor mode on.
    Mode(String),
    /// Whatever a script's procedure says, which is asked only when a script shows a
    /// buffer: see [`crate::Action::Matched`].
    Predicate,
}

/// A way of showing a buffer, which may not be possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// The window with the focus.
    ThisWindow,
    /// A window that shows the buffer already.
    ReuseWindow,
    /// A window that shows it, or else the next one, made if there is only one.
    OtherWindow,
    /// A window that shows it, or else a new one dividing the one with the focus.
    Split(Divide),
}

impl BufferMatch {
    /// A matcher as a script writes it: `any`, or `name`, `pattern` or `mode` with a
    /// value.
    pub fn written(kind: &str, value: &str) -> Result<Self, String> {
        let valued = |matcher: Self| match value.is_empty() {
            true => Err(format!("a rule that matches by {kind} needs one")),
            false => Ok(matcher),
        };
        match kind {
            "any" => Ok(BufferMatch::Any),
            "name" => valued(BufferMatch::Name(value.to_owned())),
            "mode" => valued(BufferMatch::Mode(value.to_owned())),
            "pattern" => {
                let pattern = Regex::new(value).map_err(|error| error.to_string())?;
                valued(BufferMatch::Pattern(pattern))
            }
            "predicate" => Ok(BufferMatch::Predicate),
            _ => Err(format!(
                "a rule matches by any, name, pattern or mode, not {kind}"
            )),
        }
    }
}

impl Placement {
    /// A place as a script names it.
    pub fn named(name: &str) -> Result<Self, String> {
        Ok(match name {
            "this-window" => Placement::ThisWindow,
            "reuse-window" => Placement::ReuseWindow,
            "other-window" => Placement::OtherWindow,
            "split-below" => Placement::Split(Divide::Below),
            "split-right" => Placement::Split(Divide::Right),
            _ => {
                return Err(format!(
                    "a buffer is shown in this-window, reuse-window, other-window, \
                     split-below or split-right, not {name}"
                ));
            }
        })
    }
}

#[derive(Clone, Debug)]
pub struct Rule {
    /// What tells it from the other rules.
    pub name: String,
    pub matcher: BufferMatch,
    /// Tried in order. If none can be done, the window with the focus is used.
    pub places: Vec<Placement>,
    /// The percent of the room divided that a new window gets.
    pub size: Option<u8>,
    /// Whether the window the buffer is shown in gets the focus.
    pub focus: bool,
}

/// Something a script declares about rules.
#[derive(Clone, Debug)]
pub enum RuleChange {
    /// Puts a rule before the others, or where the one of its name is.
    Declare(Rule),
    Remove(String),
}

/// The rules in the order they are looked at: the first that matches a buffer counts.
#[derive(Debug, Default)]
pub struct Rules(Vec<Rule>);

impl Rules {
    pub(super) fn apply(&mut self, change: RuleChange) {
        match change {
            RuleChange::Declare(rule) => {
                match self.0.iter_mut().find(|old| old.name == rule.name) {
                    Some(old) => *old = rule,
                    None => self.0.insert(0, rule),
                }
            }
            RuleChange::Remove(name) => self.0.retain(|rule| rule.name != name),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rule> {
        self.0.iter()
    }
}

/// What a showing asks beyond the rules.
#[derive(Clone, Copy, Default)]
pub(super) struct Showing<'a> {
    /// The rules whose procedures matched the buffer.
    pub(super) matched: &'a [String],
    /// The window it is shown in is to get the focus whatever the rule says, as when
    /// a command is about to act on the buffer.
    pub(super) focus: bool,
    /// It is to be in another window than the one with the focus, which gets it. A
    /// rule says which, if it names any other.
    pub(super) elsewhere: bool,
    /// Nobody asked just now: it is to be in another window than the one with the
    /// focus, which keeps it, or else not shown yet.
    pub(super) background: bool,
}

impl Editor {
    /// The rules for where buffers are shown.
    pub fn display_rules(&self) -> &Rules {
        &self.rules
    }

    /// The first rule that matches a buffer. `asked` names the rules whose
    /// procedures said that they do.
    fn rule(&self, id: BufferId, asked: &[String]) -> Option<&Rule> {
        let open = self.buffers.get(&id)?;
        self.rules.iter().find(|rule| match &rule.matcher {
            BufferMatch::Any => true,
            BufferMatch::Name(name) => open.name == *name,
            BufferMatch::Pattern(pattern) => pattern.is_match(&open.name),
            BufferMatch::Mode(mode) => open.modes.layers().any(|on| on == mode),
            BufferMatch::Predicate => asked.contains(&rule.name),
        })
    }

    /// Whether a window may be given a buffer to fill it, as when the one it showed
    /// is killed: not one that a rule only ever shows elsewhere.
    pub(super) fn may_fill(&self, id: BufferId) -> bool {
        self.rule(id, &[])
            .is_none_or(|rule| rule.places.contains(&Placement::ThisWindow))
    }

    /// Shows a buffer to a session, where the rules put it. Returns whether it is
    /// left unshown, which only a showing in the background can be.
    #[must_use]
    pub(super) fn display(&mut self, session: SessionId, id: BufferId, how: Showing) -> bool {
        let rule = self.rule(id, how.matched);
        let (mut places, size, mut focus) = match rule {
            Some(rule) => (rule.places.clone(), rule.size, rule.focus || how.focus),
            None => (Vec::new(), None, how.focus),
        };
        let away = how.elsewhere || how.background;
        if away {
            places.retain(|&place| place != Placement::ThisWindow);
            places.push(Placement::OtherWindow);
            focus = !how.background;
        }
        if how.background && self.showing_here(session, id) {
            return false;
        }
        for place in places {
            if place == Placement::ThisWindow {
                break;
            }
            let size = size.unwrap_or(HALF);
            let found = self.window_for(session, id, place, size, away);
            let Some(window) = found else {
                continue;
            };
            if focus {
                self.leave_for(session, window);
                self.show(session, id);
            } else {
                self.in_window(session, window, |editor| editor.show(session, id));
            }
            return false;
        }
        if how.background {
            return true;
        }
        self.show(session, id);
        false
    }

    /// Whether the window with the focus shows a buffer.
    fn showing_here(&self, session: SessionId, id: BufferId) -> bool {
        let state = self.sessions.get(&session);
        state.is_some_and(|state| state.window.buffer == id)
    }

    /// Shows the file a session last asked to open.
    pub(super) fn display_opened(&mut self, session: SessionId, id: BufferId) {
        let state = self.sessions.get_mut(&session);
        let elsewhere = state.is_some_and(|state| std::mem::take(&mut state.elsewhere));
        let how = Showing {
            elsewhere,
            ..Showing::default()
        };
        let _ = self.display(session, id, how);
    }

    /// The window a place comes to for a buffer, making it if need be.
    fn window_for(
        &mut self,
        session: SessionId,
        id: BufferId,
        place: Placement,
        size: u8,
        elsewhere: bool,
    ) -> Option<WindowId> {
        let state = self.sessions.get(&session)?;
        // A client that draws one window would not see what is shown in another.
        if state.one_window {
            return None;
        }
        let order = state.layout().windows();
        let focused = state.window.id;
        let showing = order.iter().copied().find(|&window| {
            let mut windows = state.windows();
            (!elsewhere || window != focused)
                && windows.any(|found| found.id == window && found.buffer == id)
        });
        if showing.is_some() {
            return showing;
        }
        let next = || {
            let here = order.iter().position(|&window| window == focused)?;
            let next = order[(here + 1) % order.len()];
            (next != focused).then_some(next)
        };
        match place {
            Placement::ThisWindow | Placement::ReuseWindow => None,
            Placement::OtherWindow => next().or_else(|| {
                // A window too short to divide is divided the other way.
                [Divide::Below, Divide::Right]
                    .into_iter()
                    .find_map(|divide| self.make_window(session, divide, size, id))
            }),
            Placement::Split(divide) => self.make_window(session, divide, size, id),
        }
    }

    /// Divides the window with the focus to make one for a buffer, which closing it
    /// later knows.
    fn make_window(
        &mut self,
        session: SessionId,
        divide: Divide,
        size: u8,
        id: BufferId,
    ) -> Option<WindowId> {
        self.split_window(session, divide, size, Some(id)).ok()
    }
}
