//! The signature of the function being called, as a language server gives it: asked
//! for as arguments are typed, or by a command, and shown until the cursor has left
//! the call. No script runs for it, so that typing waits for nothing.

use super::{Editor, Effect, RequestId, Session, SessionId};
use crate::buffer::Version;
use crate::language::{DocumentJob, SignatureHelp};
use crate::local::SIGNATURE_HELP_SETTING;
use crate::{BufferId, Setting};

/// What a session has asked and been told of signatures.
#[derive(Debug, Default)]
pub(super) struct Signing {
    /// The character typed since this was last looked at.
    pub(super) typed: Option<char>,
    /// The question not yet answered, and whether a command put it.
    asked: Option<(RequestId, bool)>,
    /// Where the cursor was when it was last asked about.
    at: Option<(BufferId, Version, usize)>,
    shown: Option<SignatureHelp>,
    /// The label of the one stepped to, which later answers are turned to.
    chosen: Option<String>,
}

impl Signing {
    /// Whether one is shown or on its way, which moving the cursor may change.
    fn active(&self) -> bool {
        self.shown.is_some() || self.asked.is_some()
    }
}

impl Editor {
    /// The signature to show a session.
    pub fn signature(&self, session: SessionId) -> Option<&SignatureHelp> {
        self.sessions.get(&session)?.signing.shown.as_ref()
    }

    /// Where a session's cursor is, if a language server serves its buffer and its
    /// keys go to it.
    fn signed_place(&self, state: &Session) -> Option<(BufferId, Version, usize)> {
        let buffer = state.window.buffer;
        if state.prompt.is_some() || state.search.is_some() {
            return None;
        }
        let open = self.buffers.get(&buffer)?;
        let head = open.buffer.selection(state.window.view)?.primary().head;
        let served = self.languages.is_document(buffer);
        served.then(|| (buffer, open.buffer.version(), head))
    }

    /// Asks again about a session's cursor where there is reason to.
    pub(super) fn settle_signature(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let typed = state.signing.typed;
        if typed.is_none() && !state.signing.active() {
            return;
        }
        let place = self.signed_place(state);
        // A command run for the user is let finish first.
        if state.blocked() {
            return;
        }
        let automatic = place.is_some_and(|(buffer, ..)| {
            let wanted = self.setting_in(buffer, SIGNATURE_HELP_SETTING);
            !matches!(wanted, Some(Setting::Bool(false)))
        });
        let at = state.signing.at;
        // What was shown of another buffer says nothing here.
        let left = at.map(|(buffer, ..)| buffer) != place.map(|(buffer, ..)| buffer);
        if state.signing.active() && (place.is_none() || left) {
            self.end_signature(session, effects);
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.signing.typed = None;
        let Some(place) = place else {
            return;
        };
        let again = state.signing.active();
        let moved = again && state.signing.at != Some(place);
        if (typed.is_some() && automatic) || moved {
            self.ask_signature(session, place, typed, false, effects);
        }
    }

    /// Asks for the signature at a session's cursor, as a command does.
    pub(super) fn ask_signature_now(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let state = self.sessions.get(&session);
        match state.and_then(|state| self.signed_place(state)) {
            // Asked again where one of several is shown, the next is.
            Some(place) if self.next_signature(session, place) => {
                self.document_cursor(session, effects);
            }
            Some(place) => self.ask_signature(session, place, None, true, effects),
            None => {
                let text = "No language server serves this buffer".to_owned();
                effects.push(Effect::Message { session, text });
            }
        }
    }

    /// Shows the signature after the one shown, if there is another and it was
    /// shown for this place.
    fn next_signature(&mut self, session: SessionId, place: (BufferId, Version, usize)) -> bool {
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        let signing = &mut state.signing;
        let several = |one: &mut SignatureHelp| !one.others.is_empty();
        if signing.at != Some(place) || signing.asked.is_some() {
            return false;
        }
        let Some(one) = signing.shown.take_if(several) else {
            return false;
        };
        let next = one.next();
        signing.chosen = Some(next.label.clone());
        signing.shown = Some(next);
        true
    }

    fn ask_signature(
        &mut self,
        session: SessionId,
        place: (BufferId, Version, usize),
        typed: Option<char>,
        manual: bool,
        effects: &mut Vec<Effect>,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let again = state.signing.shown.is_some();
        // A command's question stays one however far the cursor moves meanwhile.
        let manual = manual || state.signing.asked.is_some_and(|(_, manual)| manual);
        let replaces = state.signing.asked.map(|(request, _)| request);
        self.next_request += 1;
        let request = RequestId(self.next_request);
        state.signing.asked = Some((request, manual));
        state.signing.at = Some(place);
        let (buffer, version, offset) = place;
        let job = DocumentJob::Signature {
            request,
            buffer,
            version,
            offset,
            typed,
            again,
            manual,
            replaces,
        };
        effects.push(Effect::Document(Box::new(job)));
    }

    /// Takes a session's signature away, and what it has asked.
    pub(super) fn end_signature(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if let Some((request, _)) = std::mem::take(&mut state.signing).asked {
            let job = DocumentJob::Forget { request };
            effects.push(Effect::Document(Box::new(job)));
        }
    }

    /// Takes in what a server says, to the session that still waits for it.
    pub(super) fn signed(
        &mut self,
        request: RequestId,
        help: Option<SignatureHelp>,
        effects: &mut Vec<Effect>,
    ) {
        let asked = |state: &Session| state.signing.asked.map(|(asked, _)| asked);
        let found = self.sessions.iter_mut();
        let mut found = found.filter(|(_, state)| asked(state) == Some(request));
        let Some((&session, state)) = found.next() else {
            return;
        };
        let manual = state.signing.asked.take().is_some_and(|(_, manual)| manual);
        if help.is_none() && manual {
            let text = "No signature here".to_owned();
            effects.push(Effect::Message { session, text });
        }
        let chosen = state.signing.chosen.as_ref();
        state.signing.shown = help.map(|mut one| {
            let mut others = one.others.iter();
            let at = chosen.and_then(|chosen| others.position(|other| other.label == *chosen));
            for _ in 0..at.map_or(0, |at| at + 1) {
                one = one.next();
            }
            one
        });
        self.document_cursor(session, effects);
    }
}
