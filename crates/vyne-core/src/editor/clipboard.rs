//! The system's clipboard, which is the client's to reach: what is killed or copied is
//! sent to it, and a command that yanks first waits for what it holds. See
//! `docs/features/clipboard.md`.

use super::{Asked, Editor, Effect, SessionId};
use crate::RequestId;
use crate::kill::{Join, Kill};
use crate::style::Setting;

/// The setting that lets killing and yanking reach the system's clipboard.
pub const CLIPBOARD_SETTING: &str = "clipboard";

/// The most bytes of text that go to the clipboard or come from it at once.
pub const CLIPBOARD_BYTES: usize = 8 * 1024 * 1024;

/// A command waiting to hear what the clipboard holds.
pub(super) struct Pasting {
    request: RequestId,
    pub(super) command: String,
}

/// A kill as the clipboard holds it: what each cursor took on lines of their own.
fn joined(kill: &Kill) -> String {
    kill.join("\n")
}

impl Editor {
    /// Whether a session's kills and yanks go by the clipboard.
    fn uses_clipboard(&self, session: SessionId) -> bool {
        let wanted = self.style.setting(CLIPBOARD_SETTING);
        let state = self.sessions.get(&session);
        matches!(wanted, Some(Setting::Bool(true))) && state.is_some_and(|state| state.clipboard)
    }

    /// Sends the latest kill to the clipboard.
    pub(super) fn offer_clipboard(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        if !self.uses_clipboard(session) {
            return;
        }
        let Some(newest) = self.sessions[&session].kills.get(0) else {
            return;
        };
        let text = joined(newest);
        if text.len() > CLIPBOARD_BYTES {
            let text = "Too much for the system's clipboard; kept for yanking here".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        }
        effects.push(Effect::SetClipboard { session, text });
    }

    /// Whether a command about to be run has to wait for the clipboard, which is then
    /// asked for.
    pub(super) fn wait_for_clipboard(
        &mut self,
        session: SessionId,
        command: &str,
        asked: &Asked<'_>,
        effects: &mut Vec<Effect>,
    ) -> bool {
        if !matches!(asked, Asked::Nothing) || !self.pasting.contains(command) {
            return false;
        }
        let uses = self.uses_clipboard(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        // What the clipboard held has just been taken in.
        if std::mem::take(&mut state.pasted) || !uses {
            return false;
        }
        self.next_request += 1;
        let request = RequestId(self.next_request);
        state.pasting = Some(Pasting {
            request,
            command: command.to_owned(),
        });
        effects.push(Effect::ReadClipboard { session, request });
        true
    }

    /// Takes what the clipboard holds as the latest kill, unless it is that already,
    /// and runs the command that waited for it.
    pub(super) fn clipboard_read(
        &mut self,
        session: SessionId,
        request: RequestId,
        text: Result<String, String>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // An answer to a question given up on says nothing.
        let Some(pasting) = state.pasting.take_if(|waiting| waiting.request == request) else {
            return;
        };
        match text {
            Ok(text) if text.len() > CLIPBOARD_BYTES => {
                let text = "The system's clipboard holds too much to yank".to_owned();
                effects.push(Effect::Message { session, text });
            }
            Ok(text) => {
                let newest = state.kills.get(0).map(joined);
                if !text.is_empty() && newest.as_deref() != Some(text.as_str()) {
                    state.kills.push(vec![text], Join::New);
                }
            }
            Err(why) => {
                let text = format!("{why}; yanking what was killed here");
                effects.push(Effect::Message { session, text });
            }
        }
        state.pasted = true;
        self.run(session, &pasting.command, Asked::Nothing, effects);
        self.take_waiting(session, effects);
    }

    /// Gives up waiting for the clipboard, along with what waited behind it.
    pub(super) fn quit_pasting(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> bool {
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        if state.pasting.take().is_none() {
            return false;
        }
        state.waiting.clear();
        state.window.mark_active = false;
        let text = "Quit".to_owned();
        effects.push(Effect::Message { session, text });
        true
    }
}
