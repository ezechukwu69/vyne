//! What a language server says of the cursor, asked for as the user pauses: a line
//! for the message area, shown for as long as the cursor stays, and the other uses of
//! what is there, marked for as long as it stays within one of them.

use super::*;
use crate::language::{Answer, Query};
use crate::markdown::{self, Rendered};

/// The buffer `describe-symbol-at-point` writes in full what a server says.
const DOCUMENTATION: &str = "*documentation*";

/// The setting that has the other uses of what is at the cursor marked.
pub(super) const HIGHLIGHT_SETTING: &str = "symbol-highlights";

/// The command that asks for a new name, whose prompt has every place of the name marked.
const RENAME_COMMAND: &str = "rename-symbol";

/// A place in a buffer's text of a version.
type Place = (BufferId, Version, usize);

#[derive(Debug, Default)]
pub(super) struct Hovered {
    /// The question under way.
    asked: Option<RequestId>,
    /// Where the cursor was when last asked about.
    at: Option<Place>,
    /// What there is to say of that place, in one line and in whole.
    line: Option<String>,
    whole: Option<String>,
    /// What the documentation buffer was last given of a server's.
    pub(super) told: String,
    /// The question under way of where else what is at a place is used.
    marking: Option<(RequestId, Place)>,
    /// The place last answered of, and the uses of what is there.
    marked: Option<(Place, Vec<Range<usize>>)>,
    /// What a command shows beside the cursor, and where the cursor was.
    pub(super) beside: Option<(Place, Rendered)>,
}

impl Editor {
    /// Where a session's cursor is, if its keys go to its text.
    pub(super) fn cursor_place(&self, session: SessionId) -> Option<Place> {
        let state = self.sessions.get(&session)?;
        if state.prompt.is_some() || state.search.is_some() || state.menu.is_some() {
            return None;
        }
        let buffer = state.window.buffer;
        let open = self.buffers.get(&buffer)?;
        let selection = open.buffer.selection(state.window.view)?;
        Some((buffer, open.buffer.version(), selection.primary().head))
    }

    /// Shows Markdown beside a session's cursor, until its next key.
    pub(super) fn show_at_cursor(&mut self, session: SessionId, source: &str) {
        let place = self.cursor_place(session);
        if let Some(state) = self.sessions.get_mut(&session) {
            let said = markdown::render(source);
            state.hover.beside = place
                .map(|place| (place, said))
                .filter(|(_, said)| !said.text.is_empty());
        }
    }

    /// What a command shows beside a session's cursor, while it is where it was.
    pub fn shown_at_cursor(&self, session: SessionId) -> Option<&Rendered> {
        let place = self.cursor_place(session)?;
        let (at, said) = self.sessions.get(&session)?.hover.beside.as_ref()?;
        (*at == place).then_some(said)
    }

    /// Where a session's cursor is, if what is said of it is wanted.
    fn hover_place(&self, session: SessionId) -> Option<Place> {
        let place = self.cursor_place(session)?;
        let wanted = self.setting_in(place.0, HINT_SETTING);
        let asked = wanted != Some(&Setting::Bool(false));
        (asked && self.languages.is_document(place.0)).then_some(place)
    }

    /// Asks about the cursor of every session that has come to rest somewhere new.
    pub(super) fn ask_hovers(&mut self, effects: &mut Vec<Effect>) {
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        for session in sessions {
            let Some(place) = self.hover_place(session) else {
                continue;
            };
            let Some(state) = self.sessions.get_mut(&session) else {
                continue;
            };
            if state.hover.at == Some(place) {
                continue;
            }
            if let Some(request) = state.hover.asked.take() {
                let job = DocumentJob::Forget { request };
                effects.push(Effect::Document(Box::new(job)));
            }
            self.next_request += 1;
            let request = RequestId(self.next_request);
            state.hover.asked = Some(request);
            state.hover.at = Some(place);
            state.hover.line = None;
            state.hover.whole = None;
            let (buffer, version, offset) = place;
            let job = DocumentJob::Ask {
                request,
                buffer,
                version,
                offset,
                query: Query::Hover,
            };
            effects.push(Effect::Document(Box::new(job)));
        }
    }

    /// Asks where else what is at the cursor is used, of every session that has come
    /// to rest outside what was last marked.
    pub(super) fn ask_highlights(&mut self, effects: &mut Vec<Effect>) {
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        for session in sessions {
            let place = self.cursor_place(session);
            let Some(place) = place.or_else(|| self.renaming_place(session)) else {
                continue;
            };
            let wanted = self.setting_in(place.0, HIGHLIGHT_SETTING);
            if wanted == Some(&Setting::Bool(false))
                || !self.languages.is_document(place.0)
                || !self.symbol_highlights(session).is_empty()
            {
                continue;
            }
            let Some(state) = self.sessions.get_mut(&session) else {
                continue;
            };
            let hover = &mut state.hover;
            let answered = hover.marked.as_ref().is_some_and(|(at, _)| *at == place);
            if answered || hover.marking.is_some_and(|(_, at)| at == place) {
                continue;
            }
            if let Some((request, _)) = hover.marking.take() {
                let job = DocumentJob::Forget { request };
                effects.push(Effect::Document(Box::new(job)));
            }
            self.next_request += 1;
            let request = RequestId(self.next_request);
            hover.marking = Some((request, place));
            let (buffer, version, offset) = place;
            let job = DocumentJob::Ask {
                request,
                buffer,
                version,
                offset,
                query: Query::Highlights,
            };
            effects.push(Effect::Document(Box::new(job)));
        }
    }

    /// Takes in where what is at a place is used, and says whether this was asked at a
    /// pause. A server that cannot answer is not remarked on.
    pub(super) fn highlights_answered(&mut self, request: RequestId, answer: &Answer) -> bool {
        let mut all = self.sessions.values_mut();
        let asked = |one: &&mut Session| one.hover.marking.is_some_and(|(id, _)| id == request);
        let Some(state) = all.find(asked) else {
            return false;
        };
        let Some((_, place)) = state.hover.marking.take() else {
            return false;
        };
        let ranges = match answer {
            Answer::Ranges(ranges) => ranges.clone(),
            _ => Vec::new(),
        };
        state.hover.marked = Some((place, ranges));
        true
    }

    /// Where the cursor is of a session that is asked for the new name of what is there.
    fn renaming_place(&self, session: SessionId) -> Option<Place> {
        let state = self.sessions.get(&session)?;
        let asking = state
            .prompt
            .as_ref()
            .is_some_and(|ask| ask.command == RENAME_COMMAND);
        let open = self.buffers.get(&state.window.buffer)?;
        let selection = open.buffer.selection(state.window.view)?;
        let head = selection.primary().head;
        asking.then_some((state.window.buffer, open.buffer.version(), head))
    }

    /// Every place of what is being renamed in a buffer, for any window that shows it, from
    /// the first question asked as the new name is asked for until the answer or the end of
    /// the question.
    pub fn renaming_highlights(&self, buffer: BufferId) -> &[Range<usize>] {
        let found = || {
            self.sessions.iter().find_map(|(&session, state)| {
                let (of, version, head) = self.renaming_place(session)?;
                let ((marked, at, _), ranges) = state.hover.marked.as_ref()?;
                let current = (*marked, *at) == (of, version) && of == buffer;
                let wanted = self.setting_in(of, HIGHLIGHT_SETTING) != Some(&Setting::Bool(false));
                let on = ranges
                    .iter()
                    .any(|range| range.start <= head && head <= range.end);
                (current && on && wanted).then_some(&ranges[..])
            })
        };
        found().unwrap_or_default()
    }

    /// The uses to be marked for a session: those last answered, while the text is
    /// the same, the cursor is on one of them and they are wanted.
    pub fn symbol_highlights(&self, session: SessionId) -> &[Range<usize>] {
        let found = || {
            let (buffer, version, head) = self.cursor_place(session)?;
            let ((of, at, _), ranges) = self.sessions.get(&session)?.hover.marked.as_ref()?;
            let wanted = self.setting_in(buffer, HIGHLIGHT_SETTING);
            let current = (*of, *at) == (buffer, version);
            let on = ranges
                .iter()
                .any(|range| range.start <= head && head <= range.end);
            (current && on && wanted != Some(&Setting::Bool(false))).then_some(&ranges[..])
        };
        found().unwrap_or_default()
    }

    /// Takes in the answer to a question asked at a pause, and says whether this was
    /// one. A server that cannot answer is not remarked on.
    pub(super) fn hover_answered(
        &mut self,
        request: RequestId,
        answer: &Answer,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let mut all = self.sessions.iter_mut();
        let Some((&session, state)) = all.find(|(_, one)| one.hover.asked == Some(request)) else {
            return false;
        };
        state.hover.asked = None;
        let Answer::Told(told) = answer else {
            return true;
        };
        state.hover.line = markdown::summary(told);
        state.hover.whole = state.hover.line.is_some().then(|| told.clone());
        self.document_cursor(session, effects);
        true
    }

    /// Brings the documentation buffer up to date with what servers say of a session's
    /// cursor, where it holds what one said before: anything else there is being read.
    pub(super) fn document_cursor(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let place = self.hover_place(session);
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let signature = self.signature(session).map(|help| help.whole.as_str());
        let hover = &state.hover;
        let whole = hover.whole.as_deref().filter(|_| hover.at == place);
        let parts: Vec<&str> = signature.into_iter().chain(whole).collect();
        let Rendered { text, faces } = markdown::render(&parts.join("\n\n---\n\n"));
        let earlier = &hover.told;
        let holds = !earlier.is_empty()
            && self.buffers.values().any(|open| {
                open.name == DOCUMENTATION && open.buffer.text().to_string() == *earlier
            });
        if text.is_empty() || !holds || text == *earlier {
            return;
        }
        // One a script has made is not for writing in, and stays as it is.
        if self
            .set_text(
                DOCUMENTATION,
                &text,
                (Vec::new(), Vec::new(), faces),
                false,
                Some(0),
                effects,
            )
            .is_ok()
            && let Some(state) = self.sessions.get_mut(&session)
        {
            state.hover.told = text;
        }
    }

    /// What a language server says of a session's cursor, in one line, if it was
    /// asked since the cursor came to be where it is.
    pub fn hovered(&self, session: SessionId) -> Option<&str> {
        let place = self.hover_place(session)?;
        let hover = &self.sessions.get(&session)?.hover;
        hover.line.as_deref().filter(|_| hover.at == Some(place))
    }
}
