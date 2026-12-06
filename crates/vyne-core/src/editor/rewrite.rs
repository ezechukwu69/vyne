//! Changes a language server asks for, made all together or not at all. Files that
//! are not open are read first, and are left open with the changes unsaved. Where
//! the user wants to see them first, they are written out as a diff and wait.

use std::time::{Duration, Instant};

use super::*;
use crate::diff;
use crate::language::{FileOperation, Operated, Rewriting, ServerEdit};
use crate::markdown::{Faces, Rendered};
use crate::wrap::TAB_WIDTH;

/// Whether changes are shown, and made only once the user says so.
const PREVIEW_SETTING: &str = "preview-server-changes";
/// Where they are shown, and the mode that buffer is given.
const PREVIEW: &str = "*server changes*";
const PREVIEW_MODE: &str = "server-changes-mode";
/// The longest colouring what is shown may take, past which further files are plain.
const COLOURING: Duration = Duration::from_millis(200);

/// Changes that wait for files to be read.
#[derive(Debug)]
pub(super) struct Rewrite {
    session: SessionId,
    token: u64,
    command: String,
    edit: ServerEdit,
    /// The reads under way, each with the place of its file among the changes.
    unread: BTreeMap<RequestId, usize>,
    /// The buffers opened for them.
    opened: Vec<BufferId>,
}

/// Changes shown to the user, and the text of each buffer they were shown for.
#[derive(Debug)]
pub(super) struct Held {
    rewrite: Rewrite,
    seen: Vec<(BufferId, Version)>,
}

/// Changes whose files are being seen to, and whom to tell once they are.
#[derive(Debug)]
pub(super) struct Operating {
    session: SessionId,
    token: u64,
    operations: Vec<FileOperation>,
    /// What came of the changes to text.
    said: String,
}

/// The changes of some files, ready to be made, and how many there are.
#[derive(Default)]
struct Plan {
    changes: BTreeMap<BufferId, (Version, ChangeSet)>,
    made: usize,
}

impl Rewrite {
    /// Whether the file at a path is one the changes make, and if so whether in
    /// place of one that is there.
    fn creating(&self, path: &Path) -> Option<bool> {
        self.edit.operations.iter().find_map(|one| match one {
            FileOperation::Create {
                path: made,
                overwrite,
                ..
            } if made == path => Some(*overwrite),
            _ => None,
        })
    }

    fn makes(&self, path: &Path) -> bool {
        self.creating(path).is_some()
    }
}

impl Editor {
    /// Asks the server of a command's buffer to work out the changes it wants.
    pub(super) fn ask_rewrite(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        command: String,
        action: Action,
        effects: &mut Vec<Effect>,
    ) {
        self.save_after_format.remove(&session);
        if action == (Action::Format { save: true }) {
            self.save_after_format.insert(session, buffer);
        }
        let served = self.languages.is_document(buffer);
        let at = self.sessions.get(&session).and_then(|state| {
            let open = self.buffers.get(&buffer)?;
            let selection = open.buffer.selection(state.window.view)?;
            let shown = state.window.buffer == buffer;
            shown.then(|| (open.buffer.version(), selection.primary()))
        });
        let Some((version, cursor)) = at.filter(|_| served) else {
            let text = "No language server serves this buffer".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        };
        let ask = match action {
            Action::Rename { name } => Rewriting::Rename {
                offset: cursor.head,
                name,
            },
            _ => {
                let (tab_size, spaces) = self.layout_options(buffer);
                let selected = self.sessions[&session].window.mark_active;
                let (from, to) = (
                    cursor.anchor.min(cursor.head),
                    cursor.anchor.max(cursor.head),
                );
                Rewriting::Format {
                    range: (selected && from < to).then_some(from..to),
                    tab_size,
                    spaces,
                }
            }
        };
        let job = DocumentJob::Rewrite {
            session,
            command,
            buffer,
            version,
            ask,
        };
        effects.push(Effect::Document(Box::new(job)));
    }

    /// Makes changes a server asks for unbidden, to files that are open, without
    /// showing them first or saying that it did.
    fn make_quietly(
        &mut self,
        session: SessionId,
        command: &str,
        edit: ServerEdit,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        if !edit.confirm.is_empty() {
            return Err("they are to be agreed to first".to_owned());
        }
        let rewrite = Rewrite {
            session,
            token: 0,
            command: command.to_owned(),
            edit,
            unread: BTreeMap::new(),
            opened: Vec::new(),
        };
        let plan = self.plan(&rewrite)?;
        self.make_changes(&rewrite, plan, effects).map(|_| ())
    }

    /// Makes the changes a server asks for after typing, unless more has been typed
    /// since.
    pub(super) fn typed_format(
        &mut self,
        session: SessionId,
        edit: ServerEdit,
        effects: &mut Vec<Effect>,
    ) {
        if self.sessions.contains_key(&session) {
            // Changes to text that has moved on are no longer wanted, so one that
            // cannot be made is let go.
            let _ = self.make_quietly(session, "format-on-type", edit, effects);
        }
    }

    /// How wide a server is to lay a buffer's steps out, and whether with spaces.
    pub(super) fn layout_options(&self, buffer: BufferId) -> (usize, bool) {
        let unit = match self.setting_in(buffer, INDENT_SETTING) {
            Some(Setting::Text(unit)) => unit.as_str(),
            _ => "    ",
        };
        let spaces = !unit.starts_with('\t');
        let width = match spaces {
            true => unit.len(),
            false => {
                let open = self.buffers.get(&buffer);
                open.map_or(TAB_WIDTH, |open| tab_width(&self.locals, &self.style, open))
            }
        };
        (width, spaces)
    }

    /// Writes a file that was held back for its language servers, first making the
    /// changes they asked for if the text is still the one they saw.
    pub(super) fn server_saving(
        &mut self,
        request: RequestId,
        edit: Option<ServerEdit>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(write) = self.writes.get_mut(&request) else {
            return;
        };
        let Some(mut held) = write.held_back.take() else {
            return;
        };
        let (buffer, session) = (write.buffer, write.session);
        if let Some(edit) = edit {
            if let Err(why) = self.make_quietly(session, "save-buffer", edit, effects) {
                let text = format!("Saved without the language server's changes: {why}");
                effects.push(Effect::Message { session, text });
            } else if let Some(open) = self.buffers.get(&buffer)
                && let Some(write) = self.writes.get_mut(&request)
                && let Effect::WriteFile { snapshot, .. } = &mut *held
            {
                *snapshot = open.buffer.snapshot();
                write.snapshot = snapshot.clone();
            }
        }
        effects.push(*held);
    }

    /// Takes in changes a server asks for, reading the files that are not open.
    pub(super) fn server_edit(
        &mut self,
        session: SessionId,
        token: u64,
        command: String,
        edit: Result<ServerEdit, String>,
        effects: &mut Vec<Effect>,
    ) {
        let mut rewrite = Rewrite {
            session,
            token,
            command,
            edit: ServerEdit::default(),
            unread: BTreeMap::new(),
            opened: Vec::new(),
        };
        match edit {
            Ok(edit) => rewrite.edit = edit,
            Err(why) => return end_rewrite(&rewrite, Err(why), effects),
        }
        if !self.sessions.contains_key(&session) {
            let why = "whoever asked has gone".to_owned();
            return end_rewrite(&rewrite, Err(why), effects);
        }
        for (at, file) in rewrite.edit.files.iter().enumerate() {
            if self.buffer_of(&file.path).is_none() {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                let path = file.path.clone();
                effects.push(Effect::ReadFile { request, path });
                rewrite.unread.insert(request, at);
            }
        }
        match rewrite.unread.is_empty() {
            true => self.rewrite(rewrite, effects),
            false => self.rewrites.push(rewrite),
        }
    }

    /// Takes in a file read for changes, and gives back what was read for anything
    /// else.
    pub(super) fn read_for_rewrite(
        &mut self,
        request: RequestId,
        result: Result<Loaded, String>,
        effects: &mut Vec<Effect>,
    ) -> Option<Result<Loaded, String>> {
        let mut all = self.rewrites.iter();
        let Some(which) = all.position(|one| one.unread.contains_key(&request)) else {
            return Some(result);
        };
        let at = self.rewrites[which].unread.remove(&request)?;
        let named = self.rewrites[which].edit.files[at].path.clone();
        let why = match result {
            Ok(loaded) if self.buffer_of(&loaded.path).is_some() => {
                self.rewrites[which].edit.files[at].path = loaded.path;
                None
            }
            Ok(loaded) if loaded.file.is_some() || self.rewrites[which].makes(&named) => {
                self.rewrites[which].edit.files[at].path = loaded.path.clone();
                let (id, found) = self.add_loaded(loaded, effects);
                self.rewrites[which].opened.push(id);
                self.file_arrived(&named);
                let session = self.rewrites[which].session;
                for text in found {
                    effects.push(Effect::Message { session, text });
                }
                None
            }
            Ok(_) => Some(format!("{} is not there", named.display())),
            Err(error) => Some(format!("cannot open {}: {error}", named.display())),
        };
        if let Some(why) = why {
            self.fail_rewrite(which, why, effects);
        } else if self.rewrites[which].unread.is_empty() {
            let rewrite = self.rewrites.remove(which);
            self.rewrite(rewrite, effects);
        }
        None
    }

    /// Gives up on changes that wait for the file at a request, as for a directory.
    pub(super) fn rewrite_found_directory(
        &mut self,
        request: RequestId,
        path: &Path,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let mut all = self.rewrites.iter();
        let Some(which) = all.position(|one| one.unread.contains_key(&request)) else {
            return false;
        };
        let why = format!("{} is a directory", path.display());
        self.fail_rewrite(which, why, effects);
        true
    }

    /// Gives up on what a session that is ending waits for.
    pub(super) fn end_rewrites(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        while let Some(which) = self.rewrites.iter().position(|one| one.session == session) {
            self.fail_rewrite(which, "whoever asked has gone".to_owned(), effects);
        }
        if let Some(held) = self.held.take_if(|held| held.rewrite.session == session) {
            let why = "whoever asked has gone".to_owned();
            end_rewrite(&held.rewrite, Err(why), effects);
        }
    }

    fn fail_rewrite(&mut self, which: usize, why: String, effects: &mut Vec<Effect>) {
        let rewrite = self.rewrites.remove(which);
        for &request in rewrite.unread.keys() {
            effects.push(Effect::CancelRead { request });
        }
        end_rewrite(&rewrite, Err(why), effects);
    }

    /// Makes changes whose files are all open, or shows them first.
    fn rewrite(&mut self, rewrite: Rewrite, effects: &mut Vec<Effect>) {
        let shown = self.style.setting(PREVIEW_SETTING) == Some(&Setting::Bool(true));
        let shown = shown || !rewrite.edit.confirm.is_empty();
        let operating = !rewrite.edit.operations.is_empty();
        let outcome = match self.plan(&rewrite) {
            Ok(plan) if shown && (operating || !plan.changes.is_empty()) => {
                return self.hold(rewrite, &plan, effects);
            }
            Ok(plan) => self.make_changes(&rewrite, plan, effects),
            Err(why) => Err(why),
        };
        self.finish_rewrite(&rewrite, outcome, effects);
    }

    /// Says what came of changes to text, or has the files seen to first.
    fn finish_rewrite(
        &mut self,
        rewrite: &Rewrite,
        outcome: Result<String, String>,
        effects: &mut Vec<Effect>,
    ) {
        if outcome.is_ok()
            && let Some(buffer) = self.save_after_format.remove(&rewrite.session)
        {
            self.save_quietly(rewrite.session, buffer, effects);
        }
        let operations = &rewrite.edit.operations;
        match outcome {
            Ok(said) if !operations.is_empty() => {
                self.next_request += 1;
                let request = RequestId(self.next_request);
                let operating = Operating {
                    session: rewrite.session,
                    token: rewrite.token,
                    operations: operations.clone(),
                    said,
                };
                self.operating.insert(request, operating);
                effects.push(Effect::OperateFiles {
                    request,
                    operations: operations.clone(),
                });
            }
            outcome => end_rewrite(rewrite, outcome, effects),
        }
    }

    /// Brings buffers up to what has been done to their files, and says how it all
    /// went.
    pub(super) fn files_operated(
        &mut self,
        request: RequestId,
        done: Vec<Operated>,
        mut failed: Option<String>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(one) = self.operating.remove(&request) else {
            return;
        };
        let mut made = 0;
        for (operation, &came) in one.operations.iter().zip(&done) {
            let Operated::Made(stamp) = came else {
                continue;
            };
            made += 1;
            match operation {
                FileOperation::Create { path, .. } => {
                    let id = self.buffer_of(path);
                    if let Some(open) = id.and_then(|id| self.buffers.get_mut(&id)) {
                        open.stamp = open.stamp.or(stamp);
                    }
                }
                FileOperation::Rename { from, to, .. } => {
                    if let Err(why) = self.follow_rename(one.session, from, to, stamp, effects) {
                        failed.get_or_insert(why);
                    }
                }
                FileOperation::Delete { path, .. } => {
                    // One changed meanwhile is not killed, and keeps its text.
                    for id in self.buffers_under(path) {
                        self.kill_buffer(one.session, id, None, effects);
                    }
                }
            }
        }
        let files = if made == 1 { "" } else { "s" };
        let files = format!("{made} file operation{files}");
        let text = match &failed {
            Some(why) => format!(
                "{why}; {files} had been made, and what was changed in buffers is not saved"
            ),
            None if one.said.is_empty() => format!("Made {files}"),
            None => format!("{}; made {files}", one.said),
        };
        effects.push(Effect::Message {
            session: one.session,
            text,
        });
        let job = DocumentJob::Edited {
            token: one.token,
            failed,
        };
        effects.push(Effect::Document(Box::new(job)));
    }

    /// Has the buffer of a file that was renamed visit it where it now is.
    fn follow_rename(
        &mut self,
        session: SessionId,
        from: &Path,
        to: &Path,
        stamp: Option<FileStamp>,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let id = self.buffer_of(from);
        // The buffer of a file that was renamed over has lost its file.
        if let Some(other) = self.buffer_of(to).filter(|&other| Some(other) != id) {
            self.kill_buffer(session, other, None, effects);
            if self.buffers.contains_key(&other) {
                let why = "has a buffer with changes, so none was moved there";
                return Err(format!("{} {why}", to.display()));
            }
        }
        if let Some(id) = id {
            self.move_buffer(id, to, stamp, effects);
        }
        Ok(())
    }

    /// Has a buffer visit its file where it now is.
    fn move_buffer(
        &mut self,
        id: BufferId,
        to: &Path,
        stamp: Option<FileStamp>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        open.stamp = stamp.or(open.stamp);
        let version = open.buffer.version();
        self.visit(id, to.to_owned(), version, effects);
        if let Some(open) = self.buffers.get_mut(&id) {
            // No copy has been kept for the new name.
            open.copy.holds = None;
        }
        self.choose_mode(id);
        self.keep_copy(id, effects);
    }

    /// Has the buffers of what was renamed or moved, each from one path to another,
    /// visit it where it now is. All at once, so that names swapped with each other
    /// stay with their files.
    pub(super) fn follow_renames(
        &mut self,
        session: SessionId,
        renames: &[(PathBuf, PathBuf)],
        effects: &mut Vec<Effect>,
    ) {
        let moved: Vec<_> = self
            .buffers
            .iter_mut()
            .filter_map(|(&id, open)| {
                let path = open.path.as_deref()?;
                let to = renames.iter().find_map(|(from, to)| {
                    let rest = path.strip_prefix(from).ok()?;
                    // Joining nothing would leave a slash at the end.
                    Some(match rest.as_os_str().is_empty() {
                        true => to.clone(),
                        false => to.join(rest),
                    })
                })?;
                // Set aside, so that none is taken for another's.
                Some((id, open.path.take()?, to))
            })
            .collect();
        for (id, from, to) in moved {
            // The buffer of a file that was renamed over has lost its file.
            let other = self.buffer_of(&to);
            if let Some(other) = other {
                self.kill_buffer(session, other, None, effects);
            }
            let Some(open) = self.buffers.get_mut(&id) else {
                continue;
            };
            open.path = Some(from);
            if other.is_some_and(|other| self.buffers.contains_key(&other)) {
                let why = "has a buffer with changes, so none was moved there";
                let text = format!("{} {why}", to.display());
                effects.push(Effect::Message { session, text });
                continue;
            }
            self.move_buffer(id, &to, None, effects);
        }
    }

    /// The buffers visiting a file, or files in a directory.
    fn buffers_under(&self, path: &Path) -> Vec<BufferId> {
        let all = self.buffers.iter();
        let under = all.filter(|(_, open)| {
            let at = open.path.as_deref();
            at.is_some_and(|at| at.starts_with(path))
        });
        under.map(|(&id, _)| id).collect()
    }

    /// Why files are not to be made, renamed or deleted as asked, if they are not:
    /// that would lose what a buffer holds, or leave one behind.
    fn guard_files(&self, rewrite: &Rewrite) -> Result<(), String> {
        for operation in &rewrite.edit.operations {
            // The file that goes or is replaced, and the one that moves.
            let (lost, moved) = match operation {
                FileOperation::Create {
                    path,
                    overwrite,
                    ignore_if_exists,
                } => {
                    let open = self.buffer_of(path).map(|id| &self.buffers[&id]);
                    let there = open.filter(|open| open.stamp.is_some());
                    if let Some(open) = there
                        && !overwrite
                        && !ignore_if_exists
                    {
                        return Err(format!("{} is already there", open.name));
                    }
                    (overwrite.then_some(path), None)
                }
                FileOperation::Rename { from, to, .. } => (Some(to), Some(from)),
                FileOperation::Delete { path, .. } => {
                    let mut files = rewrite.edit.files.iter();
                    if files.any(|file| file.path.starts_with(path)) {
                        let path = path.display();
                        return Err(format!("it changes {path} and deletes it"));
                    }
                    (Some(path), None)
                }
            };
            for id in lost.into_iter().flat_map(|path| self.buffers_under(path)) {
                let open = &self.buffers[&id];
                if open.buffer.is_modified() || open.writing.is_some() {
                    let name = &open.name;
                    return Err(format!("{name} has unsaved changes that would be lost"));
                }
            }
            for id in moved.into_iter().flat_map(|path| self.buffers_under(path)) {
                let open = &self.buffers[&id];
                // shortcut: a directory with files open is not renamed; move their
                // buffers with it if a server is found to ask.
                if open.path.as_ref() != moved {
                    let why = "is open, so the directory it is in is not renamed";
                    return Err(format!("{} {why}", open.name));
                }
                if open.writing.is_some() {
                    return Err(format!("{} is being written", open.name));
                }
            }
        }
        Ok(())
    }

    /// Writes changes out as a diff, shows it, and has them wait for the user.
    fn hold(&mut self, rewrite: Rewrite, plan: &Plan, effects: &mut Vec<Effect>) {
        if let Some(held) = self.held.take() {
            let why = "newer changes took their place".to_owned();
            end_rewrite(&held.rewrite, Err(why), effects);
        }
        let (mut written, mut faces) = (String::new(), Faces::new());
        let mut seen = Vec::new();
        // Files are named from the directory of the buffer asked from.
        let asked = self.sessions.get(&rewrite.session);
        let asked = asked.and_then(|state| self.buffers.get(&state.window.buffer));
        let from = asked.and_then(|open| open.path.as_deref()?.parent());
        let from = from.map(Path::to_path_buf).unwrap_or_default();
        let until = Instant::now() + COLOURING;
        let short = |path: &Path| {
            let within = path.strip_prefix(&from).ok();
            let within = within.filter(|_| !from.as_os_str().is_empty());
            within.unwrap_or(path).display().to_string()
        };
        for asked in &rewrite.edit.confirm {
            written.push_str(&format!("To agree to: {asked}\n"));
        }
        for operation in &rewrite.edit.operations {
            let line = match operation {
                FileOperation::Create { path, .. } => format!("Create {}", short(path)),
                FileOperation::Rename { from, to, .. } => {
                    format!("Rename {} to {}", short(from), short(to))
                }
                FileOperation::Delete { path, .. } => format!("Delete {}", short(path)),
            };
            written.push_str(&line);
            written.push('\n');
        }
        for (&id, (version, changes)) in &plan.changes {
            let Some(open) = self.buffers.get(&id) else {
                continue;
            };
            let named = open.path.as_deref().map(short);
            let name = named.unwrap_or_else(|| open.name.clone());
            // A file only just opened has no tree, so its grammar is asked for.
            let language =
                grammar(&self.locals, &self.style, open).filter(|_| Instant::now() < until);
            let (text, edits) = (open.buffer.text(), changes.edits());
            let Rendered { text, faces: own } =
                diff::render(&name, text, edits, diff::CONTEXT, language);
            let at = written.len();
            let own = own.into_iter();
            faces.extend(own.map(|(range, face)| (range.start + at..range.end + at, face)));
            written.push_str(&text);
            seen.push((id, *version));
        }
        let marks = (Vec::new(), Vec::new(), faces);
        if let Err(why) = self.set_text(PREVIEW, &written, marks, false, None, effects) {
            return end_rewrite(&rewrite, Err(why), effects);
        }
        let Some(id) = self.named(PREVIEW) else {
            return;
        };
        if let Some(open) = self.buffers.get_mut(&id)
            && open.modes.major.as_deref() != Some(PREVIEW_MODE)
        {
            open.came_into(PREVIEW_MODE);
            open.modes.major = Some(PREVIEW_MODE.to_owned());
            open.chose_major = true;
        }
        let how = display::Showing {
            matched: &[],
            focus: true,
            elsewhere: false,
            background: false,
        };
        let session = rewrite.session;
        // Not shown in the background, so shown.
        let _ = self.display(session, id, how, effects);
        let text = "C-c C-c makes these changes, C-c C-k drops them".to_owned();
        effects.push(Effect::Message { session, text });
        self.held = Some(Held { rewrite, seen });
    }

    fn named(&self, name: &str) -> Option<BufferId> {
        let mut all = self.buffers.iter();
        all.find(|(_, open)| open.name == name).map(|(&id, _)| id)
    }

    /// Makes the changes a session was shown, or drops them.
    pub(super) fn held_changes(
        &mut self,
        session: SessionId,
        make: bool,
        effects: &mut Vec<Effect>,
    ) {
        let theirs = |held: &mut Held| held.rewrite.session == session;
        let Some(held) = self.held.take_if(theirs) else {
            let text = "No changes of yours wait to be made".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        };
        let moved = held.seen.iter().find(|(id, version)| {
            let open = self.buffers.get(id);
            open.is_none_or(|open| open.buffer.version() != *version)
        });
        let outcome = match (make, moved) {
            (false, _) => Err("they were not wanted".to_owned()),
            (true, Some(_)) => Err("the text has changed since they were shown".to_owned()),
            (true, None) => {
                let plan = self.plan(&held.rewrite);
                plan.and_then(|plan| self.make_changes(&held.rewrite, plan, effects))
            }
        };
        let dropped = outcome.is_err();
        self.finish_rewrite(&held.rewrite, outcome, effects);
        if let Some(id) = self.named(PREVIEW) {
            self.kill_buffer(session, id, None, effects);
        }
        // What was opened only to be changed goes, if nothing came of it.
        for id in held.rewrite.opened.into_iter().filter(|_| dropped) {
            let open = self.buffers.get(&id);
            let untouched = open.is_some_and(|open| !open.buffer.is_modified());
            // A block of its own, so that the sessions are let go of.
            let shown = {
                let mut windows = self.sessions.values().flat_map(Session::windows);
                windows.any(|window| window.buffer == id)
            };
            if untouched && !shown {
                self.kill_buffer(session, id, None, effects);
            }
        }
    }

    /// Works out every change or, saying why, none.
    fn plan(&self, rewrite: &Rewrite) -> Result<Plan, String> {
        self.guard_files(rewrite)?;
        let utf8 = rewrite.edit.utf8;
        let mut planned: BTreeMap<BufferId, (Version, ChangeSet)> = BTreeMap::new();
        let mut made = 0;
        for file in &rewrite.edit.files {
            let id = self.buffer_of(&file.path);
            let found = id.and_then(|id| Some((id, self.buffers.get(&id)?)));
            let (id, open) =
                found.ok_or_else(|| format!("{} is no longer open", file.path.display()))?;
            let name = &open.name;
            if open.read_only {
                return Err(format!("{name} is read-only"));
            }
            match file.version {
                Some(version) if version != open.buffer.version() => {
                    return Err(format!("{name} has changed since the server was asked"));
                }
                None if open.buffer.is_modified() => {
                    return Err(format!(
                        "{name} has unsaved changes the server does not know of"
                    ));
                }
                _ => {}
            }
            let text = open.buffer.text();
            let place = |(line, character)| text.offset_at(line, character, utf8);
            made += file.edits.len();
            // Only what differs is changed, so that a cursor within what is merely
            // written again stays where it is.
            let narrowed = file.edits.iter().filter_map(|one| {
                let (start, end) = (place(one.start), place(one.end));
                let old = text.slice(start..end.max(start));
                let Some(old) = old.filter(|_| start <= end) else {
                    // For the change set to refuse.
                    return Some(Edit {
                        start,
                        end,
                        text: one.text.clone(),
                    });
                };
                let mut edit = revert::difference(&old.to_string(), &one.text)?;
                edit.start += start;
                edit.end += start;
                Some(edit)
            });
            let mut edits: Vec<Edit> = narrowed.collect();
            // A file made in place of one that is there starts with nothing.
            if rewrite.creating(&file.path) == Some(true) && open.stamp.is_some() {
                if file
                    .edits
                    .iter()
                    .any(|one| (one.start, one.end) != ((0, 0), (0, 0)))
                {
                    return Err(format!(
                        "{name} is made anew, and not changed from its start"
                    ));
                }
                let new: String = file.edits.iter().map(|one| one.text.as_str()).collect();
                let anew = revert::difference(&text.to_string(), &new);
                edits = anew.into_iter().collect();
            }
            // What is inserted at one place stays in the order given.
            edits.sort_by_key(|edit| (edit.start, edit.end));
            let changes = ChangeSet::new(edits)
                .map_err(|_| format!("the changes to {name} overlap one another"))?;
            if planned
                .insert(id, (open.buffer.version(), changes))
                .is_some()
            {
                return Err(format!("{name} is named twice"));
            }
        }
        planned.retain(|_, (_, changes)| !changes.is_empty());
        Ok(Plan {
            changes: planned,
            made,
        })
    }

    /// Makes what is planned. Gives what is to be said of it.
    fn make_changes(
        &mut self,
        rewrite: &Rewrite,
        plan: Plan,
        effects: &mut Vec<Effect>,
    ) -> Result<String, String> {
        let gone = || "whoever asked has gone".to_owned();
        let user = self.sessions.get(&rewrite.session).ok_or_else(gone)?.user;
        let Plan { changes, made } = plan;
        if changes.is_empty() {
            return Ok(match rewrite.edit.operations.is_empty() {
                true => "Nothing to change".to_owned(),
                false => String::new(),
            });
        }
        let files = changes.len();
        for (id, (version, changes)) in changes {
            let Some(open) = self.buffers.get_mut(&id) else {
                continue;
            };
            let origin = Origin::from(Author::User(user)).via(rewrite.command.clone());
            // It fits: it was made of this version of the text.
            let applied = open
                .buffer
                .apply(Transaction::new(version, changes, origin))
                .map_err(|error| error.to_string())?;
            report(id, applied, effects);
        }
        self.follow(rewrite.session);
        let several = |count: usize| if count == 1 { "" } else { "s" };
        Ok(format!(
            "Made {made} change{} in {files} buffer{}, not yet saved",
            several(made),
            several(files)
        ))
    }
}

/// Says what came of changes, to the user and to the server.
fn end_rewrite(rewrite: &Rewrite, outcome: Result<String, String>, effects: &mut Vec<Effect>) {
    let (text, failed) = match outcome {
        Ok(text) => (text, None),
        Err(why) => (format!("Nothing was changed: {why}"), Some(why)),
    };
    effects.push(Effect::Message {
        session: rewrite.session,
        text,
    });
    let job = DocumentJob::Edited {
        token: rewrite.token,
        failed,
    };
    effects.push(Effect::Document(Box::new(job)));
}
