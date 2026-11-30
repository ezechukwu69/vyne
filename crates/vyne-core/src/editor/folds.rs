//! Folding: lines a window does not show, kept for each buffer it has shown them
//! in. See `docs/features/syntax.md`.
//!
//! The folds of a window are one selection of a view of the buffer, each stretch from
//! the end of the line it is under to the end of its last line, so that they move
//! with the text as cursors do.

use super::{Editor, OpenBuffer, SessionId, Window};
use crate::buffer::ViewId;
use crate::selection::{Selection, SelectionRange};
use crate::wrap::Hidden;

impl Window {
    /// What this window folds away of the buffer it shows.
    pub(super) fn hidden_of(&self, open: &OpenBuffer) -> Hidden {
        Hidden::new(
            self.folds_of(open)
                .into_iter()
                .map(|(under, last)| under + 1..last + 1),
        )
    }

    /// The folds of this window in the buffer it shows, in order: each the line it is
    /// under and its last line.
    pub(super) fn folds_of(&self, open: &OpenBuffer) -> Vec<(usize, usize)> {
        let view = self.folds.get(&self.buffer);
        let Some(folds) = view.and_then(|&view| open.buffer.selection(view)) else {
            return Vec::new();
        };
        let text = open.buffer.text();
        let lines = folds
            .ranges()
            .iter()
            .map(|range| (text.line_of(range.start()), text.line_of(range.end())));
        // One whose text has gone folds nothing.
        lines.filter(|(under, last)| last > under).collect()
    }
}

/// Makes these the folds of a window in the buffer it shows, leaving out any that
/// would hide nothing or lie past the end.
pub(super) fn put(
    window: &mut Window,
    open: &mut OpenBuffer,
    folds: &[(usize, usize)],
    next: &mut u64,
) {
    let text = open.buffer.text();
    let count = text.line_count();
    let end = |line: usize| text.line_range(line).end;
    let ranges: Vec<SelectionRange> = folds
        .iter()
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

impl Editor {
    /// What one of a session's windows folds away.
    pub fn hidden(&self, window: &Window) -> Hidden {
        let open = self.buffers.get(&window.buffer);
        open.map(|open| window.hidden_of(open)).unwrap_or_default()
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
