//! Writing a buffer to a file other than the one it visits, which it then visits
//! instead: `write-file`. See `docs/features/write-file.md`.

use super::display::Showing;
use super::*;

const GONE: &str = "The buffer is gone, so nothing was written";

/// A path a session waits to hear about, to write a buffer there.
pub(super) struct Finding {
    pub(super) request: RequestId,
    /// The command that asked.
    pub(super) command: String,
    buffer: BufferId,
    path: PathBuf,
    /// The command that decides about a file found there. Without one it is
    /// overwritten.
    ask: Option<String>,
}

impl Editor {
    /// Asks what is at the path a command wants the buffer written to, unless it
    /// plainly cannot be. The session's input waits for the answer.
    pub(super) fn find_target(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        command: String,
        path: String,
        ask: Option<String>,
        effects: &mut Vec<Effect>,
    ) {
        let path = PathBuf::from(path);
        let prompt = self.sessions.get(&session).and_then(|s| s.prompt.as_ref());
        // A prompt's input is not among the buffers, and nor is a buffer the command
        // has killed.
        let refusal = match self.buffers.get(&buffer) {
            None if prompt.is_some_and(|prompt| prompt.window.buffer == buffer) => {
                Some("A prompt's input cannot be written to a file".to_owned())
            }
            None => Some(GONE.to_owned()),
            Some(open) if open.read_only => Some(format!(
                "{} is read-only and cannot be made to visit a file",
                open.name
            )),
            Some(_) if !path.is_absolute() => {
                Some(format!("{} is not an absolute path", path.display()))
            }
            Some(open) => open.writing.map(|_| still_writing(&open.name)),
        };
        if let Some(text) = refusal {
            effects.push(Effect::Message { session, text });
            return;
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        self.next_request += 1;
        let request = RequestId(self.next_request);
        effects.push(Effect::FindFile {
            request,
            path: path.clone(),
        });
        state.finding = Some(Finding {
            request,
            command,
            buffer,
            path,
            ask,
        });
    }

    /// Gives up on the path a session waits to hear about, along with what waited.
    pub(super) fn quit_finding(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> bool {
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        let Some(finding) = state.finding.take() else {
            return false;
        };
        state.waiting.clear();
        state.window.mark_active = false;
        effects.push(Effect::CancelRead {
            request: finding.request,
        });
        effects.push(Effect::Message {
            session,
            text: "Quit".to_owned(),
        });
        true
    }

    pub(super) fn file_found(
        &mut self,
        request: RequestId,
        result: Result<Found, String>,
        effects: &mut Vec<Effect>,
    ) {
        let found = self.sessions.iter_mut().find_map(|(&session, state)| {
            let finding = state.finding.take_if(|finding| finding.request == request);
            finding.map(|finding| (session, finding))
        });
        let Some((session, finding)) = found else {
            return;
        };
        let Finding {
            buffer, path, ask, ..
        } = finding;
        match result {
            Err(error) => {
                let text = format!("cannot write {}: {error}", path.display());
                effects.push(Effect::Message { session, text });
            }
            Ok(Found { path, exists }) => {
                if let Some(text) = self.in_the_way(buffer, &path) {
                    effects.push(Effect::Message { session, text });
                } else if let Some(command) = ask.as_ref().filter(|_| exists) {
                    // The question is about the buffer, so it is what must be shown,
                    // though a file read meanwhile may have taken the window.
                    if self.sessions[&session].window.buffer != buffer {
                        let how = Showing {
                            focus: true,
                            ..Showing::default()
                        };
                        let _ = self.display(session, buffer, how, effects);
                    }
                    match path.into_os_string().into_string() {
                        Ok(path) => self.run(session, command, Asked::About(&[path]), effects),
                        Err(path) => {
                            let path = PathBuf::from(path);
                            let text = format!("{} is not UTF-8", path.display());
                            effects.push(Effect::Message { session, text });
                        }
                    }
                } else {
                    // The buffer's own file is saved to, any other is moved to.
                    let open = self.buffers.get_mut(&buffer);
                    let open = open.expect("nothing is in the way of it");
                    let to = (open.path.as_ref() != Some(&path)).then_some(path);
                    let wanted = Wanted {
                        session,
                        overwrite: ask.is_none(),
                        to,
                    };
                    start_write(
                        buffer,
                        open,
                        wanted,
                        &mut self.writes,
                        &mut self.next_request,
                        effects,
                    );
                }
            }
        }
        self.take_waiting(session, effects);
    }

    /// Why a buffer cannot be written to the file of this true path now, if it cannot.
    fn in_the_way(&self, buffer: BufferId, path: &Path) -> Option<String> {
        let Some(open) = self.buffers.get(&buffer) else {
            return Some(GONE.to_owned());
        };
        // One buffer at most visits a file, and one write at most is made to it.
        let other = self
            .buffer_of(path)
            .filter(|&other| other != buffer)
            .map(|other| &self.buffers[&other].name);
        if let Some(name) = other {
            let path = path.display();
            return Some(format!(
                "Buffer {name} is visiting {path}, so nothing was written there"
            ));
        }
        if open.writing.is_some() {
            return Some(still_writing(&open.name));
        }
        let claimed = self
            .writes
            .values()
            .any(|write| write.to.as_deref() == Some(path));
        claimed.then(|| format!("{} is already being written", path.display()))
    }

    /// Makes a buffer visit the file it has just been written to, and take its name.
    pub(super) fn visit(
        &mut self,
        id: BufferId,
        path: PathBuf,
        written: Version,
        effects: &mut Vec<Effect>,
    ) {
        let name = file_name(&path);
        let name = self.unused_name(&name, Some(id));
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        open.name = name;
        // What an earlier run kept was for the file now left. It stays kept.
        open.recovery = None;
        open.recovered = false;
        let copy = &mut open.copy;
        if let Some(old) = open.path.replace(path)
            && copy.left.is_none()
            && (copy.holds.is_some() || copy.pending.is_some())
        {
            copy.left = Some(old);
        }
        // This run may have left a copy for the new file too. Saying that it holds
        // what was written has it removed, or replaced if there are changes since.
        copy.holds = Some(written);
        copy.failing = false;
        // There is always a scratch buffer for new sessions to begin in.
        if id == self.scratch {
            self.scratch = self.add_buffer("*scratch*", None, Text::new(), FileFormat::default());
            effects.push(Effect::Opened {
                buffer: self.scratch,
                snapshot: self.buffers[&self.scratch].buffer.snapshot(),
            });
        }
    }

    /// `name`, or `name<2>` and so on if a buffer other than `except` has that.
    pub(super) fn unused_name(&self, name: &str, except: Option<BufferId>) -> String {
        let taken = |name: &str| {
            self.buffers
                .iter()
                .any(|(&id, open)| Some(id) != except && open.name == name)
        };
        let mut unused = name.to_owned();
        let mut number = 1;
        while taken(&unused) {
            number += 1;
            unused = format!("{name}<{number}>");
        }
        unused
    }
}

/// What a buffer visiting a file is called, if no other buffer is.
pub(super) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn still_writing(name: &str) -> String {
    format!("{name} is still being written; try again once it is done")
}
