//! Killing buffers, and saving one a command was not run in. See
//! `docs/features/buffers.md`.

use std::path::PathBuf;

use super::{
    BufferId, Editor, Effect, MESSAGES, Read, RecoveryCopy, RequestId, SessionId, Window,
    request_save,
};
use crate::format::FileFormat;
use crate::script::BufferState;
use crate::text::Text;

const SCRATCH: &str = "*scratch*";
const GONE: &str = "That buffer has already been killed";

/// A buffer to be killed once the write under way has ended.
#[derive(Clone, Copy)]
pub(super) struct Doomed {
    /// Who asked.
    pub(super) session: SessionId,
    /// The version whose unsaved changes they agreed to lose.
    pub(super) discard: Option<u64>,
}

impl Editor {
    /// What a script is told of each open buffer, in the order they were opened.
    pub(super) fn buffer_states(&self) -> Vec<BufferState> {
        self.buffers
            .iter()
            .map(|(&id, open)| BufferState {
                id,
                path: open.path.clone(),
                modified: open.buffer.is_modified(),
                version: open.buffer.version().number(),
            })
            .collect()
    }

    /// Saves a buffer for a session, wherever it is shown, if it has changes.
    pub(super) fn save_buffer(
        &mut self,
        session: SessionId,
        id: BufferId,
        effects: &mut Vec<Effect>,
    ) {
        let Some(open) = self.buffers.get_mut(&id) else {
            effects.push(say(session, GONE));
            return;
        };
        let saved = request_save(
            id,
            open,
            session,
            false,
            &mut self.writes,
            &mut self.next_request,
            effects,
        );
        if let Err(error) = saved {
            effects.push(say(session, error.0));
        }
    }

    /// Closes a buffer, unless that would lose changes to a file that the session has
    /// not agreed to lose: `discard` is the version whose changes it has. While the
    /// buffer is being written, this waits for the write to end.
    pub(super) fn kill_buffer(
        &mut self,
        session: SessionId,
        id: BufferId,
        discard: Option<u64>,
        effects: &mut Vec<Effect>,
    ) {
        if id == self.messages {
            effects.push(say(session, format!("{MESSAGES} cannot be killed")));
            return;
        }
        let Some(open) = self.buffers.get_mut(&id) else {
            effects.push(say(session, GONE));
            return;
        };
        // A write that outlived its buffer could finish after a later buffer's.
        if open.writing.is_some() {
            open.doomed = Some(Doomed { session, discard });
            let text = format!("{} will be killed once it has been written", open.name);
            effects.push(say(session, text));
            return;
        }
        let version = open.buffer.version().number();
        if open.path.is_some() && open.buffer.is_modified() && discard != Some(version) {
            let why = match discard {
                Some(_) => "has changed since you were asked",
                None => "has unsaved changes",
            };
            let text = format!("{} {why}, so it was not killed", open.name);
            effects.push(say(session, text));
            return;
        }
        self.remove_buffer(session, id, effects);
    }

    /// Takes an open buffer and everything kept about it out of the editor.
    fn remove_buffer(&mut self, killer: SessionId, id: BufferId, effects: &mut Vec<Effect>) {
        // Searches go first: they expect their buffer to be there.
        let searching: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| state.search.as_ref().is_some_and(|s| s.buffer == id))
            .map(|(&session, _)| session)
            .collect();
        for &session in &searching {
            self.end_search(session, effects);
        }
        let Some(open) = self.buffers.remove(&id) else {
            return;
        };
        effects.push(Effect::Closed { buffer: id });
        if let Some(path) = open.path {
            self.forget_file(path, &open.copy, effects);
        }
        // There is always a scratch buffer: sessions start in it.
        if id == self.scratch {
            self.scratch = self.add_buffer(SCRATCH, None, Text::new(), FileFormat::default());
            effects.push(Effect::Opened {
                buffer: self.scratch,
                snapshot: self.buffers[&self.scratch].buffer.snapshot(),
            });
        }
        let mut showing = Vec::new();
        for (&session, state) in &mut self.sessions {
            state.window.offsets.remove(&id);
            // The views of the marks kept there went with the buffer.
            state.window.rings.remove(&id);
            state.window.previous.retain(|&earlier| earlier != id);
            state.typing.take_if(|typing| typing.buffer == id);
            if let Some(running) = &mut state.running
                && running.buffer == id
            {
                running.killed = true;
            }
            if state.window.buffer == id {
                // What its last command did, it did here.
                state.last = None;
                showing.push(session);
            }
        }
        for session in showing {
            let next = self.replacement(&self.sessions[&session].window);
            self.show(session, next);
            if session != killer {
                let next = &self.buffers[&next].name;
                // Only the scratch buffer is followed by one of its own name.
                let next = if *next == open.name {
                    "a new one"
                } else {
                    next
                };
                let text = format!("{} was killed, so this window shows {next}", open.name);
                effects.push(say(session, text));
            }
        }
        // What waited for a search that has gone with the buffer.
        for session in searching {
            self.take_waiting(session, effects);
        }
    }

    /// What a window is to show when its buffer goes: the one it showed most recently,
    /// else the newest of the others, leaving the scratch and messages buffers to last.
    fn replacement(&self, window: &Window) -> BufferId {
        let newest = || {
            let mut others = self.buffers.keys().rev().copied();
            others.find(|&id| id != self.scratch && id != self.messages)
        };
        let earlier = window.previous.last().copied();
        earlier.or_else(newest).unwrap_or(self.scratch)
    }

    /// Removes this run's recovery copies for a buffer that is going, and doubts the
    /// reads under way, which may have seen its file before its last save.
    fn forget_file(&mut self, path: PathBuf, copy: &RecoveryCopy, effects: &mut Vec<Effect>) {
        for read in self.reads.values_mut() {
            read.outdated.push(path.clone());
        }
        let pending = copy.pending.as_ref();
        // Whether there will be a copy of the file once what is under way is done.
        let kept = pending
            .filter(|pending| pending.path == path)
            .map_or(copy.holds.is_some(), |pending| pending.holds.is_some());
        // A file the buffer left, whose copy is not yet on its way out. If a buffer
        // that has come to the file since has taken the copy over, or is making one
        // of its own, the copy there is no longer this one's to remove.
        let left = copy.left.clone().filter(|left| {
            let leaving =
                pending.is_some_and(|pending| pending.path == *left && pending.holds.is_none());
            let taken = self.buffers.values().any(|other| {
                let asked = other.copy.pending.as_ref();
                let making =
                    asked.is_some_and(|asked| asked.path == *left && asked.holds.is_some());
                other.sees_to_copy_of(left) || other.path.as_ref() == Some(left) && making
            });
            !leaving && !taken
        });
        for path in left.into_iter().chain(kept.then_some(path)) {
            self.next_request += 1;
            effects.push(Effect::AutoSave {
                request: RequestId(self.next_request),
                path,
                contents: None,
            });
        }
    }

    /// Asks for a file again, for those still waiting to see it.
    pub(super) fn read_again(&mut self, read: Read, effects: &mut Vec<Effect>) {
        if read.waiting.is_empty() {
            return;
        }
        self.next_request += 1;
        let request = RequestId(self.next_request);
        let path = read.path.clone();
        let outdated = Vec::new();
        self.reads.insert(request, Read { outdated, ..read });
        effects.push(Effect::ReadFile { request, path });
    }
}

fn say(session: SessionId, text: impl Into<String>) -> Effect {
    Effect::Message {
        session,
        text: text.into(),
    }
}
