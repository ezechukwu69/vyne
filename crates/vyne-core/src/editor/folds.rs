//! Folding: lines a window does not show, kept for each buffer it has shown them
//! in. See `docs/features/syntax.md`.
//!
//! The folds of a window are one selection of a view of the buffer, each stretch from
//! the end of the line it is under to the end of its last line, so that they move
//! with the text as cursors do.
//!
//! One made by hand is remembered while it is open, and may lie within or across another,
//! so each has a view of its own: from the start of the line it is under to the start of
//! the line after its last, so that a line added under the first or the last one deleted
//! leaves it the lines it is of.

use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use super::{Editor, OpenBuffer, SessionId, Window};
use crate::buffer::ViewId;
use crate::local::FOLD_MARKERS_SETTING;
use crate::selection::{Selection, SelectionRange};
use crate::syntax::{fold_lines, indent_folds};
use crate::wrap::Hidden;
use crate::{BufferId, Setting};

impl Window {
    /// What this window folds away of the buffer it shows.
    pub(super) fn hidden_of(&self, open: &OpenBuffer) -> Hidden {
        Hidden::new(
            self.folds_of(open)
                .into_iter()
                .map(|(under, last)| under + 1..last + 1),
        )
    }

    /// The folds of this window in the buffer it shows, in order and the outer of two
    /// before the inner: each the line it is under and its last line.
    pub(super) fn folds_of(&self, open: &OpenBuffer) -> Vec<(usize, usize)> {
        let view = self.folds.get(&self.buffer);
        let folds = view.and_then(|&view| open.buffer.selection(view));
        let text = open.buffer.text();
        let lines = folds
            .iter()
            .flat_map(|folds| folds.ranges())
            .map(|range| (text.line_of(range.start()), text.line_of(range.end())));
        // One whose text has gone folds nothing.
        let lines = lines.filter(|(under, last)| last > under);
        let made = self.made(open).filter(|&(_, closed)| closed);
        in_order(lines.chain(made.map(|(lines, _)| lines)).collect())
    }

    /// The folds made by hand in this window in the buffer it shows, open or closed, in
    /// the order of [`Self::folds_of`].
    pub(super) fn made_folds_of(&self, open: &OpenBuffer) -> Vec<(usize, usize)> {
        in_order(self.made(open).map(|(lines, _)| lines).collect())
    }

    /// The lines of each fold made by hand, and whether it is closed.
    fn made(&self, open: &OpenBuffer) -> impl Iterator<Item = ((usize, usize), bool)> {
        let made = self.made_folds.get(&self.buffer).into_iter().flatten();
        made.filter_map(|&(view, closed)| Some((made_lines(open, view)?, closed)))
    }
}

fn in_order(mut folds: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    folds.sort_unstable_by_key(|&(under, last)| (under, Reverse(last)));
    folds.dedup();
    folds
}

/// The lines of a fold made by hand, unless its text has gone or is of one line.
fn made_lines(open: &OpenBuffer, view: ViewId) -> Option<(usize, usize)> {
    let range = open.buffer.selection(view)?.primary();
    let text = open.buffer.text();
    let (under, mut last) = (text.line_of(range.start()), text.line_of(range.end()));
    if last > under && text.line_range(last).start == range.end() {
        last -= 1;
    }
    (last > under).then_some((under, last))
}

/// Gives a new window the folds made by hand in the one it is made from.
pub(super) fn copy_made(old: &Window, new: &mut Window, open: &mut OpenBuffer, next: &mut u64) {
    let mut made = Vec::new();
    for &(view, closed) in old.made_folds.get(&old.buffer).into_iter().flatten() {
        if let Some(range) = open.buffer.selection(view).cloned() {
            made.push((attach(open, range, next), closed));
        }
    }
    new.made_folds.insert(old.buffer, made);
}

fn attach(open: &mut OpenBuffer, selection: Selection, next: &mut u64) -> ViewId {
    *next += 1;
    let view = ViewId(*next);
    open.buffer.attach_view(view);
    open.buffer
        .set_selection(view, open.buffer.version(), selection)
        .expect("places in the current text");
    view
}

/// Makes these the folds of a window in the buffer it shows, leaving out any that
/// would hide nothing or lie past the end. Those made by hand that are not among them are
/// open, and still remembered.
pub(super) fn put(
    window: &mut Window,
    open: &mut OpenBuffer,
    folds: &[(usize, usize)],
    next: &mut u64,
) {
    let made = window.made_folds.entry(window.buffer).or_default();
    made.retain(|&(view, _)| {
        let range = open.buffer.selection(view).map(Selection::primary);
        let gone = range.is_none_or(|range| range.is_cursor());
        if gone {
            open.buffer.detach_view(view);
        }
        !gone
    });
    let mut theirs = Vec::new();
    for (view, closed) in made {
        let lines = made_lines(open, *view);
        *closed = lines.is_some_and(|lines| folds.contains(&lines));
        theirs.extend(lines);
    }
    let text = open.buffer.text();
    let count = text.line_count();
    let end = |line: usize| text.line_range(line).end;
    let ranges: Vec<SelectionRange> = folds
        .iter()
        .filter(|fold| !theirs.contains(fold))
        .filter(|&&(under, last)| under < last && last < count)
        .map(|&(under, last)| SelectionRange::new(end(under), end(last)))
        .collect();
    // Those that overlap are made one.
    let Some(selection) = Selection::new(ranges, 0) else {
        if let Some(view) = window.folds.remove(&window.buffer) {
            open.buffer.detach_view(view);
        }
        return;
    };
    let view = *window.folds.entry(window.buffer).or_insert_with(|| {
        *next += 1;
        ViewId(*next)
    });
    open.buffer.attach_view(view);
    open.buffer
        .set_selection(view, open.buffer.version(), selection)
        .expect("the ends of lines of the current text");
}

/// Buffers of more lines than this show no fold markers: working out what may be folded
/// goes over all of the text.
const MARKED_LINES: usize = 20_000;

impl Editor {
    /// Whether the gutter of a buffer's windows marks the lines that start something
    /// that may be folded.
    pub fn marks_folds(&self, buffer: BufferId) -> bool {
        let wanted = self.setting_in(buffer, FOLD_MARKERS_SETTING);
        matches!(wanted, Some(Setting::Bool(true)))
    }

    /// What may be folded in a buffer, in the order of the lines each starts on: the
    /// parts of its syntax or, without any, the lines indented under another. Kept
    /// for the text it was worked out of. None for a buffer too long to mark.
    pub fn foldable(&self, buffer: BufferId) -> Arc<Vec<(usize, usize)>> {
        let Some(open) = self.buffers.get(&buffer) else {
            return Arc::default();
        };
        let text = open.buffer.text();
        if text.line_count() > MARKED_LINES {
            return Arc::default();
        }
        let version = open.buffer.version();
        let mut kept = self
            .foldable
            .lock()
            .unwrap_or_else(|gone| gone.into_inner());
        if let Some((_, found)) = kept.get(&buffer).filter(|(was, _)| *was == version) {
            return Arc::clone(found);
        }
        let read = |range: Range<usize>| {
            let range = text.floor_char_boundary(range.start)..text.floor_char_boundary(range.end);
            text.slice(range).unwrap_or_default()
        };
        let parts = open.tree().and_then(|tree| tree.folds(read).ok());
        let parts = parts.map(|parts| fold_lines(text, &parts));
        let found = Arc::new(match parts {
            Some(parts) if !parts.is_empty() => parts,
            _ => indent_folds(text),
        });
        kept.insert(buffer, (version, Arc::clone(&found)));
        found
    }

    /// What one of a session's windows folds away.
    pub fn hidden(&self, window: &Window) -> Hidden {
        let open = self.buffers.get(&window.buffer);
        open.map(|open| window.hidden_of(open)).unwrap_or_default()
    }

    /// Folds lines away in the session's window beside what it folds already, and
    /// remembers each as a fold made by hand.
    pub(super) fn make_folds(&mut self, session: SessionId, folds: &[(usize, usize)]) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        let Some(open) = self.buffers.get_mut(&window.buffer) else {
            return;
        };
        let text = open.buffer.text();
        // The empty line after a final line break is not told from the end of the one before.
        let end = text.line_count() - 1;
        let blank = end > 0 && text.line_range(end).is_empty();
        let folds: Vec<_> = folds
            .iter()
            .filter(|&&(_, last)| last <= end)
            .map(|&(under, last)| (under, last - usize::from(blank && last == end)))
            .filter(|(under, last)| under < last)
            .collect();
        let known = window.made_folds_of(open);
        for &(under, last) in folds.iter().filter(|fold| !known.contains(fold)) {
            let text = open.buffer.text();
            let end = match last + 1 < text.line_count() {
                true => text.line_range(last + 1).start,
                false => text.len(),
            };
            let range = SelectionRange::new(text.line_range(under).start, end);
            let range = Selection::new(vec![range], 0).expect("one range");
            let view = attach(open, range, &mut self.next_view);
            let made = window.made_folds.entry(window.buffer).or_default();
            made.push((view, true));
        }
        let mut closed = window.folds_of(open);
        closed.extend(folds);
        self.set_folds(session, &closed);
    }

    /// Forgets these folds made by hand in the session's window, and shows their lines.
    pub(super) fn forget_folds(&mut self, session: SessionId, folds: &[(usize, usize)]) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        let Some(open) = self.buffers.get_mut(&window.buffer) else {
            return;
        };
        let mut closed = window.folds_of(open);
        closed.retain(|fold| !folds.contains(fold));
        let made = window.made_folds.entry(window.buffer).or_default();
        made.retain(|&(view, _)| {
            let forgotten = made_lines(open, view).is_some_and(|lines| folds.contains(&lines));
            if forgotten {
                open.buffer.detach_view(view);
            }
            !forgotten
        });
        self.set_folds(session, &closed);
    }

    /// The folds made by hand in one of a session's windows, open or closed.
    pub fn made_folds(&self, window: &Window) -> Vec<(usize, usize)> {
        let open = self.buffers.get(&window.buffer);
        open.map(|open| window.made_folds_of(open))
            .unwrap_or_default()
    }

    /// Replaces the folds of the session's window, and moves any cursor that they
    /// would hide to the end of the line it is then folded under.
    pub(super) fn set_folds(&mut self, session: SessionId, folds: &[(usize, usize)]) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        let Some(open) = self.buffers.get_mut(&window.buffer) else {
            return;
        };
        put(window, open, folds, &mut self.next_view);
        let hidden = window.hidden_of(open);
        let Some(selection) = open.buffer.selection(window.view) else {
            return;
        };
        let text = open.buffer.text();
        let shown = selection.ranges().iter().map(|range| {
            let line = text.line_of(range.head);
            match hidden.shown(line) {
                under if under != line => SelectionRange::cursor(text.line_range(under).end),
                _ => *range,
            }
        });
        let shown = Selection::new(shown.collect(), selection.primary_index());
        let shown = shown.expect("one for each there was");
        if shown != *selection {
            window.mark_active = false;
            open.buffer
                .set_selection(window.view, open.buffer.version(), shown)
                .expect("the ends of lines of the current text");
        }
    }

    /// Opens the folds of the session's window that hide a cursor of it, however it
    /// came to be there.
    pub(super) fn reveal(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        let Some(open) = self.buffers.get_mut(&window.buffer) else {
            return;
        };
        let folds = window.folds_of(open);
        let Some(selection) = open.buffer.selection(window.view) else {
            return;
        };
        let text = open.buffer.text();
        let heads = selection.ranges().iter();
        let heads: Vec<usize> = heads.map(|range| text.line_of(range.head)).collect();
        let hides = |&(under, last): &(usize, usize)| {
            heads.iter().any(|&line| under < line && line <= last)
        };
        if folds.iter().any(hides) {
            let kept: Vec<_> = folds.into_iter().filter(|fold| !hides(fold)).collect();
            put(window, open, &kept, &mut self.next_view);
        }
    }
}
