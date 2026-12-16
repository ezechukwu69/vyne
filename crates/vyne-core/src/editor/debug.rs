//! Debug sessions over the Debug Adapter Protocol: which there are, the project each
//! belongs to and which one each project has in focus, where their answers and events
//! go, and the breakpoints, which follow edits. The server talks to the adapters; see
//! `docs/m16-debugging-plan.md`.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{Editor, Effect, SessionId};
use crate::BufferId;
use crate::ansi::Printed;
use crate::change::Assoc;
use crate::decorate::{Decoration, Kind};
use crate::modes::DEBUG_EVENT_HOOK;

/// The owner of the marks breakpoints are drawn with.
const OWNER: &str = "debug";
/// The most breakpoints one file holds.
const MOST: usize = 1_000;

/// How an adapter is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Run this command, and talk to it on its standard input and output.
    Launch {
        command: Vec<String>,
        directory: PathBuf,
    },
    /// Connect to an adapter already listening here.
    Connect { host: String, port: u16 },
}

/// A place to stop, with what is to be true there first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Breakpoint {
    /// From zero.
    pub line: usize,
    /// An expression that must hold, or empty.
    pub condition: String,
    /// How many hits to pass first, as the adapter reads it, or empty.
    pub hits: String,
    /// A message to log instead of stopping, or empty.
    pub log: String,
}

/// What the server is to do with adapters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugJob {
    /// Reach an adapter, initialize it, send it `request` (`launch` or `attach`) with
    /// these arguments in JSON, and once it is initialized, these breakpoints and
    /// exception filters. What comes of it is [`crate::Event::Debug`].
    Start {
        debug: u64,
        adapter: String,
        reach: Reach,
        request: String,
        arguments: String,
        breakpoints: Vec<(PathBuf, Vec<Breakpoint>)>,
        exceptions: Vec<String>,
    },
    /// Send any request, its arguments in JSON; its answer names `token`.
    Request {
        debug: u64,
        token: u64,
        command: String,
        arguments: String,
    },
    /// The breakpoints of a file are now these.
    Breakpoints {
        debug: u64,
        path: PathBuf,
        breakpoints: Vec<Breakpoint>,
    },
    /// The exceptions to stop at are now these.
    Exceptions { debug: u64, filters: Vec<String> },
    /// Disconnect, ending what was launched, and end the adapter.
    Stop { debug: u64 },
}

/// What an adapter said, or what became of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugHeard {
    /// The answer to a request; `body` is its body in JSON, or the error's message.
    Answer {
        token: u64,
        command: String,
        success: bool,
        body: String,
    },
    /// An event other than output, with the thread and reason its body names.
    Event {
        name: String,
        body: String,
        thread: Option<i64>,
        reason: String,
    },
    /// What the program or the adapter printed.
    Output { category: String, text: String },
    /// It has ended, or could not be reached.
    Ended { why: String },
}

/// One debug session, as scripts are told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugSession {
    pub id: u64,
    pub name: String,
    pub adapter: String,
    /// The root of the project it belongs to.
    pub project: PathBuf,
    /// `starting`, `running` or `stopped`.
    pub state: &'static str,
    /// The thread it stopped in, if it says.
    pub thread: Option<i64>,
    /// Why it stopped.
    pub reason: String,
    /// The buffer its output goes to.
    pub output: String,
}

/// The debug sessions and breakpoints, as scripts read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugView {
    pub sessions: Vec<DebugSession>,
    /// The session each project has in focus.
    pub focused: BTreeMap<PathBuf, u64>,
    /// By file.
    pub breakpoints: BTreeMap<PathBuf, Vec<Breakpoint>>,
    /// The exception filters to stop at, by project.
    pub exceptions: BTreeMap<PathBuf, Vec<String>>,
}

impl DebugView {
    fn session(&mut self, id: u64) -> Option<&mut DebugSession> {
        self.sessions.iter_mut().find(|one| one.id == id)
    }

    /// The breakpoints of the files under a project.
    fn under(&self, project: &Path) -> Vec<(PathBuf, Vec<Breakpoint>)> {
        let all = self.breakpoints.iter();
        let mine = all.filter(|(path, _)| path.starts_with(project));
        mine.map(|(path, points)| (path.clone(), points.clone()))
            .collect()
    }
}

/// What a script asks of debugging.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugAction {
    Start {
        debug: u64,
        name: String,
        adapter: String,
        reach: Reach,
        project: PathBuf,
        request: String,
        arguments: String,
    },
    Request {
        debug: u64,
        token: u64,
        command: String,
        arguments: String,
        /// The command told the answer, or none if empty.
        then: String,
    },
    Stop {
        debug: u64,
    },
    Focus {
        debug: u64,
    },
    /// The breakpoints of a file are now these.
    Breakpoints {
        path: PathBuf,
        breakpoints: Vec<Breakpoint>,
    },
    Exceptions {
        project: PathBuf,
        filters: Vec<String>,
    },
}

#[derive(Debug, Default)]
pub(super) struct Debugger {
    pub(super) view: Arc<DebugView>,
    /// The client session each debug session answers to.
    owners: BTreeMap<u64, SessionId>,
    /// The requests waiting for answers: the debug session, who asked, and the
    /// command to tell.
    waiting: BTreeMap<u64, (u64, SessionId, String)>,
    /// Commands to run with what they are told, once their session is free.
    told: VecDeque<(SessionId, String, Vec<String>)>,
    /// Where the breakpoints of open buffers are, in bytes, in the order of theirs.
    anchors: BTreeMap<BufferId, Vec<usize>>,
}

impl Editor {
    pub(super) fn debug_action(
        &mut self,
        session: SessionId,
        action: DebugAction,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        match action {
            DebugAction::Start {
                debug,
                name,
                adapter,
                reach,
                project,
                request,
                arguments,
            } => {
                let output = format!("*debug {name}*");
                if !self.buffers.values().any(|open| open.name == output) {
                    self.add_log(&output);
                }
                // A session starts followed, whatever was turned off for the one before
                // it of its name.
                let console = format!("*debug console {name}*");
                let printed = self.buffers.values_mut();
                for open in printed.filter(|open| open.name == output || open.name == console) {
                    open.following = Some(true);
                    open.set_segment("follow", &[]);
                }
                let view = Arc::make_mut(&mut self.debugger.view);
                view.sessions.push(DebugSession {
                    id: debug,
                    name,
                    adapter: adapter.clone(),
                    project: project.clone(),
                    state: "starting",
                    thread: None,
                    reason: String::new(),
                    output,
                });
                view.focused.insert(project.clone(), debug);
                let breakpoints = view.under(&project);
                let exceptions = view.exceptions.get(&project).cloned().unwrap_or_default();
                self.debugger.owners.insert(debug, session);
                effects.push(Effect::Debug(DebugJob::Start {
                    debug,
                    adapter,
                    reach,
                    request,
                    arguments,
                    breakpoints,
                    exceptions,
                }));
            }
            DebugAction::Request {
                debug,
                token,
                command,
                arguments,
                then,
            } => {
                self.debug_session(debug)?;
                // Its events follow whoever last acted on it.
                self.debugger.owners.insert(debug, session);
                if !then.is_empty() {
                    self.debugger.waiting.insert(token, (debug, session, then));
                }
                effects.push(Effect::Debug(DebugJob::Request {
                    debug,
                    token,
                    command,
                    arguments,
                }));
            }
            DebugAction::Stop { debug } => {
                self.debug_session(debug)?;
                self.debugger.owners.insert(debug, session);
                effects.push(Effect::Debug(DebugJob::Stop { debug }));
            }
            DebugAction::Focus { debug } => {
                let project = self.debug_session(debug)?.project.clone();
                let view = Arc::make_mut(&mut self.debugger.view);
                view.focused.insert(project, debug);
                self.debugger.owners.insert(debug, session);
            }
            DebugAction::Breakpoints {
                path,
                mut breakpoints,
            } => {
                breakpoints.sort_by_key(|one| one.line);
                breakpoints.dedup_by_key(|one| one.line);
                breakpoints.truncate(MOST);
                let view = Arc::make_mut(&mut self.debugger.view);
                match breakpoints.is_empty() {
                    true => view.breakpoints.remove(&path),
                    false => view.breakpoints.insert(path.clone(), breakpoints.clone()),
                };
                // They are anchored again from their lines, as the text is now.
                let mine = self.buffers.iter();
                let open = mine.filter(|(_, open)| open.path.as_deref() == Some(&path));
                let ids: Vec<BufferId> = open.map(|(&id, _)| id).collect();
                for id in ids {
                    self.debugger.anchors.remove(&id);
                    self.draw_breakpoints(id);
                }
                self.send_breakpoints(&path, effects);
            }
            DebugAction::Exceptions { project, filters } => {
                let view = Arc::make_mut(&mut self.debugger.view);
                view.exceptions.insert(project.clone(), filters.clone());
                for one in &self.debugger.view.sessions {
                    if one.project == project {
                        let (debug, filters) = (one.id, filters.clone());
                        effects.push(Effect::Debug(DebugJob::Exceptions { debug, filters }));
                    }
                }
            }
        }
        Ok(())
    }

    fn debug_session(&self, debug: u64) -> Result<&DebugSession, String> {
        let mut all = self.debugger.view.sessions.iter();
        all.find(|one| one.id == debug)
            .ok_or_else(|| format!("No debug session {debug}"))
    }

    /// Sends a file's breakpoints to the sessions of the projects it is in.
    fn send_breakpoints(&self, path: &Path, effects: &mut Vec<Effect>) {
        let view = &self.debugger.view;
        let breakpoints = view.breakpoints.get(path).cloned().unwrap_or_default();
        for one in &view.sessions {
            if path.starts_with(&one.project) {
                effects.push(Effect::Debug(DebugJob::Breakpoints {
                    debug: one.id,
                    path: path.to_owned(),
                    breakpoints: breakpoints.clone(),
                }));
            }
        }
    }

    /// Takes what an adapter said.
    pub(super) fn debug_heard(&mut self, debug: u64, heard: DebugHeard, effects: &mut Vec<Effect>) {
        let Some(one) = Arc::make_mut(&mut self.debugger.view).session(debug) else {
            return;
        };
        match heard {
            DebugHeard::Answer {
                token,
                command,
                success,
                body,
            } => {
                let Some((_, session, then)) = self.debugger.waiting.remove(&token) else {
                    return;
                };
                let data = vec![
                    debug.to_string(),
                    command,
                    success.to_string(),
                    body,
                    token.to_string(),
                ];
                self.debugger.told.push_back((session, then, data));
            }
            DebugHeard::Event {
                name,
                body,
                thread,
                reason,
            } => {
                match name.as_str() {
                    "stopped" => {
                        one.state = "stopped";
                        one.thread = thread;
                        one.reason = reason;
                    }
                    "continued" | "initialized" => {
                        one.state = "running";
                        one.reason.clear();
                    }
                    _ => {}
                }
                self.debug_hook(debug, vec![debug.to_string(), name, body]);
            }
            DebugHeard::Output { category, text } => {
                let output = one.output.clone();
                // Telemetry is the adapter's own business.
                if category == "telemetry" {
                    return;
                }
                let found = self.buffers.iter().find(|(_, open)| open.name == output);
                if let Some((&buffer, _)) = found {
                    let faces = match category.as_str() {
                        "stderr" => vec![(0..text.len(), "error")],
                        "console" | "important" => vec![(0..text.len(), "comment")],
                        _ => Vec::new(),
                    };
                    let printed = Printed {
                        text,
                        faces,
                        rewind: false,
                    };
                    self.write_output(buffer, printed, effects);
                }
            }
            DebugHeard::Ended { why } => {
                let project = one.project.clone();
                let view = Arc::make_mut(&mut self.debugger.view);
                view.sessions.retain(|one| one.id != debug);
                if view.focused.get(&project) == Some(&debug) {
                    let next = view.sessions.iter().find(|one| one.project == project);
                    match next.map(|one| one.id) {
                        Some(next) => view.focused.insert(project, next),
                        None => view.focused.remove(&project),
                    };
                }
                let answered = |&(of, _, _): &(u64, SessionId, String)| of != debug;
                self.debugger.waiting.retain(|_, waiting| answered(waiting));
                self.debug_hook(debug, vec![debug.to_string(), "ended".to_owned(), why]);
                self.debugger.owners.remove(&debug);
            }
        }
    }

    /// Owes `debug-event-hook` to the session the debug session answers to, or to
    /// another that is open if that one has gone, which then owns it.
    fn debug_hook(&mut self, debug: u64, data: Vec<String>) {
        if !self.modes.is_hooked(DEBUG_EVENT_HOOK) {
            return;
        }
        let owner = self.debugger.owners.get(&debug).copied();
        let alive = owner.filter(|owner| self.sessions.contains_key(owner));
        let Some(session) = alive.or_else(|| self.sessions.keys().next().copied()) else {
            return;
        };
        self.debugger.owners.insert(debug, session);
        let hook = DEBUG_EVENT_HOOK.to_owned();
        self.debugger
            .told
            .push_back((session, String::new(), vec![hook]));
        let last = self.debugger.told.back_mut().expect("just pushed");
        last.2.extend(data);
    }

    /// Runs what debugging owes a session, once it is free: an answer's command, or
    /// `debug-event-hook`.
    pub(super) fn settle_debug(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let free = self
            .sessions
            .get(&session)
            .is_some_and(|state| state.free());
        if !free {
            return;
        }
        let mine = self
            .debugger
            .told
            .iter()
            .position(|(to, ..)| *to == session);
        let Some((_, command, mut data)) = mine.and_then(|at| self.debugger.told.remove(at)) else {
            return;
        };
        if command.is_empty() {
            let name = data.remove(0);
            if let Some(state) = self.sessions.get_mut(&session) {
                state.later.push(crate::modes::DueHook { name, data });
                // An adapter set this off, not another hook.
                state.hook_runs = 0;
            }
            return;
        }
        self.tell(session, &command, None, &data, effects);
    }

    /// Has breakpoints follow the edits of this round, and anchors those of buffers
    /// that have none yet.
    pub(super) fn follow_breakpoints(&mut self, effects: &[Effect]) {
        if self.debugger.view.breakpoints.is_empty() {
            return;
        }
        let mut moved = Vec::new();
        for effect in effects {
            match effect {
                Effect::Changed { buffer, applied } => {
                    if let Some(anchors) = self.debugger.anchors.get_mut(buffer) {
                        for anchor in anchors.iter_mut() {
                            *anchor = applied.changes.map_offset(*anchor, Assoc::After);
                        }
                        moved.push(*buffer);
                    }
                }
                Effect::Closed { buffer } => {
                    self.debugger.anchors.remove(buffer);
                }
                _ => {}
            }
        }
        for buffer in moved {
            self.breakpoints_from_anchors(buffer);
        }
        let unanchored: Vec<BufferId> = self
            .buffers
            .iter()
            .filter(|(id, open)| {
                let known = open.path.as_ref();
                let marked =
                    known.is_some_and(|path| self.debugger.view.breakpoints.contains_key(path));
                marked && !self.debugger.anchors.contains_key(id)
            })
            .map(|(&id, _)| id)
            .collect();
        for buffer in unanchored {
            self.anchor_breakpoints(buffer);
        }
    }

    fn anchor_breakpoints(&mut self, buffer: BufferId) {
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let Some(path) = open.path.as_ref() else {
            return;
        };
        let text = open.buffer.text();
        let points = self.debugger.view.breakpoints.get(path);
        let lines = points.into_iter().flatten().map(|one| one.line);
        let last = text.line_count().saturating_sub(1);
        let anchors = lines
            .map(|line| text.line_range(line.min(last)).start)
            .collect();
        self.debugger.anchors.insert(buffer, anchors);
        self.draw_breakpoints(buffer);
    }

    fn breakpoints_from_anchors(&mut self, buffer: BufferId) {
        let (Some(open), Some(anchors)) = (
            self.buffers.get(&buffer),
            self.debugger.anchors.get(&buffer),
        ) else {
            return;
        };
        let Some(path) = open.path.clone() else {
            return;
        };
        let text = open.buffer.text();
        let lines: Vec<usize> = anchors
            .iter()
            .map(|&at| text.line_of(at.min(text.len())))
            .collect();
        let view = Arc::make_mut(&mut self.debugger.view);
        if let Some(points) = view.breakpoints.get_mut(&path) {
            for (point, line) in points.iter_mut().zip(lines) {
                point.line = line;
            }
            // Two that came to one line are one.
            points.dedup_by_key(|one| one.line);
        }
        if anchors.len() != view.breakpoints.get(&path).map_or(0, Vec::len) {
            self.debugger.anchors.remove(&buffer);
            self.anchor_breakpoints(buffer);
            return;
        }
        self.draw_breakpoints(buffer);
    }

    /// Draws a buffer's breakpoints in its gutter.
    fn draw_breakpoints(&mut self, buffer: BufferId) {
        self.decorations.remove(buffer, OWNER, None);
        let Some(path) = self
            .buffers
            .get(&buffer)
            .and_then(|open| open.path.as_ref())
        else {
            return;
        };
        let points = self
            .debugger
            .view
            .breakpoints
            .get(path)
            .cloned()
            .unwrap_or_default();
        for point in points {
            let (text, face) = match () {
                () if !point.log.is_empty() => ("◆", "warning"),
                () if !point.condition.is_empty() || !point.hits.is_empty() => ("◐", "error"),
                () => ("●", "error"),
            };
            let decoration = Decoration {
                owner: OWNER.to_owned(),
                key: "breakpoint".to_owned(),
                line: point.line,
                kind: Kind::Gutter,
                text: text.to_owned(),
                face: face.to_owned(),
                command: String::new(),
                anchor: 0,
            };
            let _ = self.decorations.add(buffer, decoration);
        }
    }

    /// Sends the breakpoints of a file that was saved to the sessions of its project,
    /// since where they are may have changed.
    pub(super) fn debug_saved(&self, path: &Path, effects: &mut Vec<Effect>) {
        if self.debugger.view.breakpoints.contains_key(path) {
            self.send_breakpoints(path, effects);
        }
    }

    /// The debug sessions and breakpoints, for a script.
    pub(super) fn debug_view(&self) -> Arc<DebugView> {
        Arc::clone(&self.debugger.view)
    }
}
