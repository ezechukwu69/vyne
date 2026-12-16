//! Where buffers are shown: rules that scripts declare as data, so that what the
//! editor shows by itself, such as a file just read, follows them without waiting for
//! a script. See `docs/features/display-rules.md`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use regex::Regex;

use super::popups::PopupPlace;
use super::windows::{Divide, Edge, HALF, WindowId, of_percent};
use super::{BufferId, Editor, Effect, OpenBuffer, SessionId};
use crate::fontlock::Lock;
use crate::markdown_live::{Conceal, LIVE_SETTING, Live};
use crate::selection::Selection;
use crate::style::Setting;
use crate::wrap::{Span, Spans, columns_with, concealed, weight_of};
use std::sync::Arc;

/// The setting that turns what language servers say of the parts off.
pub const SEMANTIC_SETTING: &str = "semantic-highlighting";

/// The faces a syntax capture is drawn in: the grammar's own, if it has one, and a
/// `syntax.` face for each prefix of the capture's name that a theme has.
pub fn syntax_faces(style: &crate::Style, capture: &str, own: Option<&str>) -> Vec<String> {
    let mut faces: Vec<String> = own.into_iter().map(str::to_owned).collect();
    let ends = capture.match_indices('.').map(|(at, _)| at);
    let named = ends.chain([capture.len()]);
    let named = named.map(|end| format!("syntax.{}", &capture[..end]));
    faces.extend(named.filter(|face| style.has_face(face)));
    faces
}

/// The face of Vyne's own that a semantic token is drawn in, if a theme has one.
/// Comments keep the grammar's colours, which mark tags within them.
pub fn token_face(kind: &str, themed: impl Fn(&str) -> bool) -> Option<&str> {
    let first = kind.split('.').next()?;
    (first != "comment" && themed(first)).then_some(first)
}

/// The spans of a line in order and apart, each as large as the largest over it. A
/// line only touched, such as an empty one within a face, keeps one of no length.
fn apart(spans: &[Span]) -> Vec<Span> {
    // Where a size begins (true) or ends.
    let mut edges: Vec<(usize, bool, u16)> = spans
        .iter()
        .filter(|span| !span.bytes.is_empty())
        .flat_map(|span| {
            let begins = (span.bytes.start, true, span.scale);
            [begins, (span.bytes.end, false, span.scale)]
        })
        .collect();
    if edges.is_empty() {
        let scale = spans.iter().map(|span| span.scale).max();
        return scale
            .map(|scale| Span {
                bytes: 0..0,
                scale,
                widths: None,
                shown: None,
            })
            .into_iter()
            .collect();
    }
    edges.sort_unstable();
    let mut over: BTreeMap<u16, usize> = BTreeMap::new();
    let mut found: Vec<Span> = Vec::new();
    let mut from = 0;
    for (at, begins, scale) in edges {
        if let Some((&largest, _)) = over.last_key_value()
            && at > from
        {
            match found.last_mut() {
                Some(last) if last.bytes.end == from && last.scale == largest => {
                    last.bytes.end = at
                }
                _ => found.push(Span {
                    bytes: from..at,
                    scale: largest,
                    widths: None,
                    shown: None,
                }),
            }
        }
        from = at;
        let count = over.entry(scale).or_default();
        *count = if begins { *count + 1 } else { *count - 1 };
        if *count == 0 {
            over.remove(&scale);
        }
    }
    found
}

/// The most windows, panels and popups aside, that showing a buffer comes to.
const LIMIT_SETTING: &str = "window-limit";

/// What a showing may take.
#[derive(Clone, Copy)]
struct Taking {
    /// It is to be in another window than the one with the focus.
    elsewhere: bool,
    /// The window with the focus is not to be given it: the buffer is to be
    /// elsewhere, or the keyboard stays on what it is on.
    keeps: bool,
    /// Nobody asked for another window, so the first is left to the user, and there
    /// is a limit to the windows made.
    spare: bool,
}

/// Which buffers a rule is about.
#[derive(Clone, Debug)]
pub enum BufferMatch {
    Any,
    /// The buffer of this name.
    Name(String),
    /// Buffers whose names this matches somewhere.
    Pattern(Regex),
    /// Buffers of files in this directory or below it.
    Under(PathBuf),
    /// Buffers edited in this major mode, or with this minor mode on.
    Mode(String),
    /// Whatever a script's procedure says, which is asked only when a script shows a
    /// buffer: see [`crate::Action::Matched`].
    Predicate,
}

/// A place to put the cursor: a line counted from one, the bytes into it, and the
/// text that was about the line, if it is to be found again by that.
pub(super) type Spot = (usize, usize, String);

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
    /// A window that shows it, or else the panel at an edge, made if there is none.
    Panel(Edge),
    /// A window that shows it, or else a [popup](super::popups).
    Popup(PopupPlace),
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
            "under" => {
                if !Path::new(value).is_absolute() {
                    return Err(format!("under takes a whole path, not \"{value}\""));
                }
                valued(BufferMatch::Under(value.into()))
            }
            "predicate" => Ok(BufferMatch::Predicate),
            _ => Err(format!(
                "a rule matches by any, name, pattern or mode, not {kind}"
            )),
        }
    }
}

impl BufferMatch {
    /// Whether a buffer is one of these. Procedures are not asked here, so what they
    /// would say is not.
    pub(crate) fn holds(&self, open: &OpenBuffer) -> bool {
        match self {
            BufferMatch::Any => true,
            BufferMatch::Name(name) => open.name() == name,
            // A file's own name counts too, as its buffer may be called more.
            BufferMatch::Pattern(pattern) => {
                let path = open.path().and_then(|path| path.file_name());
                let file = path.and_then(|name| name.to_str());
                pattern.is_match(open.name()) || file.is_some_and(|name| pattern.is_match(name))
            }
            BufferMatch::Under(directory) => {
                open.path().is_some_and(|path| path.starts_with(directory))
            }
            BufferMatch::Mode(mode) => open.modes().layers().any(|on| on == mode),
            BufferMatch::Predicate => false,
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
            "panel-left" => Placement::Panel(Edge::Left),
            "panel-right" => Placement::Panel(Edge::Right),
            "panel-top" => Placement::Panel(Edge::Top),
            "panel-bottom" => Placement::Panel(Edge::Bottom),
            "popup-left" => Placement::Popup(PopupPlace::Edge(Edge::Left)),
            "popup-right" => Placement::Popup(PopupPlace::Edge(Edge::Right)),
            "popup-top" => Placement::Popup(PopupPlace::Edge(Edge::Top)),
            "popup-bottom" => Placement::Popup(PopupPlace::Edge(Edge::Bottom)),
            "popup-float" => Placement::Popup(PopupPlace::Float),
            _ => {
                return Err(format!(
                    "a buffer is shown in this-window, reuse-window, other-window, \
                     split-below, split-right, panel-left, panel-right, panel-top, \
                     panel-bottom, popup-left, popup-right, popup-top, popup-bottom or \
                     popup-float, not {name}"
                ));
            }
        })
    }
}

/// How much room a rule asks for a window it makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// This percent of the room divided.
    Percent(u8),
    /// This many lines of text for a window above or below the others, and columns
    /// of text for one beside them. A floating popup has both.
    Cells {
        lines: Option<usize>,
        columns: Option<usize>,
    },
}

#[derive(Clone, Debug)]
pub struct Rule {
    /// What tells it from the other rules.
    pub name: String,
    pub matcher: BufferMatch,
    /// Tried in order. If none can be done, the window with the focus is used.
    pub places: Vec<Placement>,
    /// How much room a new window gets.
    pub size: Option<Size>,
    /// Whether the window the buffer is shown in gets the focus.
    pub focus: bool,
    /// The workspace the buffer is shown in, if not whichever the session is on.
    pub workspace: Option<String>,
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
            BufferMatch::Predicate => asked.contains(&rule.name),
            matcher => matcher.holds(open),
        })
    }

    /// The settings that differ in a buffer from what they are elsewhere.
    pub fn local_settings<'a>(&'a self, open: &'a OpenBuffer) -> BTreeMap<&'a str, &'a Setting> {
        self.locals.of(open)
    }

    /// The rules of font lock about a buffer, each to be drawn over those before it.
    pub fn locks_of<'a>(&'a self, open: &'a OpenBuffer) -> impl Iterator<Item = &'a Lock> {
        let locks = self.locks.iter();
        locks.filter(|lock| lock.buffers.holds(open))
    }

    /// How tall a line of a buffer is drawn, in hundredths of a base line: see
    /// [`line_weight`](crate::line_weight). Counts every face a view sends for the
    /// line: rules of font lock (patterns and what procedures said), the faces the
    /// editor wrote, syntax, semantic tokens and range decorations.
    pub fn line_weight(&self, id: BufferId, line: usize) -> u16 {
        self.line_weights(id, line..line + 1)[0]
    }

    /// The weights of a run of lines, as [`line_weight`](Self::line_weight) gives
    /// each. A line past the end of the buffer weighs 100.
    pub fn line_weights(&self, id: BufferId, lines: Range<usize>) -> Vec<u16> {
        let spans = self.line_spans(None, id, lines.clone());
        lines.map(|line| weight_of(&spans, line)).collect()
    }

    /// What of a run of lines is drawn larger or in another family, with one
    /// question of syntax and of language servers for the whole run: asking line by
    /// line made typing four to twenty times slower (F1d). Where faces overlap, the
    /// largest counts. A family counts for a session whose client has said how wide
    /// its characters are, or is about to.
    pub fn line_spans(
        &self,
        session: Option<SessionId>,
        id: BufferId,
        lines: Range<usize>,
    ) -> Spans {
        let view = session.and_then(|session| self.sessions.get(&session));
        let view = view.filter(|state| state.window.buffer == id);
        self.line_spans_in(session, id, lines, view.map(|state| state.window.view))
    }

    /// [`line_spans`](Self::line_spans), with what is drawn as other text in the lines
    /// that a view's selections do not touch counted too.
    pub fn line_spans_in(
        &self,
        session: Option<SessionId>,
        id: BufferId,
        lines: Range<usize>,
        view: Option<crate::buffer::ViewId>,
    ) -> Spans {
        let mut found = self.sized_spans(session, id, lines.clone());
        let mut hidden: BTreeMap<usize, Vec<Span>> = BTreeMap::new();
        let tab = self
            .buffers
            .get(&id)
            .map_or(crate::wrap::TAB_WIDTH, |open| {
                super::tab_width(&self.locals, &self.style, open)
            });
        for (line, one) in self.conceals_of(id, view, lines) {
            hidden.entry(line).or_default().push(Span {
                bytes: one.range,
                scale: 100,
                widths: None,
                shown: Some(columns_with(&one.text, tab)),
            });
        }
        for (line, hidden) in hidden {
            let spans = found.remove(&line).unwrap_or_default();
            found.insert(line, concealed(spans, &hidden));
        }
        found
    }

    /// What Markdown's structure says to draw of a buffer, if it is drawn so: its mode
    /// is Markdown's and the setting [`LIVE_SETTING`] is on.
    pub fn markdown_live(&self, id: BufferId) -> Option<Arc<Live>> {
        let open = self.buffers.get(&id)?;
        if open.modes.major.as_deref() != Some("markdown-mode") {
            return None;
        }
        let own = self.locals.of(open).get(LIVE_SETTING).copied();
        match own.or_else(|| self.style.setting(LIVE_SETTING)) {
            Some(&Setting::Bool(true)) => open.parsing.live(&open.buffer),
            _ => None,
        }
    }

    /// The stretches of lines of a buffer that are drawn as other text, with their
    /// places in their lines, as a view with its selections sees them: none in lines
    /// they touch.
    pub fn conceals_of(
        &self,
        id: BufferId,
        view: Option<crate::buffer::ViewId>,
        lines: Range<usize>,
    ) -> Vec<(usize, Conceal)> {
        let Some(live) = self.markdown_live(id) else {
            return Vec::new();
        };
        let Some(open) = self.buffers.get(&id) else {
            return Vec::new();
        };
        let text = open.buffer.text();
        let selection = view.and_then(|view| open.buffer.selection(view));
        let ranges = selection
            .map(|selection| selection.ranges())
            .unwrap_or_default();
        let ranges = ranges.iter().map(|range| (range.start(), range.end()));
        let index = crate::notes::current();
        live.visible(text, ranges, lines)
            .into_iter()
            .map(|one| {
                let line = text.line_of(one.range.start);
                let start = text.line_range(line).start;
                let missing = index
                    .as_ref()
                    .is_some_and(|index| live.is_missing_link(&one, index));
                let range = one.range.start - start..one.range.end - start;
                let face = match missing {
                    true => Some(crate::markdown_live::LINK_MISSING_FACE),
                    false => one.face,
                };
                (line, Conceal { range, face, ..one })
            })
            .collect()
    }

    /// The rows drawn above and below the tables among some lines of a buffer, as a
    /// view with its selections sees them.
    pub fn table_borders(
        &self,
        id: BufferId,
        view: Option<crate::buffer::ViewId>,
        lines: Range<usize>,
    ) -> Vec<crate::markdown_live::Border> {
        let (Some(live), Some(open)) = (self.markdown_live(id), self.buffers.get(&id)) else {
            return Vec::new();
        };
        let selection = view.and_then(|view| open.buffer.selection(view));
        let ranges = selection
            .map(|selection| selection.ranges())
            .unwrap_or_default();
        let ranges = ranges.iter().map(|range| (range.start(), range.end()));
        live.borders(open.buffer.text(), ranges, lines)
    }

    /// The faces of Markdown's structure over a stretch of a buffer's text.
    pub fn live_faces(
        &self,
        id: BufferId,
        span: Range<usize>,
    ) -> Vec<(Range<usize>, &'static str)> {
        let Some(live) = self.markdown_live(id) else {
            return Vec::new();
        };
        let from = live
            .faces
            .partition_point(|(range, _)| range.start < span.start);
        // Those before, such as a heading whose line reaches into the span.
        let before = live.faces[..from]
            .iter()
            .filter(|(range, _)| range.end > span.start);
        let after = live.faces[from..]
            .iter()
            .take_while(|(range, _)| range.start <= span.end);
        before.chain(after).cloned().collect()
    }

    fn sized_spans(&self, session: Option<SessionId>, id: BufferId, lines: Range<usize>) -> Spans {
        // Weight and slant matter only where another family has other widths.
        let fonts = session.and_then(|session| self.sessions.get(&session));
        let fonts = fonts.filter(|_| self.style.has_families());
        let mut over: BTreeMap<usize, Vec<(Range<usize>, &crate::Face)>> = BTreeMap::new();
        self.faced(id, lines, fonts.is_some(), |line, bytes, name| {
            let face = self.style.face_of(name);
            let counts = |face: &&crate::Face| {
                face.scale.is_some()
                    || fonts.is_some()
                        && (face.family.is_some()
                            || face.bold
                            || face.italic
                            || face.weight.is_some())
            };
            if let Some(face) = face.filter(counts) {
                over.entry(line).or_default().push((bytes, face));
            }
        });
        let mut found = Spans::new();
        for (line, faces) in over {
            let spans = match fonts {
                Some(state) if faces.iter().any(|(_, face)| face.family.is_some()) => {
                    state.composed(&faces)
                }
                _ => {
                    let sized = faces.iter().filter_map(|(bytes, face)| {
                        Some(Span {
                            bytes: bytes.clone(),
                            scale: face.scale?,
                            widths: None,
                            shown: None,
                        })
                    });
                    apart(&sized.collect::<Vec<_>>())
                }
            };
            if !spans.is_empty() {
                found.insert(line, spans);
            }
        }
        found
    }

    /// Calls `found` with each stretch of a line of a run that a face is on, in
    /// bytes of the line, the faces drawn over after those beneath.
    fn faced(
        &self,
        id: BufferId,
        lines: Range<usize>,
        families: bool,
        mut found: impl FnMut(usize, Range<usize>, &str),
    ) {
        let Some(open) = self.buffers.get(&id) else {
            return;
        };
        let text = open.buffer.text();
        let end = lines.end.min(text.line_count());
        if lines.start >= end {
            return;
        }
        let first = lines.start;
        let span = text.line_range(first).start..text.line_range(end - 1).end;
        // The lines a stretch of the text reaches, among those asked for, as a line's
        // own range reaches it, and how much of each.
        let mut reached = |covered: &Range<usize>, face: &str| {
            let before = covered.end <= span.start && covered.start < covered.end;
            if before || covered.start > span.end {
                return;
            }
            let from = text.line_of(covered.start.max(span.start)).max(first);
            let to = text.line_of(
                covered
                    .end
                    .saturating_sub(1)
                    .max(covered.start)
                    .min(span.end),
            );
            for line in from..(to + 1).min(end) {
                let own = text.line_range(line);
                let start = covered.start.clamp(own.start, own.end) - own.start;
                let stop = covered.end.clamp(own.start, own.end) - own.start;
                found(line, start..stop, face);
            }
        };
        for (covered, face) in open.faces() {
            reached(covered, face);
        }
        // Naming a capture's faces costs more than the query did: once for each capture,
        // and not for those of the kept answer that are outside these lines.
        let mut named = std::collections::HashMap::new();
        for found in open
            .parsing
            .highlights(&open.buffer, span.clone(), true)
            .iter()
        {
            let within = found.range.end > span.start && found.range.start <= span.end;
            if within && found.range.start < found.range.end {
                let faces = named
                    .entry((found.capture, found.face))
                    .or_insert_with(|| syntax_faces(&self.style, found.capture, found.face));
                for face in faces {
                    reached(&found.range, face);
                }
            }
        }
        let coloring = self.style.setting(SEMANTIC_SETTING) != Some(&Setting::Bool(false));
        let tokens = coloring.then(|| self.semantic_tokens(id, span.clone()));
        for token in tokens.into_iter().flatten() {
            let own = token_face(token.kind, |name| self.style.has_face(name));
            for face in syntax_faces(&self.style, token.kind, own) {
                reached(&token.range, &face);
            }
        }
        for (range, face) in self.live_faces(id, span.clone()) {
            reached(&range, face);
        }
        let locks: Vec<_> = self.locks_of(open).collect();
        if !locks.is_empty() {
            for line in first..end {
                let own = text.line_range(line);
                let said = text.slice(own.clone()).unwrap_or_default().to_string();
                for lock in &locks {
                    // Asking what it matches is work: not for one that changes no width.
                    if !families && self.style.scale_of(&lock.face).is_none() {
                        continue;
                    }
                    let asked = lock.asks().then(|| self.font_lock_said(&lock.name, &said));
                    let asked = asked.flatten().into_iter().flatten().cloned();
                    for matched in lock.found(&said).chain(asked) {
                        let at = |byte: usize| own.start + byte.min(own.len());
                        reached(&(at(matched.start)..at(matched.end)), &lock.face);
                    }
                }
            }
        }
        for one in self.decorations(id) {
            if let crate::decorate::Kind::Range { start, end } = one.kind {
                reached(&(start..end), &one.face);
            }
        }
    }

    /// What the procedure of a rule of font lock has said of a line, in bytes of it,
    /// or `None` if it is still to be asked: see [`Event::MatchLines`](super::Event).
    pub fn font_lock_said(&self, name: &str, line: &str) -> Option<&[std::ops::Range<usize>]> {
        self.locks.said(name, line)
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
    pub(super) fn display(
        &mut self,
        session: SessionId,
        id: BufferId,
        how: Showing,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let rule = self.rule(id, how.matched);
        let workspace = rule.and_then(|rule| rule.workspace.clone());
        let (mut places, size, mut focus) = match rule {
            Some(rule) => (rule.places.clone(), rule.size, rule.focus || how.focus),
            None => (Vec::new(), None, how.focus),
        };
        if let Some(name) = workspace
            && !self.send_to_workspace(session, id, &name, how.background, effects)
        {
            return true;
        }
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
            let taking = Taking {
                elsewhere: away,
                keeps: away || !focus,
                spare: !how.elsewhere,
            };
            let found = self.window_for(session, id, place, size, taking);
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
    pub(super) fn display_opened(
        &mut self,
        session: SessionId,
        id: BufferId,
        effects: &mut Vec<Effect>,
    ) {
        let state = self.sessions.get_mut(&session);
        let elsewhere = state.is_some_and(|state| std::mem::take(&mut state.elsewhere));
        let how = Showing {
            elsewhere,
            ..Showing::default()
        };
        let state = self.sessions.get_mut(&session);
        let line = state.and_then(|state| state.line.take());
        let state = self.sessions.get_mut(&session);
        let beside = state.is_some_and(|state| std::mem::take(&mut state.beside));
        let code = beside.then(|| self.code_window(session, id)).flatten();
        if let Some(window) = code {
            self.in_window(session, window, |editor| editor.show(session, id));
            if let Some(line) = line {
                self.go_to_line(session, id, line);
                self.in_window(session, window, |editor| editor.follow(session));
            }
            return;
        }
        let _ = self.display(session, id, how, effects);
        if let Some(state) = self.sessions.get_mut(&session) {
            if std::mem::take(&mut state.preview) {
                state.previewing = Some(id);
            } else {
                // Opened in earnest, so that its tab stays.
                for window in state.windows_mut() {
                    window.preview.take_if(|preview| *preview == id);
                }
            }
        }
        if let Some(line) = line {
            self.go_to_line(session, id, line);
        }
    }

    /// The window of code a file opened from a panel goes to: one that shows it, else
    /// the first. None where the keyboard is in no panel or popup.
    fn code_window(&self, session: SessionId, id: BufferId) -> Option<WindowId> {
        let state = self.sessions.get(&session)?;
        if !state.is_aside(state.window.id) {
            return None;
        }
        let shows = state
            .windows()
            .find(|window| window.buffer == id && !state.is_aside(window.id));
        shows.map(|window| window.id).or_else(|| state.next_main())
    }

    /// Puts the cursor at a place of a buffer, in the session's window that shows it,
    /// the one with the keyboard before others. A line past the end is the last.
    pub(super) fn go_to_line(
        &mut self,
        session: SessionId,
        id: BufferId,
        (line, column, around): Spot,
    ) {
        let state = self.sessions.get(&session);
        let view = state.and_then(|state| {
            let mut windows = state.windows();
            windows
                .find(|window| window.buffer == id)
                .map(|window| window.view)
        });
        let (Some(view), Some(open)) = (view, self.buffers.get_mut(&id)) else {
            return;
        };
        let snapshot = open.buffer.snapshot();
        let last = snapshot.text.line_count() - 1;
        let line = line.saturating_sub(1).min(last);
        let line = crate::bookmark::line_found(&snapshot.text, line, &around);
        let within = snapshot.text.line_range(line);
        let at = within.start.saturating_add(column).min(within.end);
        let at = snapshot.text.floor_char_boundary(at);
        open.buffer
            .set_selection(view, snapshot.version, Selection::cursor(at))
            .expect("it is a place in the text");
    }

    /// Puts the cursor of the session's focused window at a place of its text, if
    /// that is the window clicked and no prompt has the keyboard. A line past the end
    /// is the last, and a column past the end of the line, its end.
    pub(super) fn click_text(
        &mut self,
        session: SessionId,
        window: WindowId,
        (line, column): (u64, u64),
        add: bool,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.window.id != window || state.prompt.is_some() {
            return;
        }
        state.menu = None;
        state.pending.clear();
        state.reading = None;
        state.window.goal = None;
        let (view, id) = (state.window.view, state.window.buffer);
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        let snapshot = open.buffer.snapshot();
        let last = snapshot.text.line_count() - 1;
        let line = usize::try_from(line).map_or(last, |line| line.min(last));
        let within = snapshot.text.line_range(line);
        let column = usize::try_from(column).unwrap_or(usize::MAX);
        let at = within.start.saturating_add(column).min(within.end);
        let at = snapshot.text.floor_char_boundary(at);
        let held = open.buffer.selection(view).filter(|_| add);
        let selection = held.map_or_else(|| Selection::cursor(at), |held| held.toggled(at));
        open.buffer
            .set_selection(view, snapshot.version, selection)
            .expect("it is a place in the text");
    }

    /// The window a place comes to for a buffer, making it if need be.
    fn window_for(
        &mut self,
        session: SessionId,
        id: BufferId,
        place: Placement,
        size: Option<Size>,
        taking: Taking,
    ) -> Option<WindowId> {
        let Taking {
            elsewhere,
            keeps,
            spare,
        } = taking;
        let limit = match self.style.setting(LIMIT_SETTING) {
            Some(&Setting::Integer(most)) => usize::try_from(most).unwrap_or(1),
            _ => 2,
        };
        let state = self.sessions.get(&session)?;
        // A client that draws one window would not see what is shown in another.
        if state.one_window {
            return None;
        }
        let order = state.order();
        let focused = state.window.id;
        let showing = order.iter().copied().find(|&window| {
            let mut windows = state.windows();
            (!elsewhere || window != focused)
                && windows.any(|found| found.id == window && found.buffer == id)
        });
        if showing.is_some() {
            return showing;
        }
        // At the limit, a window there is serves in place of one more.
        let full = spare && state.main_windows() >= limit;
        match place {
            Placement::ThisWindow | Placement::ReuseWindow => None,
            Placement::OtherWindow => {
                let there = match spare {
                    // Another window, so not the one with the focus.
                    true => state.spare(true),
                    false => state.next_main(),
                };
                if there.is_some() || full {
                    return there;
                }
                // A window too short to divide is divided the other way.
                [Divide::Below, Divide::Right]
                    .into_iter()
                    .find_map(|divide| self.make_window(session, divide, size, id))
            }
            Placement::Split(divide) => {
                if full {
                    return state.spare(keeps);
                }
                if !state.is_aside(focused) {
                    return self.make_window(session, divide, size, id);
                }
                // A panel or popup is not split: a window beside it is.
                let beside = state.next_main()?;
                let mut made = None;
                self.in_window(session, beside, |editor| {
                    made = editor.make_window(session, divide, size, id);
                });
                made
            }
            Placement::Panel(edge) => {
                let there = order.iter().copied();
                let mut there = there.filter(|&w| state.edge_of(w) == Some(edge));
                match there.next() {
                    Some(panel) => (!elsewhere || panel != focused).then_some(panel),
                    None => self.make_panel(session, edge, size, id),
                }
            }
            Placement::Popup(place) => {
                // What the user is looking at is not taken from them unasked.
                if elsewhere && state.popup() == Some(focused) {
                    return None;
                }
                self.pop_up(session, id, place, size)
            }
        }
    }

    /// Divides the window with the focus to make one for a buffer, which closing it
    /// later knows.
    fn make_window(
        &mut self,
        session: SessionId,
        divide: Divide,
        size: Option<Size>,
        id: BufferId,
    ) -> Option<WindowId> {
        let share = match size {
            Some(Size::Percent(percent)) => of_percent(percent),
            _ => HALF,
        };
        let made = self.split_window(session, divide, share, Some(id)).ok()?;
        self.size_made(session, made, &[divide], size);
        Some(made)
    }
}

#[cfg(test)]
mod apart_tests {
    use super::{Span, apart};

    #[test]
    fn spans_are_parted_with_the_largest_on_top() {
        let span = |bytes, scale| Span {
            bytes,
            scale,
            widths: None,
            shown: None,
        };
        assert_eq!(
            apart(&[span(0..10, 140), span(3..5, 200)]),
            [span(0..3, 140), span(3..5, 200), span(5..10, 140)]
        );
        assert_eq!(
            apart(&[span(0..2, 140), span(2..4, 140)]),
            [span(0..4, 140)]
        );
        assert_eq!(
            apart(&[span(0..0, 140), span(0..0, 120)]),
            [span(0..0, 140)]
        );
    }
}
