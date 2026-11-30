//! Formatting as you type: after a character, a language server may lay out what was
//! just written. Nothing waits for it, and nothing is said of it.

use super::{Editor, Effect, SessionId};
use crate::Setting;
use crate::language::DocumentJob;
use crate::local::FORMAT_ON_TYPE_SETTING;

impl Editor {
    /// Asks about what a session has typed, once its command has run.
    pub(super) fn settle_typed(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.formatting.is_none() || state.blocked() {
            return;
        }
        let typed = state.formatting.take();
        let away = state.prompt.is_some() || state.search.is_some();
        let (buffer, view) = (state.window.buffer, state.window.view);
        let wanted = self.setting_in(buffer, FORMAT_ON_TYPE_SETTING);
        let wanted = matches!(wanted, Some(Setting::Bool(true)));
        if away || !wanted || !self.languages.is_document(buffer) {
            return;
        }
        let at = self.buffers.get(&buffer).and_then(|open| {
            let head = open.buffer.selection(view)?.primary().head;
            Some((open.buffer.version(), head))
        });
        let (Some(typed), Some((version, offset))) = (typed, at) else {
            return;
        };
        let (tab_size, spaces) = self.layout_options(buffer);
        let job = DocumentJob::TypedFormat {
            session,
            buffer,
            version,
            offset,
            typed,
            tab_size,
            spaces,
        };
        effects.push(Effect::Document(Box::new(job)));
    }
}
