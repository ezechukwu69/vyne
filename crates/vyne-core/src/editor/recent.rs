//! The buffer of recent keys, `*Recent keys*`: what `view-recent-keys` shows is kept
//! up to date here as keys are pressed, since a hook beside typing may not write it.
//! See `docs/site/recent-keys.md`.

use super::{Editor, Effect, SessionId};
use crate::script::LOSSAGE;
use crate::{BufferId, Key, KeyLog, Text, Version};

/// The name of the buffer.
pub const RECENT_KEYS: &str = "*Recent keys*";

/// What the buffer holds of the keys noted so far.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shown {
    buffer: BufferId,
    /// The buffer as this wrote it: another version means a command wrote it anew.
    version: Version,
    /// How many keys had been noted by then.
    noted: u64,
}

impl Editor {
    /// Notes the keys that ran a command, for `view-recent-keys`, but not those typed
    /// into a secret or fed by a script.
    pub(super) fn note_keys(&mut self, session: SessionId, keys: &[Key], command: &str) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let secret = state
            .prompt
            .as_ref()
            .is_some_and(|prompt| prompt.is_secret());
        if !secret && !state.keys.replaying {
            state.keys.note(keys, command);
        }
    }

    /// Adds the keys noted since the buffer was last written to it, if it is open and
    /// a window shows it.
    pub(super) fn settle_recent_keys(&mut self, effects: &mut Vec<Effect>) {
        let found = self
            .buffers
            .iter()
            .find(|(_, open)| open.name == RECENT_KEYS && open.read_only);
        let Some(&id) = found.map(|(id, _)| id) else {
            self.recent_shown = None;
            return;
        };
        let showing = self
            .sessions
            .iter()
            .find(|(_, state)| state.windows().any(|window| window.buffer == id));
        let Some((&session, state)) = showing else {
            return;
        };
        let (noted, version) = (state.keys.noted, self.buffers[&id].buffer.version());
        // Text a command wrote is as of the keys noted by then.
        let shown = match self.recent_shown {
            Some(shown) if shown.buffer == id && shown.version == version => shown,
            _ => Shown {
                buffer: id,
                version,
                noted,
            },
        };
        let new = usize::try_from(noted - shown.noted).unwrap_or(usize::MAX);
        let state = &self.sessions[&session];
        if new > 0 {
            let lines = state.keys.lossage.iter().rev().take(new).rev();
            let added: String = lines.map(|line| KeyLog::line(line) + "\n").collect();
            let end = self.buffers[&id].buffer.text().len();
            let too_many = |text: &Text| {
                let kept = text.line_count() - 1;
                if kept > LOSSAGE {
                    text.line_range(kept - LOSSAGE).start
                } else {
                    0
                }
            };
            self.extend_log(id, end, added, too_many, effects);
        }
        let version = self.buffers[&id].buffer.version();
        self.recent_shown = Some(Shown {
            buffer: id,
            version,
            noted,
        });
    }
}
