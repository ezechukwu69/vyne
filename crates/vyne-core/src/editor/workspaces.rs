//! Workspaces: sets of windows and buffers for separate tasks. A workspace is a
//! description, which a session builds windows from as it comes to it and writes back
//! as it leaves: see `docs/decisions/0021-workspaces.md`.

use std::path::{Path, PathBuf};

use super::{Editor, Effect, Layout, Read, RequestId, SessionId, WINDOWS, Window, WindowId};
use crate::BufferId;
use crate::selection::Selection;
use crate::style::Setting;

/// The name of the workspace there is to begin with.
pub const FIRST_WORKSPACE: &str = "main";

/// The most workspaces there may be.
pub const WORKSPACES: usize = 64;

/// The setting that says whether workspaces are kept between runs.
pub const SAVE_WORKSPACES_SETTING: &str = "save-workspaces";

/// The setting that says whether the session of an earlier run is brought back: `ask`,
/// `always` or `never`.
pub const SESSION_RESTORE_SETTING: &str = "session-restore";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkspaceId(pub u64);

/// A buffer as a workspace knows it: open, or the file it is to be read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Open(BufferId),
    File(PathBuf),
}

/// What a window of a workspace shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pane {
    pub buffer: Shown,
    /// Where the cursor is: a line, and bytes into it, both from zero.
    pub line: usize,
    pub column: usize,
    /// The first line shown.
    pub top: usize,
    pub tabs: Vec<Shown>,
}

/// The windows of a workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Windows {
    /// How they are laid out, each numbered by its place in `panes`.
    pub layout: Layout,
    pub panes: Vec<Pane>,
    /// The place of the one with the keyboard.
    pub focused: usize,
}

#[derive(Clone, Debug)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    /// Where file names are asked in from a buffer that is of no file.
    pub directory: Option<PathBuf>,
    /// The buffers that have been shown in it, and not moved out.
    members: Vec<Shown>,
    /// Its windows as they were last left.
    windows: Option<Windows>,
}

/// What a script is told of a workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceState {
    pub name: String,
    pub directory: Option<PathBuf>,
    /// Whether the session is on it.
    pub current: bool,
    /// The names of its open buffers.
    pub buffers: Vec<String>,
}

/// A workspace as it is kept between runs: all of it by the paths of files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredWorkspace {
    pub name: String,
    pub directory: Option<PathBuf>,
    pub files: Vec<PathBuf>,
    /// A pane or tab of a buffer that has no file is left out or empty.
    pub windows: Option<Windows>,
    /// Whether it is where a new session starts.
    pub current: bool,
}

impl StoredWorkspace {
    /// Whether it holds a file to open again.
    #[must_use]
    pub fn has_files(&self) -> bool {
        let named =
            |shown: &Shown| matches!(shown, Shown::File(path) if !path.as_os_str().is_empty());
        let panes = self.windows.iter().flat_map(|windows| &windows.panes);
        !self.files.is_empty()
            || panes
                .flat_map(|pane| std::iter::once(&pane.buffer).chain(&pane.tabs))
                .any(named)
    }
}

/// Something a command does about workspaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceAction {
    /// Bring back the session of an earlier run that is kept: its workspaces, windows
    /// and files. What the window shows now stays in front.
    RestoreSession,
    /// Forget the session of an earlier run, so that it is not offered again.
    ForgetSession,
    /// Keep the workspaces as they are now as the session, at once.
    SaveSession,
    /// Make a workspace after the one the session is on, showing what its window
    /// does, and go to it.
    New {
        name: Option<String>,
        directory: Option<String>,
    },
    /// Go to the workspace of a name.
    Switch(String),
    /// Go to the workspace this many after this one, going round at the ends.
    Step(isize),
    /// Do away with the workspace the session is on. Its buffers stay open.
    Close,
    Rename(String),
    /// Move the workspace this many places on, as far as the ends.
    Move(isize),
    /// Move the buffer the window shows to the workspace of a name, which is made if
    /// there is none.
    Send(String),
}

impl Workspace {
    pub(super) fn first() -> Self {
        Self {
            id: WorkspaceId(0),
            name: FIRST_WORKSPACE.to_owned(),
            directory: None,
            members: Vec::new(),
            windows: None,
        }
    }
}

/// Whether a layout numbers each of so many panes once, and nothing else.
fn sound(windows: &Windows) -> bool {
    let mut numbered: Vec<u64> = windows.layout.windows().iter().map(|id| id.0).collect();
    numbered.sort_unstable();
    let count = windows.panes.len();
    (1..=WINDOWS).contains(&count)
        && windows.focused < count
        && numbered.into_iter().eq(0..count as u64)
}

/// A layout with each window's number replaced.
fn renumbered(layout: &Layout, number: &impl Fn(WindowId) -> WindowId) -> Layout {
    match layout {
        Layout::Window(id) => Layout::Window(number(*id)),
        Layout::Split {
            divide,
            share,
            spawned,
            first,
            second,
        } => Layout::Split {
            divide: *divide,
            share: *share,
            spawned: *spawned,
            first: Box::new(renumbered(first, number)),
            second: Box::new(renumbered(second, number)),
        },
    }
}

impl Editor {
    /// The workspaces, in order.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    /// The open buffers of a workspace, in the order they came to it.
    pub fn workspace_buffers(&self, id: WorkspaceId) -> Vec<BufferId> {
        let found = self.workspaces.iter().find(|space| space.id == id);
        let members = found.iter().flat_map(|space| &space.members);
        let mut open = Vec::new();
        for id in members.filter_map(|shown| self.resolve(shown)) {
            if !open.contains(&id) {
                open.push(id);
            }
        }
        open
    }

    /// The workspace a session is on.
    pub fn workspace_of(&self, session: SessionId) -> Option<WorkspaceId> {
        self.sessions.get(&session).map(|state| state.workspace)
    }

    /// Whether any session has left its windows to a workspace.
    pub(super) fn workspace_left(&self, id: WorkspaceId) -> bool {
        let found = self.workspaces.iter().find(|space| space.id == id);
        found.is_some_and(|space| space.windows.is_some())
    }

    /// What a script run for a session is told of the workspaces.
    pub(super) fn workspace_states(&self, session: SessionId) -> Vec<WorkspaceState> {
        let current = self.workspace_of(session);
        let states = self.workspaces.iter().map(|space| {
            let open = self.workspace_buffers(space.id);
            let names = open.iter().map(|id| self.buffers[id].name.clone());
            WorkspaceState {
                name: space.name.clone(),
                directory: space.directory.clone(),
                current: current == Some(space.id),
                buffers: names.collect(),
            }
        });
        states.collect()
    }

    fn resolve(&self, shown: &Shown) -> Option<BufferId> {
        match shown {
            Shown::Open(id) => self.buffers.contains_key(id).then_some(*id),
            Shown::File(path) => self.buffer_of(path),
        }
    }

    fn workspace_at(&self, id: WorkspaceId) -> Option<usize> {
        self.workspaces.iter().position(|space| space.id == id)
    }

    fn workspace_named(&self, name: &str) -> Option<WorkspaceId> {
        let found = self.workspaces.iter().find(|space| space.name == name);
        found.map(|space| space.id)
    }

    /// Counts what a session's windows show among its workspace's buffers.
    pub(super) fn settle_workspace(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let Some(at) = self.workspace_at(state.workspace) else {
            return;
        };
        let shown: Vec<BufferId> = state.windows().map(|window| window.buffer).collect();
        for id in shown {
            let members = &self.workspaces[at].members;
            if !members.iter().any(|one| self.resolve(one) == Some(id)) {
                self.workspaces[at].members.push(Shown::Open(id));
            }
        }
    }

    /// A session's ordinary windows as a workspace keeps them.
    fn describe(&self, session: SessionId) -> Option<Windows> {
        let state = self.sessions.get(&session)?;
        let ids = state.layout.windows();
        let panes = ids.iter().map(|&id| {
            let window = state.windows().find(|window| window.id == id)?;
            // One still waiting for its files is as it was described.
            let waiting = state.awaited.get(&id);
            if let Some(pane) = waiting.filter(|_| window.buffer == self.scratch) {
                return Some(pane.clone());
            }
            self.pane(window)
        });
        let panes: Vec<Pane> = panes.collect::<Option<_>>()?;
        let place = |id| ids.iter().position(|&found| found == id);
        Some(Windows {
            layout: renumbered(&state.layout, &|id| WindowId(place(id).unwrap_or(0) as u64)),
            panes,
            focused: place(state.window.id).unwrap_or(0),
        })
    }

    fn pane(&self, window: &Window) -> Option<Pane> {
        let buffer = &self.buffers.get(&window.buffer)?.buffer;
        let text = buffer.text();
        let head = |view| buffer.selection(view).map_or(0, |s| s.primary().head);
        let cursor = head(window.view);
        let line = text.line_of(cursor);
        Some(Pane {
            buffer: Shown::Open(window.buffer),
            line,
            column: cursor - text.line_range(line).start,
            top: text.line_of(head(window.anchor)),
            tabs: window.tabs.iter().map(|&id| Shown::Open(id)).collect(),
        })
    }

    /// Writes back to a session's workspace what its windows are.
    pub(super) fn leave_workspace(&mut self, session: SessionId) {
        let Some(windows) = self.describe(session) else {
            return;
        };
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        self.last_workspace = state.workspace;
        if let Some(at) = self.workspace_at(state.workspace) {
            self.workspaces[at].windows = Some(windows);
        }
    }

    /// Puts a session on a workspace, building its windows. The one it was on is not
    /// written back here.
    pub(super) fn enter_workspace(
        &mut self,
        session: SessionId,
        id: WorkspaceId,
        effects: &mut Vec<Effect>,
    ) {
        let Some(at) = self.workspace_at(id) else {
            return;
        };
        // As last left, or else as one who is on it has it.
        let windows = self.workspaces[at].windows.clone().or_else(|| {
            let others = self.sessions.iter();
            let on = others
                .filter(|&(&other, state)| other != session && state.workspace == id)
                .map(|(&other, _)| other)
                .next();
            self.describe(on?)
        });
        let windows = windows.filter(sound).unwrap_or_else(|| Windows {
            layout: Layout::Window(WindowId(0)),
            panes: vec![Pane {
                buffer: Shown::Open(self.scratch),
                line: 0,
                column: 0,
                top: 0,
                tabs: Vec::new(),
            }],
            focused: 0,
        });
        self.end_search(session, effects);
        while self
            .sessions
            .get(&session)
            .and_then(|s| s.popup())
            .is_some()
        {
            self.hide_popup(session);
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.workspace = id;
        self.last_workspace = id;
        // The new windows are made from an ordinary one.
        let old = state.layout.windows();
        if !old.contains(&state.window.id)
            && let Some(&first) = old.first()
        {
            self.leave_for(session, first);
        }
        let mut made = Vec::new();
        for _ in &windows.panes {
            match self.add_window(session, None) {
                Ok(id) => made.push(id),
                Err(_) => return,
            }
        }
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.layout = renumbered(&windows.layout, &|id| made[id.0 as usize]);
        state.focus(made[windows.focused]);
        state.awaited.clear();
        state.last = None;
        state.typing = None;
        for id in old {
            let Some(state) = self.sessions.get_mut(&session) else {
                return;
            };
            if let Some(at) = state.others.iter().position(|window| window.id == id) {
                let window = state.others.swap_remove(at);
                self.close_window(&window);
            }
        }
        self.arrange(session);
        for (window, pane) in made.into_iter().zip(windows.panes) {
            self.fill(session, window, &pane);
            let mut files = std::iter::once(&pane.buffer).chain(&pane.tabs);
            if files.any(|shown| self.awaits(shown))
                && let Some(state) = self.sessions.get_mut(&session)
            {
                state.awaited.insert(window, pane);
            }
        }
        self.arrange(session);
    }

    /// Whether a file is still being read.
    fn awaits(&self, shown: &Shown) -> bool {
        match shown {
            Shown::Open(_) => false,
            Shown::File(path) => self.reads.values().any(|read| &read.path == path),
        }
    }

    /// Makes a window show what a pane describes, as far as it is open.
    fn fill(&mut self, session: SessionId, window: WindowId, pane: &Pane) {
        let tabs: Vec<BufferId> = pane
            .tabs
            .iter()
            .filter_map(|shown| self.resolve(shown))
            .collect();
        let wanted = self.resolve(&pane.buffer);
        // One that is yet to be read has none of the others in its place meanwhile.
        let instead = || {
            let gone = !self.awaits(&pane.buffer);
            tabs.first().copied().filter(|_| gone)
        };
        let id = wanted.or_else(instead);
        let id = id.unwrap_or(self.scratch);
        self.in_window(session, window, |editor| {
            editor.put(session, id);
            let (Some(state), Some(open)) = (
                editor.sessions.get_mut(&session),
                editor.buffers.get_mut(&id),
            ) else {
                return;
            };
            let window = &mut state.window;
            window.preview = None;
            window.previous = tabs.iter().copied().filter(|&tab| tab != id).collect();
            window.tabs = tabs.clone();
            if !window.tabs.contains(&id) {
                window.tabs.push(id);
            }
            if wanted != Some(id) {
                return;
            }
            let snapshot = open.buffer.snapshot();
            let text = &snapshot.text;
            let start = |line: usize| text.line_range(line.min(text.line_count() - 1));
            let line = start(pane.line);
            let at = line.start.saturating_add(pane.column).min(line.end);
            let places = [
                (window.view, text.floor_char_boundary(at)),
                (window.anchor, start(pane.top).start),
            ];
            for (view, at) in places {
                open.buffer
                    .set_selection(view, snapshot.version, Selection::cursor(at))
                    .expect("a place in the text as it is");
            }
        });
        self.in_window(session, window, |editor| editor.follow(session));
    }

    /// Gives a window the tabs a pane describes that it has not got.
    fn add_tabs(&mut self, session: SessionId, window: WindowId, pane: &Pane) {
        let tabs: Vec<BufferId> = pane
            .tabs
            .iter()
            .filter_map(|shown| self.resolve(shown))
            .collect();
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let found = state.windows_mut().find(|found| found.id == window);
        let Some(found) = found else {
            return;
        };
        let earlier = std::mem::replace(&mut found.tabs, tabs);
        for tab in earlier {
            if !found.tabs.contains(&tab) {
                found.tabs.push(tab);
            }
        }
    }

    /// Fills the windows that waited for a file, now that it has been read or cannot be.
    pub(super) fn file_arrived(&mut self, path: &Path) {
        // It is a member as a buffer from now on, which it stays if it is renamed.
        if let Some(id) = self.buffer_of(path) {
            let members = self
                .workspaces
                .iter_mut()
                .flat_map(|space| &mut space.members);
            for shown in members {
                if matches!(shown, Shown::File(file) if file == path) {
                    *shown = Shown::Open(id);
                }
            }
        }
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        for session in sessions {
            let Some(state) = self.sessions.get(&session) else {
                continue;
            };
            let names = |shown: &Shown| matches!(shown, Shown::File(file) if file == path);
            let waiting: Vec<(WindowId, Pane)> = state
                .awaited
                .iter()
                .filter(|(_, pane)| names(&pane.buffer) || pane.tabs.iter().any(names))
                .map(|(&id, pane)| (id, pane.clone()))
                .collect();
            for (window, pane) in waiting {
                // One the user has put to other use is left alone.
                let state = self.sessions.get(&session);
                let shown = state.and_then(|state| {
                    let found = state.windows().find(|found| found.id == window);
                    found.map(|found| found.buffer)
                });
                if shown == Some(self.scratch) {
                    self.fill(session, window, &pane);
                } else if shown.is_some() && shown == self.resolve(&pane.buffer) {
                    // Its cursor may have been moved by now: only the tabs are due.
                    self.add_tabs(session, window, &pane);
                }
                let mut files = std::iter::once(&pane.buffer).chain(&pane.tabs);
                if !files.any(|shown| self.awaits(shown))
                    && let Some(state) = self.sessions.get_mut(&session)
                {
                    state.awaited.remove(&window);
                }
            }
        }
    }

    /// A name no workspace has, made of this one.
    fn free_name(&self, name: &str, own: Option<WorkspaceId>) -> String {
        let taken = |name: &str| {
            let found = self.workspace_named(name);
            found.is_some_and(|id| Some(id) != own)
        };
        let mut free = name.to_owned();
        let mut number = 1;
        while taken(&free) {
            number += 1;
            free = format!("{name}<{number}>");
        }
        free
    }

    /// Adds a workspace at a place, if there is room for another.
    fn add_workspace(
        &mut self,
        at: usize,
        name: Option<&str>,
        directory: Option<PathBuf>,
    ) -> Option<WorkspaceId> {
        if self.workspaces.len() >= WORKSPACES {
            return None;
        }
        let last = directory.as_deref().and_then(Path::file_name);
        let last = last.and_then(|name| name.to_str());
        let name = name.or(last).map_or_else(
            || (self.workspaces.len() + 1).to_string(),
            |name| name.replace(|c: char| c.is_control(), " "),
        );
        let name = self.free_name(&name, None);
        self.next_workspace += 1;
        let id = WorkspaceId(self.next_workspace);
        let new = Workspace {
            id,
            name,
            directory,
            members: Vec::new(),
            windows: None,
        };
        self.workspaces.insert(at.min(self.workspaces.len()), new);
        Some(id)
    }

    pub(super) fn switch_workspace(
        &mut self,
        session: SessionId,
        id: WorkspaceId,
        effects: &mut Vec<Effect>,
    ) {
        let state = self.sessions.get(&session);
        if state.is_none_or(|state| state.workspace == id) || self.workspace_at(id).is_none() {
            return;
        }
        self.settle_workspace(session);
        self.leave_workspace(session);
        self.enter_workspace(session, id, effects);
    }

    pub(super) fn change_workspaces(
        &mut self,
        session: SessionId,
        action: WorkspaceAction,
        effects: &mut Vec<Effect>,
    ) {
        self.settle_tabs(session);
        self.settle_workspace(session);
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let here = state.workspace;
        let shown = state.window.buffer;
        let Some(at) = self.workspace_at(here) else {
            return;
        };
        let count = self.workspaces.len();
        let refused = match action {
            WorkspaceAction::RestoreSession => self.restore_session(session, effects),
            WorkspaceAction::ForgetSession => {
                let kept = !std::mem::take(&mut self.previous_session).is_empty();
                let said = if kept {
                    "Forgot the last session"
                } else {
                    "No earlier session to forget"
                };
                Some(said.to_owned())
            }
            WorkspaceAction::SaveSession => {
                // What is kept now is the session, which the earlier one gives way to.
                self.previous_session.clear();
                effects.push(Effect::KeepWorkspaces);
                None
            }
            WorkspaceAction::New { name, directory } => {
                let directory = directory.map(PathBuf::from);
                match self.add_workspace(at + 1, name.as_deref(), directory) {
                    None => Some("There are too many workspaces".to_owned()),
                    Some(new) => {
                        self.leave_workspace(session);
                        // It begins with what the window shows, and nothing else.
                        let state = self.sessions.get(&session);
                        let pane = state.and_then(|state| self.pane(&state.window));
                        if let (Some(mut pane), Some(at)) = (pane, self.workspace_at(new)) {
                            pane.tabs = vec![pane.buffer.clone()];
                            self.workspaces[at].windows = Some(Windows {
                                layout: Layout::Window(WindowId(0)),
                                panes: vec![pane],
                                focused: 0,
                            });
                        }
                        self.enter_workspace(session, new, effects);
                        // Nobody has left it yet: whoever comes sees what is there.
                        if let Some(at) = self.workspace_at(new) {
                            self.workspaces[at].windows = None;
                        }
                        None
                    }
                }
            }
            WorkspaceAction::Switch(name) => match self.workspace_named(&name) {
                Some(id) => {
                    self.switch_workspace(session, id, effects);
                    None
                }
                None => Some(format!("There is no workspace {name}")),
            },
            WorkspaceAction::Step(by) => {
                let by = by.rem_euclid(count as isize) as usize;
                let to = self.workspaces[(at + by) % count].id;
                self.switch_workspace(session, to, effects);
                (count == 1).then(|| "This is the only workspace".to_owned())
            }
            WorkspaceAction::Close => {
                if count == 1 {
                    Some("This is the only workspace".to_owned())
                } else {
                    self.workspaces.remove(at);
                    let heir = self.workspaces[at.min(count - 2)].id;
                    if self.last_workspace == here {
                        self.last_workspace = heir;
                    }
                    let on: Vec<SessionId> = self
                        .sessions
                        .iter()
                        .filter(|(_, state)| state.workspace == here)
                        .map(|(&session, _)| session)
                        .collect();
                    for session in on {
                        self.enter_workspace(session, heir, effects);
                    }
                    None
                }
            }
            WorkspaceAction::Rename(name) => {
                if name.trim().is_empty() {
                    Some("A workspace needs a name".to_owned())
                } else {
                    let name = name.replace(|c: char| c.is_control(), " ");
                    self.workspaces[at].name = self.free_name(&name, Some(here));
                    None
                }
            }
            WorkspaceAction::Move(by) => {
                let to = at.saturating_add_signed(by).min(count - 1);
                let moved = self.workspaces.remove(at);
                self.workspaces.insert(to, moved);
                None
            }
            WorkspaceAction::Send(name) => self.send_buffer(session, at, shown, &name),
        };
        if let Some(text) = refused {
            effects.push(Effect::Message { session, text });
        }
    }

    /// Takes a session to the workspace a display rule shows a buffer in, which is
    /// made if there is none. Where nobody asked just now, the session stays and the
    /// buffer is only counted among that workspace's. Returns whether the buffer is
    /// to be shown now.
    pub(super) fn send_to_workspace(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        name: &str,
        background: bool,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let to = self
            .workspace_named(name)
            .or_else(|| self.add_workspace(self.workspaces.len(), Some(name), None));
        // With no room for another, it is shown where the session is.
        let Some(to) = to else {
            return true;
        };
        if self.workspace_of(session) == Some(to) {
            return true;
        }
        if !background {
            self.switch_workspace(session, to, effects);
            return true;
        }
        if let Some(at) = self.workspace_at(to) {
            let members = &self.workspaces[at].members;
            if !members.iter().any(|one| self.resolve(one) == Some(buffer)) {
                self.workspaces[at].members.push(Shown::Open(buffer));
            }
        }
        false
    }

    /// Moves a buffer a session's window shows from its workspace to another.
    fn send_buffer(
        &mut self,
        session: SessionId,
        from: usize,
        buffer: BufferId,
        name: &str,
    ) -> Option<String> {
        if buffer == self.scratch {
            return Some("The scratch buffer belongs everywhere".to_owned());
        }
        let here = self.workspaces[from].id;
        let to = self
            .workspace_named(name)
            .or_else(|| self.add_workspace(self.workspaces.len(), Some(name), None));
        let Some(to) = to else {
            return Some("There are too many workspaces".to_owned());
        };
        if to == here {
            return Some(format!("The buffer is in {name} already"));
        }
        let mut members = std::mem::take(&mut self.workspaces[from].members);
        members.retain(|shown| self.resolve(shown) != Some(buffer));
        self.workspaces[from].members = members;
        let at = self.workspace_at(to)?;
        self.workspaces[at].members.push(Shown::Open(buffer));
        if let Some(windows) = &mut self.workspaces[at].windows
            && let Some(pane) = windows.panes.get_mut(windows.focused)
        {
            pane.tabs.push(Shown::Open(buffer));
        }
        // Off every window of this one, each showing what it showed before, if
        // anything.
        let state = self.sessions.get(&session)?;
        let windows: Vec<WindowId> = state.windows().map(|window| window.id).collect();
        let scratch = self.scratch;
        for window in windows {
            self.in_window(session, window, |editor| {
                let Some(state) = editor.sessions.get(&session) else {
                    return;
                };
                if state.window.buffer == buffer {
                    let earlier = state.window.previous.iter().rev();
                    let mut earlier = earlier.filter(|&&id| id != buffer);
                    let next = earlier.next().copied().unwrap_or(scratch);
                    editor.show(session, next);
                }
                if let Some(state) = editor.sessions.get_mut(&session) {
                    state.window.tabs.retain(|&tab| tab != buffer);
                    state.window.previous.retain(|&earlier| earlier != buffer);
                }
            });
        }
        Some(format!("Moved the buffer to {name}"))
    }

    /// Whether workspaces are kept between runs, which they are unless the setting
    /// says not.
    fn keeps_workspaces(&self) -> bool {
        let setting = self.style.setting(SAVE_WORKSPACES_SETTING);
        !matches!(setting, Some(Setting::Bool(false)))
    }

    /// The workspaces as they are to be kept between runs, if they are to be: each as
    /// a session on it now has it, or else as it was last left. Nothing is changed.
    pub fn stored_workspaces(&self) -> Option<Vec<StoredWorkspace>> {
        if !self.keeps_workspaces() {
            return None;
        }
        let stored = self.workspaces_now();
        // A session not yet brought back is not written over by one with nothing in it.
        if !self.previous_session.is_empty() && !stored.iter().any(StoredWorkspace::has_files) {
            return None;
        }
        Some(stored)
    }

    /// Whether an earlier session is to be restored as the server starts, not asked
    /// for. An editor with no script runtime has no setting and restores.
    fn restores_at_start(&self) -> bool {
        match self.style.setting(SESSION_RESTORE_SETTING) {
            Some(Setting::Text(how)) => how == "always",
            _ => true,
        }
    }

    fn workspaces_now(&self) -> Vec<StoredWorkspace> {
        let file = |shown: &Shown| match shown {
            Shown::File(path) => Some(Shown::File(path.clone())),
            Shown::Open(id) => {
                let path = self.buffers.get(id)?.path.clone();
                path.map(Shown::File)
            }
        };
        let stored = self.workspaces.iter().map(|space| {
            // The session begun last, if several are on it.
            let mut sessions = self.sessions.iter().rev();
            let on = sessions.find(|(_, state)| state.workspace == space.id);
            let live = on.and_then(|(&session, _)| self.describe(session));
            let windows = live.or_else(|| space.windows.clone()).map(|mut windows| {
                for pane in &mut windows.panes {
                    // An empty path stands for a buffer there is no keeping.
                    pane.buffer = file(&pane.buffer).unwrap_or(Shown::File(PathBuf::new()));
                    pane.tabs = pane.tabs.iter().filter_map(file).collect();
                }
                windows
            });
            let mut files: Vec<PathBuf> = Vec::new();
            for shown in &space.members {
                if let Some(Shown::File(path)) = file(shown)
                    && !files.contains(&path)
                {
                    files.push(path);
                }
            }
            StoredWorkspace {
                name: space.name.clone(),
                directory: space.directory.clone(),
                files,
                windows,
                current: space.id == self.last_workspace,
            }
        });
        stored.collect()
    }

    /// Takes in the workspaces of an earlier run, before any session has begun, and
    /// asks for their files. Files that are gone are to have been left out.
    pub(super) fn restore_workspaces(
        &mut self,
        stored: Vec<StoredWorkspace>,
        effects: &mut Vec<Effect>,
    ) {
        if stored.is_empty() || !self.sessions.is_empty() || !self.keeps_workspaces() {
            return;
        }
        if !self.restores_at_start() {
            // Kept for the command, if it has a file to bring back.
            if stored.iter().any(StoredWorkspace::has_files) {
                self.previous_session = stored;
            }
            return;
        }
        self.workspaces.clear();
        let mut wanted: Vec<PathBuf> = Vec::new();
        for old in stored {
            let at = self.workspaces.len();
            let Some(id) = self.add_workspace(at, Some(&old.name), old.directory) else {
                break;
            };
            if old.current || at == 0 {
                self.last_workspace = id;
            }
            let windows = old.windows.filter(sound);
            let shown = windows.iter().flat_map(|windows| &windows.panes);
            let shown = shown.flat_map(|pane| std::iter::once(&pane.buffer).chain(&pane.tabs));
            let shown = shown.filter_map(|shown| match shown {
                Shown::File(path) => Some(path),
                Shown::Open(_) => None,
            });
            for path in old.files.iter().chain(shown) {
                if path.is_absolute() && !wanted.contains(path) {
                    wanted.push(path.clone());
                }
            }
            self.workspaces[at].members = old.files.into_iter().map(Shown::File).collect();
            self.workspaces[at].windows = windows;
        }
        self.read_wanted(wanted, effects);
    }

    /// Asks for the files that are not open.
    fn read_wanted(&mut self, wanted: Vec<PathBuf>, effects: &mut Vec<Effect>) {
        for path in wanted {
            if self.buffer_of(&path).is_some() || self.reads.values().any(|read| read.path == path)
            {
                continue;
            }
            self.next_request += 1;
            let request = RequestId(self.next_request);
            let read = Read {
                path: path.clone(),
                waiting: Vec::new(),
                outdated: Vec::new(),
            };
            self.reads.insert(request, read);
            self.restoring.push(request);
            effects.push(Effect::ReadFile { request, path });
        }
    }

    /// Brings back the session of an earlier run into the workspaces there are: one of
    /// a name that is there has its windows and files, the others are made. The
    /// session goes to the workspace that was current, with what its window showed
    /// before still in front.
    fn restore_session(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> Option<String> {
        if self.previous_session.is_empty() {
            return Some("There is no earlier session to restore".to_owned());
        }
        let stored = std::mem::take(&mut self.previous_session);
        let front = self.sessions.get(&session).map(|state| state.window.buffer);
        let front = front.filter(|id| self.buffers.get(id).is_some_and(|open| open.path.is_some()));
        self.leave_workspace(session);
        let mut wanted: Vec<PathBuf> = Vec::new();
        let (mut current, mut first) = (None, None);
        for old in stored {
            let found = self.workspace_named(&old.name);
            let Some(id) = found.or_else(|| {
                let at = self.workspaces.len();
                self.add_workspace(at, Some(&old.name), old.directory.clone())
            }) else {
                break;
            };
            first = first.or(Some(id));
            if old.current {
                current = Some(id);
            }
            let Some(at) = self.workspace_at(id) else {
                continue;
            };
            let windows = old.windows.filter(sound);
            let shown = windows.iter().flat_map(|windows| &windows.panes);
            let shown = shown.flat_map(|pane| std::iter::once(&pane.buffer).chain(&pane.tabs));
            let shown = shown.filter_map(|shown| match shown {
                Shown::File(path) => Some(path),
                Shown::Open(_) => None,
            });
            for path in old.files.iter().chain(shown) {
                if path.is_absolute() && !wanted.contains(path) {
                    wanted.push(path.clone());
                }
            }
            for path in old.files {
                let member = Shown::File(path);
                let there = self.workspaces[at]
                    .members
                    .iter()
                    .any(|one| self.resolve(one) == self.resolve(&member));
                if !there {
                    self.workspaces[at].members.push(member);
                }
            }
            if windows.is_some() {
                self.workspaces[at].windows = windows;
            }
        }
        self.read_wanted(wanted, effects);
        let Some(target) = current.or(first) else {
            return Some("The earlier session had nothing to restore".to_owned());
        };
        self.enter_workspace(session, target, effects);
        // What was being looked at stays in front, in the window with the focus.
        if let Some(front) = front {
            let window = self.sessions.get(&session).map(|state| state.window.id);
            if let Some(window) = window {
                self.in_window(session, window, |editor| editor.put(session, front));
            }
        }
        Some("Restored the last session".to_owned())
    }
}
