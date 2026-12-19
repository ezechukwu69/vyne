//! Killing buffers, and saving one a command was not run in. See
//! `docs/features/buffers.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::windows::WindowId;
use super::{
    BufferId, Editor, Effect, MESSAGES, Read, RecoveryCopy, RequestId, SessionId, request_save,
};
use crate::format::FileFormat;
use crate::modes::{BUFFER_KILLED_HOOK, DIRECTORY_CHANGED_HOOK, DueHook};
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
                read_only: open.read_only,
                version: open.buffer.version().number(),
                // A rope's copy shares its pieces, so this costs next to nothing.
                text: open.buffer.text().clone(),
                major: open.modes.major.clone(),
                running: self
                    .processes
                    .get(&id)
                    .is_some_and(|running| !running.ended),
            })
            .collect()
    }

    /// Saves a buffer for a session, wherever it is shown, if it has changes.
    /// Writes a buffer as a command that hooks asked for does: the hooks of saving do
    /// not run again.
    pub(super) fn save_quietly(
        &mut self,
        session: SessionId,
        id: BufferId,
        effects: &mut Vec<Effect>,
    ) {
        let was = std::mem::replace(&mut self.in_hooks, true);
        let earlier = self.next_request;
        self.save_buffer(session, id, false, effects);
        self.in_hooks = was;
        // No hooks of saving once written either, or format-on-save formats again.
        // shortcut: a write already under way takes the next one with it, which then
        // runs them once more.
        for (request, write) in &mut self.writes {
            write.quiet |= request.0 > earlier;
        }
    }

    pub(super) fn save_buffer(
        &mut self,
        session: SessionId,
        id: BufferId,
        overwrite: bool,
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
            overwrite,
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

    /// The directories to be looked at for changes.
    pub fn watched(&self) -> BTreeSet<PathBuf> {
        let watched = self.buffers.values().flat_map(|open| &open.watched);
        watched.cloned().collect()
    }

    /// Watches these directories for the buffer of a name, in place of those it
    /// watched.
    pub(super) fn watch(
        &mut self,
        name: &str,
        paths: Vec<String>,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let open = self.buffers.values_mut().find(|open| open.name == name);
        let open = open.ok_or_else(|| format!("there is no buffer {name} to watch for"))?;
        open.watched = paths.into_iter().map(PathBuf::from).collect();
        open.changed.retain(|path| open.watched.contains(path));
        effects.push(Effect::Watch);
        Ok(())
    }

    /// Notes a change for each buffer that watches the directory.
    pub(super) fn directory_changed(&mut self, path: &Path) {
        for open in self.buffers.values_mut() {
            if open.watched.iter().any(|watched| watched == path) {
                open.changed.insert(path.to_owned());
            }
        }
    }

    /// Owes a session the hooks for changed directories of the buffers it shows, if
    /// it is free to run them now. What no session shows waits until one does.
    pub(super) fn settle_watches(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if state.blocked() || state.prompt.is_some() || state.search.is_some() {
            return;
        }
        let shown: Vec<BufferId> = state.windows().map(|window| window.buffer).collect();
        let hooked = self.modes.is_hooked(DIRECTORY_CHANGED_HOOK);
        for id in shown {
            let Some(open) = self.buffers.get_mut(&id) else {
                continue;
            };
            for path in std::mem::take(&mut open.changed) {
                if !hooked {
                    continue;
                }
                state.later.push(DueHook {
                    name: DIRECTORY_CHANGED_HOOK.to_owned(),
                    data: vec![open.name.clone(), path.display().to_string()],
                });
                // The disk set this off, not another hook.
                state.hook_runs = 0;
            }
        }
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
        self.processes.remove(&id);
        let path = open.path.as_ref().map(|path| path.display().to_string());
        let told = DueHook {
            name: BUFFER_KILLED_HOOK.to_owned(),
            data: vec![open.name.clone(), path.unwrap_or_default()],
        };
        self.owe_session(killer, told);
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
        // The windows that were made to show it, which go with it.
        let mut made = Vec::new();
        for (&session, state) in &mut self.sessions {
            state.typing.take_if(|typing| typing.buffer == id);
            if let Some(running) = &mut state.running
                && running.buffer == id
            {
                running.killed = true;
            }
            if state.window.buffer == id {
                // What its last command did, it did here.
                state.last = None;
            }
            let panels: Vec<WindowId> = state
                .windows()
                .map(|window| window.id)
                .filter(|&window| state.edge_of(window).is_some())
                .collect();
            let popup = state.popup();
            for window in state.windows_mut() {
                window.offsets.remove(&id);
                // The views of the marks kept there went with the buffer.
                window.rings.remove(&id);
                window.folds.remove(&id);
                window.made_folds.remove(&id);
                window.previous.retain(|&earlier| earlier != id);
                if window.buffer == id {
                    let panel = panels.contains(&window.id);
                    // A popup goes with its buffer, and a panel with nothing
                    // earlier to show.
                    let popup = popup == Some(window.id);
                    if popup || window.was_made_for(id) || panel && window.previous.is_empty() {
                        made.push((session, window.id));
                    }
                    let earlier = window.previous.clone();
                    showing.push((session, window.id, panel, popup, earlier));
                }
            }
        }
        let mut told = None;
        for (session, window, panel, popup, earlier) in showing {
            // A panel goes back to what it showed, wherever else that may be shown.
            let next = match earlier.last().filter(|_| panel) {
                Some(&earlier) => earlier,
                None => self.replacement(&earlier),
            };
            self.in_window(session, window, |editor| editor.put(session, next));
            // A session is told once, however many of its windows showed it.
            if !popup && session != killer && told.replace(session) != Some(session) {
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
        // Each shows a buffer that is there before it is closed, which takes one
        // window being left.
        for (session, window) in made {
            self.close_one(session, window);
        }
        for state in self.sessions.values_mut() {
            state.popups.forget(id);
        }
        // What waited for a search that has gone with the buffer.
        for session in searching {
            self.take_waiting(session, effects);
        }
    }

    /// What a window is to show when its buffer goes: the one it showed most
    /// recently, of `earlier`, else the newest of the others, leaving the scratch and
    /// messages buffers to last. One that the display rules only ever show elsewhere
    /// is passed over.
    fn replacement(&self, earlier: &[BufferId]) -> BufferId {
        let others = self.buffers.keys().rev().copied();
        let others = others.filter(|&id| id != self.scratch && id != self.messages);
        let earlier = earlier.iter().rev().copied();
        let mut wanted = earlier.chain(others);
        wanted.find(|&id| self.may_fill(id)).unwrap_or(self.scratch)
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
