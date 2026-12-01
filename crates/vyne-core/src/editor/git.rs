//! Keeping what Git says of the files of the buffers in sight, and how their text
//! differs from it. Git is run, and texts compared, elsewhere.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Editor, Effect, RequestId, Session, SessionId};
use crate::BufferId;
use crate::buffer::Version;
use crate::compare::Change;
use crate::git::{CompareJob, GIT_SETTING, GitFile};
use crate::style::Setting;

/// A comparison under way, which is told to stop when this is dropped.
struct Comparing {
    request: RequestId,
    dropped: Arc<AtomicBool>,
}

impl Drop for Comparing {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

/// What is known of one buffer's file.
#[derive(Default)]
pub(super) struct Tracking {
    /// The path Git was last asked about. None once what it said is out of date.
    asked: Option<PathBuf>,
    /// The question under way, and its path. One at a time.
    reading: Option<(RequestId, PathBuf)>,
    /// What Git said, of the path it said it of.
    file: Option<(PathBuf, Arc<GitFile>)>,
    changes: Vec<Change>,
    /// The version of the text last asked to be compared.
    compared: Option<Version>,
    /// One at a time, and not stopped for being behind: while someone types, a large
    /// text would otherwise never be compared.
    comparing: Option<Comparing>,
}

impl Editor {
    fn tracks(&self, buffer: BufferId) -> bool {
        self.setting_in(buffer, GIT_SETTING) == Some(&Setting::Bool(true))
    }

    /// Asks Git about the files of the buffers in sight where what is known is out of
    /// date, and has their text compared where it has changed.
    pub(super) fn settle_git(&mut self, effects: &mut Vec<Effect>) {
        let windows = self.sessions.values().flat_map(Session::windows);
        let shown: BTreeSet<BufferId> = windows.map(|window| window.buffer).collect();
        for id in shown {
            if !self.tracks(id) {
                continue;
            }
            let Some(open) = self.buffers.get_mut(&id) else {
                continue;
            };
            let Some(path) = open.path.clone().filter(|_| !open.private) else {
                continue;
            };
            let git = &mut open.git;
            // What was said of the file the buffer visited before.
            if git.file.take_if(|(of, _)| *of != path).is_some() {
                git.changes.clear();
                git.comparing = None;
            }
            if git.reading.is_none() && git.asked.as_ref() != Some(&path) {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                git.asked = Some(path.clone());
                git.reading = Some((request, path.clone()));
                effects.push(Effect::ReadGit {
                    request,
                    buffer: id,
                    path,
                });
            }
            let version = open.buffer.version();
            if let Some((_, file)) = &git.file
                && git.comparing.is_none()
                && git.compared != Some(version)
            {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                let dropped = Arc::new(AtomicBool::new(false));
                git.compared = Some(version);
                git.comparing = Some(Comparing {
                    request,
                    dropped: Arc::clone(&dropped),
                });
                effects.push(Effect::Compare(Box::new(CompareJob {
                    request,
                    buffer: id,
                    file: Arc::clone(file),
                    text: open.buffer.text().clone(),
                    dropped,
                })));
            }
        }
    }

    pub(super) fn git_read(&mut self, request: RequestId, buffer: BufferId, file: Option<GitFile>) {
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let git = &mut open.git;
        let Some((_, path)) = git.reading.take_if(|(wanted, _)| *wanted == request) else {
            return;
        };
        if open.path.as_ref() != Some(&path) {
            return;
        }
        // The same answer, as after most saves, leaves what was found of it.
        if git.file.as_ref().map(|(_, file)| &**file) == file.as_ref() {
            return;
        }
        git.comparing = None;
        git.compared = None;
        if file.as_ref().is_none_or(|file| file.base.is_none()) {
            git.changes.clear();
        }
        git.file = file.map(|file| (path, Arc::new(file)));
        self.owe_status_of(buffer);
    }

    pub(super) fn git_compared(
        &mut self,
        request: RequestId,
        buffer: BufferId,
        changes: Option<Vec<Change>>,
    ) {
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let git = &mut open.git;
        if git.comparing.take_if(|c| c.request == request).is_none() {
            return;
        }
        let Some(changes) = changes else {
            return;
        };
        let differs = git.changes != changes;
        git.changes = changes;
        if differs {
            self.owe_status_of(buffer);
        }
    }

    /// Takes what Git said of the files that depend on this one of a repository's as
    /// out of date.
    pub(super) fn git_changed(&mut self, path: &Path) {
        for open in self.buffers.values_mut() {
            let watched = open.git.file.as_ref().map(|(_, file)| &file.watched);
            if watched.is_some_and(|watched| watched.iter().any(|one| one == path)) {
                open.git.asked = None;
            }
        }
    }

    /// Takes what Git said of a buffer's file as out of date, as after it is written.
    pub(super) fn git_outdated(&mut self, buffer: BufferId) {
        if let Some(open) = self.buffers.get_mut(&buffer) {
            open.git.asked = None;
        }
    }

    fn owe_status_of(&mut self, buffer: BufferId) {
        let showing: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| state.window.buffer == buffer)
            .map(|(&session, _)| session)
            .collect();
        for session in showing {
            self.owe_status(session);
        }
    }

    /// The files of repositories to be looked at for changes: see
    /// [`Event::GitChanged`](super::Event).
    pub fn git_watched(&self) -> BTreeSet<PathBuf> {
        let files = self
            .buffers
            .values()
            .filter_map(|open| open.git.file.as_ref());
        files.flat_map(|(_, file)| file.watched.clone()).collect()
    }

    /// What Git says of a buffer's file, where it is asked about.
    pub(super) fn git_file(&self, buffer: BufferId) -> Option<Arc<GitFile>> {
        let open = self.buffers.get(&buffer).filter(|_| self.tracks(buffer))?;
        open.git.file.as_ref().map(|(_, file)| Arc::clone(file))
    }

    /// The lines of a buffer that differ from its file's last commit, as last found,
    /// which for a moment after a change may be of the text before it.
    pub fn line_changes(&self, buffer: BufferId) -> &[Change] {
        let open = self.buffers.get(&buffer).filter(|_| self.tracks(buffer));
        open.map_or(&[], |open| &open.git.changes)
    }
}
