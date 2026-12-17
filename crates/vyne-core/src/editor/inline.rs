//! What language servers have written in the text. Diagnostics go in full on rows
//! under the cursor's line. Those of
//! other lines go at the end of theirs, which takes no rows and is the server's to do.
//! The rows are counted here, as it is the core that keeps the cursor in view.

use std::borrow::Cow;

use super::{Editor, SessionId, Window};
use crate::local::{
    CODE_LENSES_SETTING, INLINE_DIAGNOSTICS_LINES_SETTING, INLINE_DIAGNOSTICS_SETTING,
    INLINE_DIAGNOSTICS_STYLE_SETTING,
};
use crate::wrap::{TAB_WIDTH, breaks};
use crate::{BufferId, Lens, Setting, Severity};

/// The most rows taken, and the bytes read of a line of a message.
const ROWS: usize = 12;
const BYTES: usize = 2000;

/// The columns before the words of a row: a symbol and a space.
const BEFORE: usize = 2;

impl Editor {
    /// Whether what language servers say of a buffer is written in its text.
    pub fn writes_diagnostics(&self, buffer: BufferId) -> bool {
        let wanted = self.setting_in(buffer, INLINE_DIAGNOSTICS_SETTING);
        !matches!(wanted, Some(Setting::Bool(false)))
    }

    /// What language servers offer beside the lines of a buffer, if it is to be
    /// shown, in the order of its text.
    pub fn lenses_shown(&self, buffer: BufferId) -> Vec<Cow<'_, Lens>> {
        let wanted = self.setting_in(buffer, CODE_LENSES_SETTING);
        match matches!(wanted, Some(Setting::Bool(false))) {
            true => Vec::new(),
            false => self.lenses(buffer),
        }
    }

    /// Whether only the cursor's line of a buffer has it written.
    pub fn writes_diagnostics_at_cursor_only(&self, buffer: BufferId) -> bool {
        let wanted = self.setting_in(buffer, INLINE_DIAGNOSTICS_LINES_SETTING);
        matches!(wanted, Some(Setting::Text(lines)) if lines == "current")
    }

    /// Whether what language servers say is written on rows of their own under each line,
    /// pointing at the column, rather than at the ends of lines.
    pub fn writes_diagnostics_under(&self, buffer: BufferId) -> bool {
        let wanted = self.setting_in(buffer, INLINE_DIAGNOSTICS_STYLE_SETTING);
        matches!(wanted, Some(Setting::Text(style)) if style == "under")
    }

    /// A setting's value in a buffer.
    pub(super) fn setting_in(&self, buffer: BufferId, name: &str) -> Option<&Setting> {
        let open = self.buffers.get(&buffer)?;
        let own = self.locals.of(open).get(name).copied();
        own.or_else(|| self.style.setting(name))
    }

    /// The rows a window shows under its cursor's line, which say in full what
    /// language servers say of it. Only the window a session's keys go to has any,
    /// and they take no more than half of it.
    pub fn rows_under(&self, session: SessionId, window: &Window) -> Vec<(Severity, String)> {
        let focused = self.sessions.get(&session);
        let focused = focused.is_some_and(|state| state.window.id == window.id);
        let most = ROWS.min(window.rows / 2);
        // Under every line they take rows of the server's own, which the core need not keep.
        if !focused
            || most == 0
            || !self.writes_diagnostics(window.buffer)
            || self.writes_diagnostics_under(window.buffer)
        {
            return Vec::new();
        }
        let Some(open) = self.buffers.get(&window.buffer) else {
            return Vec::new();
        };
        let Some(selection) = open.buffer.selection(window.view) else {
            return Vec::new();
        };
        let text = open.buffer.text();
        let line = text.line_of(selection.primary().head);
        let mut here = self.diagnostics(window.buffer);
        here.retain(|one| text.line_of(one.range.start) == line);
        here.sort_by_key(|one| one.severity);
        let mut rows = Vec::new();
        for one in here {
            let sign = match one.severity {
                Severity::Error => "diagnostic-error-sign",
                Severity::Warning => "diagnostic-warning-sign",
                Severity::Information => "diagnostic-info-sign",
                Severity::Hint => "diagnostic-hint-sign",
            };
            let sign = match self.style.setting(sign) {
                Some(Setting::Text(sign)) if !sign.is_empty() => sign.as_str(),
                _ => " ",
            };
            let named = [&one.source, &one.code];
            let named: Vec<&str> = named.into_iter().map(String::as_str).collect();
            let named = named.join(" ");
            let mut said = one.message.trim_end().to_owned();
            if !named.trim().is_empty() {
                said = format!("{said} [{}]", named.trim());
            }
            let mut first = true;
            for written in said.lines() {
                let written = &written[..written.floor_char_boundary(BYTES)];
                let written: String = written
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                // A window of unknown width parts nothing.
                let parted = match window.columns.checked_sub(BEFORE) {
                    Some(columns) if columns > 0 => breaks(&written, columns, TAB_WIDTH),
                    _ => Vec::new(),
                };
                let ends = parted.iter().copied().chain([written.len()]);
                let starts = [0].into_iter().chain(parted.iter().copied());
                for (start, end) in starts.zip(ends) {
                    let before = if first { sign } else { " " };
                    first = false;
                    let words = written[start..end].trim_end();
                    rows.push((one.severity, format!("{before} {words}")));
                    if rows.len() > most {
                        rows.truncate(most);
                        if let Some(last) = rows.last_mut() {
                            last.1 = "  …".to_owned();
                        }
                        return rows;
                    }
                }
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Diagnostic, Event, Selection};

    #[test]
    fn an_edit_that_shortens_the_text_moves_what_a_server_said_before_it_is_read() {
        let session = SessionId(1);
        let mut editor = Editor::new();
        editor.handle(Event::SessionStarted { session, user: 1 });
        editor.handle(Event::Viewport { session, rows: 8 });
        let window = &editor.sessions[&session].window;
        let id = window.buffer;
        let buffer = &mut editor.buffers.get_mut(&id).expect("it is shown").buffer;
        let changes = crate::ChangeSet::replace(0..0, "one\ntwo").expect("the whole text");
        let made = crate::Transaction::new(buffer.version(), changes, crate::Origin::user(1));
        buffer.apply(made).expect("it fits");
        let said = Diagnostic {
            range: 7..7,
            severity: Severity::Error,
            message: "here".to_owned(),
            source: String::new(),
            code: String::new(),
            unused: false,
            deprecated: false,
        };
        editor.languages.pretend(id, buffer, vec![said]);
        let buffer = &mut editor.buffers.get_mut(&id).expect("it is shown").buffer;
        let changes = crate::ChangeSet::replace(3..7, "").expect("a part of it");
        let made = crate::Transaction::new(buffer.version(), changes, crate::Origin::user(1));
        buffer.apply(made).expect("it fits");
        // A window follows its cursor before the documents are settled.
        editor.follow(session);
        assert_eq!(editor.diagnostics(id)[0].range, 3..3);
    }

    #[test]
    fn the_rows_under_the_cursor_stay_in_view_with_it() {
        let session = SessionId(1);
        let mut editor = Editor::new();
        editor.handle(Event::SessionStarted { session, user: 1 });
        editor.handle(Event::Viewport { session, rows: 8 });
        let window = &editor.sessions[&session].window;
        let (id, view) = (window.buffer, window.view);
        let buffer = &mut editor.buffers.get_mut(&id).expect("it is shown").buffer;
        let text = "line\n".repeat(30);
        let changes = crate::ChangeSet::replace(0..0, &text).expect("the whole text");
        let made = crate::Transaction::new(buffer.version(), changes, crate::Origin::user(1));
        buffer.apply(made).expect("it fits");
        let said = Diagnostic {
            range: 50..51,
            severity: Severity::Error,
            message: "one\ntwo\nthree".to_owned(),
            source: String::new(),
            code: String::new(),
            unused: false,
            deprecated: false,
        };
        editor.languages.pretend(id, buffer, vec![said]);
        // The cursor at a place, and the lines then first shown and the rows under it.
        let mut at = |offset: usize| {
            let buffer = &mut editor.buffers.get_mut(&id).expect("it is shown").buffer;
            let to = Selection::cursor(offset);
            let version = buffer.version();
            buffer
                .set_selection(view, version, to)
                .expect("in the text");
            editor.follow(session);
            let window = &editor.sessions[&session].window;
            let under = editor.rows_under(session, window);
            let first = editor.first_line(session).expect("a window");
            (first, under.len())
        };
        assert_eq!(at(0), (0, 0));
        // Line 10 would be the last of eight rows: three more take it further up.
        let (first, under) = at(50);
        assert_eq!(under, 3);
        assert!(first <= 10 && 10 - first + 1 + under <= 8, "{first}");
        // Off the line there are none, and nothing needs to move.
        assert_eq!(at(55), (first, 0));
        // A window too low for all of them keeps the cursor and shows fewer.
        editor.handle(Event::Viewport { session, rows: 4 });
        let buffer = &mut editor.buffers.get_mut(&id).expect("it is shown").buffer;
        let to = Selection::cursor(50);
        let version = buffer.version();
        buffer
            .set_selection(view, version, to)
            .expect("in the text");
        editor.follow(session);
        let window = &editor.sessions[&session].window;
        let under = editor.rows_under(session, window);
        let first = editor.first_line(session).expect("a window");
        assert_eq!(under.len(), 2);
        assert_eq!(under[1].1, "  …");
        assert!(first <= 10 && 10 - first + 1 + under.len() <= 4, "{first}");
    }
}
