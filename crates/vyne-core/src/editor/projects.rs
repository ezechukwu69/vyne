//! Project search and replace, as scripts ask for them. The editor keeps each search's
//! matches; a script is told of them as they come, by the command it names, and picks
//! which to replace. A replacement is planned first, so that it can be shown, then
//! made as changes to buffers, which stay unsaved. Lines that no longer read as they
//! did when they were found are left alone and reported. Everything a script asked
//! for one search is undone as one step. See `docs/features/project-search.md`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::diff;
use crate::history::Reach as UndoReach;
use crate::project_search::{
    Grammars, Hit, LineEdit, ProjectAction, ProjectJob, ProjectQuery, ProjectReport,
    plan_replacement,
};
use crate::scan::Matcher;

/// The command that changes buffers for a replacement, which undoing looks for.
const REPLACE_COMMAND: &str = "project-replace";

/// How many states of a text a script is told of.
const LISTED_STATES: usize = 1000;

/// A search, from its start until a script is done with it.
pub(super) struct Run {
    session: SessionId,
    /// The command that is told of what comes.
    then: String,
    cancel: Arc<AtomicBool>,
    /// None for a number kept by a script, which has no search to plan from.
    matcher: Option<Matcher>,
    hits: Vec<Hit>,
    /// What a replacement would do, once planned.
    plan: Option<Vec<LineEdit>>,
    /// The buffers a replacement has changed, so that it can be undone together.
    changed: Vec<BufferId>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A plan being made, for which files are being read.
pub(super) struct Applying {
    id: u64,
    session: SessionId,
    then: String,
    edits: Vec<LineEdit>,
    unread: BTreeMap<RequestId, PathBuf>,
    /// The files that could not be read.
    unreadable: BTreeSet<PathBuf>,
}

/// A line that was not changed, and why.
struct Skipped {
    path: PathBuf,
    line: usize,
    why: &'static str,
}

impl Editor {
    /// Does what a script asked about project search.
    pub(super) fn project_actions(
        &mut self,
        session: SessionId,
        actions: Vec<ProjectAction>,
        effects: &mut Vec<Effect>,
    ) {
        for action in actions {
            match action {
                ProjectAction::Search {
                    id,
                    root,
                    query,
                    then,
                } => self.start_project_search(session, id, root, query, then, effects),
                ProjectAction::Plan {
                    id,
                    which,
                    template,
                    then,
                } => self.plan_replace(session, id, which, &template, then, effects),
                ProjectAction::Apply { id, then } => self.apply_replace(session, id, then, effects),
                ProjectAction::Discard { id } => {
                    if let Some(run) = self.projects.get_mut(&id) {
                        run.plan = None;
                    }
                }
                ProjectAction::Undo { id, then } => self.undo_replace(session, id, then, effects),
                ProjectAction::End { id } => {
                    self.projects.remove(&id);
                }
                ProjectAction::Reserve { id } => {
                    let run = Run {
                        session,
                        then: String::new(),
                        cancel: Arc::new(AtomicBool::new(false)),
                        matcher: None,
                        hits: Vec::new(),
                        plan: None,
                        changed: Vec::new(),
                    };
                    self.projects.insert(id, run);
                }
                ProjectAction::Lines { id, edits, then } => {
                    match self.projects.get_mut(&id) {
                        Some(run) => run.plan = Some(edits),
                        None => {
                            let text = "There is no such search".to_owned();
                            effects.push(Effect::Message { session, text });
                            continue;
                        }
                    }
                    self.apply_replace(session, id, then, effects);
                }
                ProjectAction::AgentWrite {
                    agent,
                    group,
                    path,
                    text,
                    then,
                } => self.agent_write(session, (agent, group), path, &text, &then, effects),
                ProjectAction::Reformat {
                    buffer,
                    version,
                    text,
                    save,
                    then,
                } => self.reformat(session, buffer, version, &text, save, &then, effects),
                ProjectAction::Linted {
                    buffer,
                    version,
                    source,
                    found,
                } => self.linted(buffer, version, source, found),
                ProjectAction::Diagnostics { then } => {
                    self.list_diagnostics(session, &then, effects);
                }
                ProjectAction::UndoStates { buffer, then } => {
                    let Some(data) = self.undo_states(session, buffer) else {
                        continue;
                    };
                    self.tell_project(session, &then, data, effects);
                }
                ProjectAction::UndoText {
                    buffer,
                    state,
                    then,
                } => {
                    let Some(data) = self.undo_text(session, buffer, state) else {
                        continue;
                    };
                    self.tell_project(session, &then, data, effects);
                }
                ProjectAction::AgentUndo { agent, group, then } => {
                    self.agent_undo(session, (agent, group), then, effects);
                }
            }
        }
    }

    fn undo_states(&self, session: SessionId, buffer: BufferId) -> Option<Vec<String>> {
        let author = Author::User(self.sessions.get(&session)?.user);
        let states = self.buffers.get(&buffer)?.buffer.undo_states(&author);
        let mut data = vec!["undo-states".to_owned(), buffer.0.to_string()];
        // shortcut: the newest of them, until the list reads them as it is scrolled.
        for state in states.into_iter().rev().take(LISTED_STATES) {
            data.extend([
                state.id.to_string(),
                state.time.map_or_else(String::new, |time| time.to_string()),
                match state.reach {
                    UndoReach::Undo(0) => "now".to_owned(),
                    UndoReach::Undo(times) => format!("undo {times}"),
                    UndoReach::Redo(times) => format!("redo {times}"),
                    UndoReach::Branch => String::new(),
                },
                if state.saved { "1" } else { "" }.to_owned(),
                state.inserted,
                state.removed,
            ]);
        }
        Some(data)
    }

    fn undo_text(&self, session: SessionId, buffer: BufferId, state: u64) -> Option<Vec<String>> {
        let author = Author::User(self.sessions.get(&session)?.user);
        let mut data = vec!["undo-text".to_owned(), state.to_string()];
        match self.buffers.get(&buffer)?.buffer.undo_texts(&author, state) {
            Ok(Some([before, after])) => {
                let (first, lines) = diff::about(&before.to_string(), &after.to_string());
                data.push((first + 1).to_string());
                data.extend(lines);
            }
            Ok(None) => return None,
            Err(ApplyError::Blocked { by }) => {
                data.extend(["blocked".to_owned(), crate::commands::name_of(&by)]);
            }
            Err(error) => data.extend(["blocked".to_owned(), error.to_string()]),
        }
        Some(data)
    }

    fn agent_undo(
        &mut self,
        session: SessionId,
        (agent, group): (String, u64),
        then: String,
        effects: &mut Vec<Effect>,
    ) {
        let author = Author::Agent(agent);
        let mut found = Vec::new();
        let mut blocked = None;
        for (&id, open) in &self.buffers {
            match open.buffer.undoable(&author, group) {
                Ok(0) => {}
                Ok(count) if !open.read_only => found.push((id, count)),
                _ => blocked = Some(open.name.clone()),
            }
        }
        let said =
            |what: &str, which: String| vec!["agent-undone".to_owned(), what.to_owned(), which];
        let data = match blocked {
            Some(name) => said("blocked", name),
            None => {
                for &(id, count) in &found {
                    for _ in 0..count {
                        let open = self.buffers.get_mut(&id);
                        let undone = open.map(|open| open.buffer.undo(&author, None));
                        if let Some(Ok(Some(applied))) = undone {
                            report(id, applied, effects);
                        }
                    }
                }
                said("done", found.len().to_string())
            }
        };
        self.tell_project(session, &then, data, effects);
    }

    /// Puts what an agent's accepted edit made into the open buffer of its file, as the
    /// agent's change, and says how that went.
    fn agent_write(
        &mut self,
        session: SessionId,
        (agent, group): (String, u64),
        path: PathBuf,
        text: &str,
        then: &str,
        effects: &mut Vec<Effect>,
    ) {
        let said = |what: &str, why: &str| {
            let path = path.to_string_lossy().into_owned();
            ["agent-wrote", &path, what, why]
                .map(str::to_owned)
                .to_vec()
        };
        let data = match self
            .buffer_of(&path)
            .and_then(|id| Some((id, self.buffers.get_mut(&id)?)))
        {
            None => said("not-open", "the file is not open"),
            Some((_, open)) if open.read_only => said("refused", "the buffer is read-only"),
            Some((buffer, open)) => {
                let now = open.buffer.text().to_string();
                match revert::difference(&now, text) {
                    None => said("done", "nothing to change"),
                    Some(change) => {
                        let origin = Origin::from(Author::Agent(agent)).via("agent-edit");
                        let changes =
                            ChangeSet::new(vec![change]).map_err(|_| ApplyError::ReadOnly);
                        let applied = changes.and_then(|changes| {
                            let mut transaction =
                                Transaction::new(open.buffer.version(), changes, origin);
                            transaction.group = Some(group);
                            open.buffer.apply(transaction)
                        });
                        match applied {
                            Ok(applied) => {
                                report(buffer, applied, effects);
                                said("done", "")
                            }
                            Err(error) => said("refused", &format!("{error:?}")),
                        }
                    }
                }
            }
        };
        self.tell_project(session, then, data, effects);
    }

    /// Tells a script, with the command it named, what came of a search or a plan.
    fn tell_project(
        &mut self,
        session: SessionId,
        then: &str,
        data: Vec<String>,
        effects: &mut Vec<Effect>,
    ) {
        self.run(session, then, Asked::About(&data), effects);
    }

    fn start_project_search(
        &mut self,
        session: SessionId,
        id: u64,
        root: PathBuf,
        query: ProjectQuery,
        then: String,
        effects: &mut Vec<Effect>,
    ) {
        // A search of the same number is replaced, and stops.
        self.projects.remove(&id);
        let matcher = match query.matcher() {
            Ok(matcher) => matcher,
            Err(why) => {
                let data = ["done", &id.to_string(), "0", "false", &why];
                let data = data.map(str::to_owned).to_vec();
                return self.tell_project(session, &then, data, effects);
            }
        };
        let mut unsaved = BTreeMap::new();
        for open in self.buffers.values() {
            if let Some(path) = open.path.as_ref().filter(|_| open.buffer.is_modified()) {
                unsaved.insert(path.clone(), open.buffer.text().clone());
            }
        }
        let fallback = match self.style.setting(GRAMMAR_SETTING) {
            Some(Setting::Text(name)) => Some(name.clone()),
            _ => None,
        };
        let grammars = Grammars {
            locals: self.locals.clone(),
            modes: self.modes.clone(),
            fallback,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let job = ProjectJob {
            id,
            root,
            query,
            matcher: matcher.clone(),
            unsaved,
            grammars,
            cancel: cancel.clone(),
        };
        let run = Run {
            session,
            then,
            cancel,
            matcher: Some(matcher),
            hits: Vec::new(),
            plan: None,
            changed: Vec::new(),
        };
        self.projects.insert(id, run);
        effects.push(Effect::ProjectSearch(Box::new(job)));
    }

    /// Takes in what a running search came to, and tells the script.
    pub(super) fn project_found(
        &mut self,
        id: u64,
        report: ProjectReport,
        effects: &mut Vec<Effect>,
    ) {
        let Some(run) = self.projects.get_mut(&id) else {
            return;
        };
        let (session, then) = (run.session, run.then.clone());
        let name = id.to_string();
        let data = match report {
            ProjectReport::Hits(hits) => {
                // The place of the first of these among all there are, then six
                // strings for each: where it is, its text and its context.
                let mut data = vec!["hits".to_owned(), name, run.hits.len().to_string()];
                for hit in &hits {
                    let context: Vec<String> = hit
                        .context
                        .iter()
                        .map(|(row, text)| format!("{}\t{text}", row + 1))
                        .collect();
                    data.extend([
                        hit.relative.clone(),
                        (hit.line + 1).to_string(),
                        hit.columns.start.to_string(),
                        hit.columns.end.to_string(),
                        hit.text.clone(),
                        context.join("\n"),
                    ]);
                }
                run.hits.extend(hits);
                data
            }
            ProjectReport::Done {
                searched,
                more,
                error,
            } => vec![
                "done".to_owned(),
                name,
                searched.to_string(),
                more.to_string(),
                error.unwrap_or_default(),
            ],
        };
        self.tell_project(session, &then, data, effects);
    }

    fn plan_replace(
        &mut self,
        session: SessionId,
        id: u64,
        which: Option<Vec<usize>>,
        template: &str,
        then: String,
        effects: &mut Vec<Effect>,
    ) {
        let Some(run) = self.projects.get_mut(&id) else {
            let text = "There is no such search".to_owned();
            return effects.push(Effect::Message { session, text });
        };
        let chosen: Vec<&Hit> = match &which {
            Some(which) => which.iter().filter_map(|&at| run.hits.get(at)).collect(),
            None => run.hits.iter().collect(),
        };
        let Some(matcher) = &run.matcher else {
            let text = "Replacing is for searches; edit the lines instead".to_owned();
            return effects.push(Effect::Message { session, text });
        };
        let edits = plan_replacement(&chosen, matcher, template);
        let mut data = vec!["plan".to_owned(), id.to_string(), edits.len().to_string()];
        for edit in &edits {
            let path = edit.path.to_string_lossy().into_owned();
            let line = (edit.line + 1).to_string();
            data.extend([path, line, edit.expected.clone(), edit.new.clone()]);
        }
        run.plan = Some(edits);
        self.tell_project(session, &then, data, effects);
    }

    fn apply_replace(
        &mut self,
        session: SessionId,
        id: u64,
        then: String,
        effects: &mut Vec<Effect>,
    ) {
        let plan = self.projects.get_mut(&id).and_then(|run| run.plan.take());
        let Some(edits) = plan else {
            let text = "There is no replacement planned".to_owned();
            return effects.push(Effect::Message { session, text });
        };
        let mut applying = Applying {
            id,
            session,
            then,
            edits,
            unread: BTreeMap::new(),
            unreadable: BTreeSet::new(),
        };
        let mut asked = BTreeSet::new();
        for edit in &applying.edits {
            if self.buffer_of(&edit.path).is_none() && asked.insert(edit.path.clone()) {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                let path = edit.path.clone();
                effects.push(Effect::ReadFile { request, path });
                applying.unread.insert(request, edit.path.clone());
            }
        }
        match applying.unread.is_empty() {
            true => self.make_replacement(applying, effects),
            false => self.applying.push(applying),
        }
    }

    /// Takes in a file read for a replacement, and gives back what was read for
    /// anything else.
    pub(super) fn read_for_replacement(
        &mut self,
        request: RequestId,
        result: Result<Loaded, String>,
        effects: &mut Vec<Effect>,
    ) -> Option<Result<Loaded, String>> {
        let all = self.applying.iter();
        let Some(which) = all
            .into_iter()
            .position(|one| one.unread.contains_key(&request))
        else {
            return Some(result);
        };
        let path = self.applying[which].unread.remove(&request)?;
        match result {
            // Another read of it may have made the buffer meanwhile.
            Ok(loaded) if self.buffer_of(&loaded.path).is_some() => {
                self.rename_edits(which, &path, &loaded.path);
            }
            Ok(loaded) if loaded.file.is_some() => {
                self.rename_edits(which, &path, &loaded.path);
                let (_, found) = self.add_loaded(loaded, effects);
                self.file_arrived(&path);
                let session = self.applying[which].session;
                for text in found {
                    effects.push(Effect::Message { session, text });
                }
            }
            Ok(_) | Err(_) => {
                self.applying[which].unreadable.insert(path);
            }
        }
        if self.applying[which].unread.is_empty() {
            let applying = self.applying.remove(which);
            self.make_replacement(applying, effects);
        }
        None
    }

    /// Has the edits of a plan name a file as it was found to be called.
    fn rename_edits(&mut self, which: usize, from: &Path, to: &Path) {
        for edit in &mut self.applying[which].edits {
            if edit.path == from {
                edit.path = to.to_owned();
            }
        }
    }

    /// Gives up on the file a replacement waits for, which is a directory.
    pub(super) fn replacement_found_directory(&mut self, request: RequestId, path: &Path) -> bool {
        let all = self.applying.iter();
        let Some(which) = all
            .into_iter()
            .position(|one| one.unread.contains_key(&request))
        else {
            return false;
        };
        self.applying[which].unread.remove(&request);
        self.applying[which].unreadable.insert(path.to_owned());
        true
    }

    /// Gives up on what a session that is ending waits for.
    pub(super) fn end_replacements(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        for applying in self.applying.iter().filter(|one| one.session == session) {
            for &request in applying.unread.keys() {
                effects.push(Effect::CancelRead { request });
            }
        }
        self.applying.retain(|one| one.session != session);
        self.projects.retain(|_, run| run.session != session);
    }

    /// Changes the lines that still read as they did, and says what was left.
    fn make_replacement(&mut self, applying: Applying, effects: &mut Vec<Effect>) {
        let Applying {
            id,
            session,
            then,
            edits,
            unreadable,
            ..
        } = applying;
        let Some(user) = self.sessions.get(&session).map(|state| state.user) else {
            return;
        };
        let mut skipped: Vec<Skipped> = Vec::new();
        let mut by_file: BTreeMap<PathBuf, Vec<LineEdit>> = BTreeMap::new();
        for edit in edits {
            by_file.entry(edit.path.clone()).or_default().push(edit);
        }
        let (mut changed_lines, mut buffers) = (0, Vec::new());
        for (path, mut lines) in by_file {
            let skip = |skipped: &mut Vec<Skipped>, lines: &[LineEdit], why| {
                let left = lines.iter().map(|edit| Skipped {
                    path: path.clone(),
                    line: edit.line,
                    why,
                });
                skipped.extend(left);
            };
            let found = self.buffer_of(&path);
            let Some((buffer, open)) = found.and_then(|id| Some((id, self.buffers.get_mut(&id)?)))
            else {
                let why = if unreadable.contains(&path) {
                    "the file could not be read"
                } else {
                    "the file is no longer open"
                };
                skip(&mut skipped, &lines, why);
                continue;
            };
            if open.read_only {
                skip(&mut skipped, &lines, "the buffer is read-only");
                continue;
            }
            lines.sort_by_key(|edit| edit.line);
            let text = open.buffer.text();
            let mut made = Vec::new();
            for edit in &lines {
                let now = (edit.line < text.line_count())
                    .then(|| text.slice(text.line_range(edit.line)))
                    .flatten();
                // What is compared is what the buffer holds, unsaved changes included.
                if now.as_deref() != Some(edit.expected.as_str()) {
                    skip(
                        &mut skipped,
                        std::slice::from_ref(edit),
                        "it has changed since the search",
                    );
                    continue;
                }
                let start = text.line_range(edit.line).start;
                if let Some(mut change) = revert::difference(&edit.expected, &edit.new) {
                    change.start += start;
                    change.end += start;
                    made.push(change);
                    changed_lines += 1;
                }
            }
            let Ok(changes) = ChangeSet::new(made) else {
                continue;
            };
            if changes.is_empty() {
                continue;
            }
            let origin = Origin::from(Author::User(user)).via(REPLACE_COMMAND);
            let mut transaction = Transaction::new(open.buffer.version(), changes, origin);
            transaction.group = Some(id);
            // It fits: it was made of the text as it is now.
            if let Ok(applied) = open.buffer.apply(transaction) {
                report(buffer, applied, effects);
                buffers.push(buffer);
            }
        }
        if let Some(run) = self.projects.get_mut(&id) {
            for &buffer in &buffers {
                if !run.changed.contains(&buffer) {
                    run.changed.push(buffer);
                }
            }
        }
        self.follow(session);
        let several = |count: usize| if count == 1 { "" } else { "s" };
        let mut said = format!(
            "Replaced in {changed_lines} line{} of {} buffer{}, not yet saved",
            several(changed_lines),
            buffers.len(),
            several(buffers.len())
        );
        if !skipped.is_empty() {
            let left = skipped.len();
            said.push_str(&format!("; left {left} line{} unchanged", several(left)));
        }
        effects.push(Effect::Message {
            session,
            text: said,
        });
        let mut data = vec![
            "applied".to_owned(),
            id.to_string(),
            changed_lines.to_string(),
            buffers.len().to_string(),
        ];
        for left in skipped {
            let path = left.path.to_string_lossy().into_owned();
            data.extend([path, (left.line + 1).to_string(), left.why.to_owned()]);
        }
        self.tell_project(session, &then, data, effects);
    }

    /// Undoes everything the replacements of a search did, or if any buffer has been
    /// changed since, nothing.
    fn undo_replace(
        &mut self,
        session: SessionId,
        id: u64,
        then: String,
        effects: &mut Vec<Effect>,
    ) {
        let Some(user) = self.sessions.get(&session).map(|state| state.user) else {
            return;
        };
        let author = Author::User(user);
        let failure = |why: String| vec!["not-undone".to_owned(), id.to_string(), why];
        let changed = self.projects.get(&id).map(|run| run.changed.clone());
        let data = match changed {
            None => failure("there is no such search".to_owned()),
            Some(changed) if changed.is_empty() => failure("nothing was replaced".to_owned()),
            Some(changed) => {
                let open: Vec<BufferId> = changed
                    .into_iter()
                    .filter(|buffer| self.buffers.contains_key(buffer))
                    .collect();
                let in_the_way = open.iter().find(|buffer| {
                    let latest = self.buffers[buffer].buffer.undo_command(&author);
                    latest != Some(REPLACE_COMMAND)
                });
                match in_the_way {
                    Some(buffer) => {
                        let name = &self.buffers[buffer].name;
                        failure(format!(
                            "{name} was changed after the replacement; undo that first"
                        ))
                    }
                    None => {
                        for &buffer in &open {
                            let open = self.buffers.get_mut(&buffer);
                            let undone = open.map(|open| open.buffer.undo(&author, None));
                            if let Some(Ok(Some(applied))) = undone {
                                report(buffer, applied, effects);
                            }
                        }
                        if let Some(run) = self.projects.get_mut(&id) {
                            run.changed.clear();
                        }
                        self.follow(session);
                        let said = format!("Undid the replacement in {} buffers", open.len());
                        effects.push(Effect::Message {
                            session,
                            text: said,
                        });
                        vec!["undone".to_owned(), id.to_string(), open.len().to_string()]
                    }
                }
            }
        };
        if data[0] == "not-undone" {
            let text = format!("Nothing was undone: {}", data[2]);
            effects.push(Effect::Message { session, text });
        }
        self.tell_project(session, &then, data, effects);
    }
}
