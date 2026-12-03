//! Initial sync (M40): scanning a project in the background, and the review of what it
//! found: list, accept, edit, merge, split and reject. Nothing reaches the board without
//! an accept, unless the user turned on auto-accept: then new candidates at or above the
//! threshold are accepted when a scan ends.
//!
//! The scan runs on its own thread, without the store's lock, and writes its result in
//! one transaction at the end. Its progress is read with `board.import_status`. A project
//! on a remote host is scanned through `board-exec`: name the remote and the path there.
//!
//! Not built: the Import review screen (`board-ui`, M39) and the engine watching planning
//! docs and git refs to queue "3 new TODOs found" (Needs You has no item kind for it yet).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use board_core::{ProjectId, Status};
use board_import::{Diff, ImportCandidate, Known, Options, Repo, Settings, State, Target, hash};
use board_store::{ImportRow, Tx};
use serde_json::{Value, json};

use crate::{Context, Engine, Error, FILES, Result, TEXT, TITLE, text};

/// The scans that run, and their latest progress by project.
#[derive(Default)]
pub(crate) struct Jobs {
    status: Mutex<HashMap<String, Value>>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl Jobs {
    fn set(&self, project: &str, value: Value) {
        let mut all = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(project.to_owned(), value);
    }

    fn get(&self, project: &str) -> Value {
        let all = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(project)
            .cloned()
            .unwrap_or_else(|| json!({ "state": "idle" }))
    }

    fn running(&self, project: &str) -> bool {
        self.get(project)["state"] == "running"
    }
}

/// The settings are one JSON setting, so that no migration is needed to add one. Each
/// project keeps its own under `import:<project>`; one that has none yet takes the
/// defaults under `import`.
pub(crate) fn settings(read: &board_store::Reader<'_>, project: Option<&str>) -> Result<Settings> {
    let own = match project {
        Some(project) => read.setting(&settings_key(Some(project)))?,
        None => None,
    };
    match own.map_or_else(|| read.setting("import"), |own| Ok(Some(own)))? {
        Some(text) => serde_json::from_str(&text)
            .map_err(|error| Error::refused(format!("the import settings are damaged: {error}"))),
        None => Ok(Settings::default()),
    }
}

fn settings_key(project: Option<&str>) -> String {
    project.map_or_else(
        || "import".to_owned(),
        |project| format!("import:{project}"),
    )
}

fn corrupt(error: &serde_json::Error) -> Error {
    Error::refused(format!("an import candidate is damaged: {error}"))
}

fn candidate(row: &ImportRow) -> Result<ImportCandidate> {
    serde_json::from_str(&row.data).map_err(|error| corrupt(&error))
}

fn state(row: &ImportRow) -> State {
    State::parse(&row.state).unwrap_or(State::Pending)
}

fn view(row: &ImportRow) -> Result<Value> {
    Ok(json!({
        "fingerprint": row.fingerprint,
        "state": row.state,
        "candidate": candidate(row)?,
        "card": row.card,
        "knowledge": row.knowledge,
        "manual": row.manual,
    }))
}

fn save(tx: &Tx<'_>, project: &ProjectId, row: &ImportRow) -> Result<()> {
    Ok(tx.put_import(project, row)?)
}

/// What a finished scan changes: new candidates are proposed, changed ones are updated
/// (and proposed again if the user had turned them down), vanished ones are marked.
/// Returns what was found, and how many auto-accept took.
fn apply_scan(
    tx: &Tx<'_>,
    context: &Context<'_>,
    project: &ProjectId,
    scanned: &[ImportCandidate],
    settings: &Settings,
) -> Result<(Diff, usize)> {
    let rows = tx.read().import_rows(project)?;
    let known: Vec<Known> = rows
        .iter()
        .filter(|row| !row.manual)
        .map(|row| Known {
            fingerprint: row.fingerprint.clone(),
            content_hash: row.content_hash.clone(),
            state: state(row),
        })
        .collect();
    let found = board_import::diff(&known, scanned);
    let changed: HashSet<&str> = found.changed.iter().map(String::as_str).collect();
    let old: HashMap<&str, &ImportRow> = rows
        .iter()
        .map(|row| (row.fingerprint.as_str(), row))
        .collect();
    let mut accepted = 0;
    for item in scanned {
        let data = serde_json::to_string(item).map_err(|error| corrupt(&error))?;
        let row = match old.get(item.fingerprint.as_str()) {
            None => ImportRow {
                fingerprint: item.fingerprint.clone(),
                state: State::Pending.as_str().to_owned(),
                content_hash: item.content_hash.clone(),
                data,
                manual: false,
                card: None,
                knowledge: None,
                seen_ms: context.now,
            },
            Some(old) if changed.contains(item.fingerprint.as_str()) => ImportRow {
                state: board_import::next_state(state(old), true)
                    .as_str()
                    .to_owned(),
                content_hash: item.content_hash.clone(),
                data,
                seen_ms: context.now,
                ..(*old).clone()
            },
            Some(old) => ImportRow {
                seen_ms: context.now,
                ..(*old).clone()
            },
        };
        save(tx, project, &row)?;
        let is_new = !old.contains_key(item.fingerprint.as_str());
        if is_new && settings.auto_accept && item.confidence >= settings.threshold {
            context.accept_row(tx, project, &item.fingerprint)?;
            accepted += 1;
        }
    }
    for fingerprint in &found.vanished {
        if let Some(row) = old.get(fingerprint.as_str())
            && state(row) == State::Pending
        {
            let row = ImportRow {
                state: State::Vanished.as_str().to_owned(),
                ..(*row).clone()
            };
            save(tx, project, &row)?;
        }
    }
    tx.set_setting(
        &format!("import_scanned:{}", project.0),
        &context.now.to_string(),
    )?;
    let data = json!({
        "project": project.0, "new": found.new.len(), "changed": found.changed.len(),
        "vanished": found.vanished.len(), "accepted": accepted,
    });
    tx.log(context.now, "import.scanned", None, None, &data)?;
    Ok((found, accepted))
}

impl Engine {
    /// Starts a scan on its own thread and returns at once.
    pub(crate) fn start_scan(
        &self,
        project: &str,
        remote: Option<String>,
        root: Option<String>,
        depth: Option<usize>,
    ) -> Result<Value> {
        let context = self.context();
        let project = context.project(project)?;
        let executor = {
            let store = self.lock();
            let read = store.read();
            match remote {
                Some(name) => {
                    let found = crate::remotes(&read)?
                        .into_iter()
                        .find(|have| have.name == name)
                        .ok_or_else(|| Error::refused(format!("no remote is named {name}")))?;
                    let executor = match &self.ssh {
                        Some(program) => board_exec::Executor::with_program(found, program),
                        None => board_exec::Executor::ssh(found),
                    };
                    (executor, root.unwrap_or_else(|| project.0.clone()))
                }
                None => (board_exec::Executor::Local, self.root_of(&project)),
            }
        };
        let settings = settings(&self.lock().read(), Some(&project.0))?;
        let mut options = Options::from_settings(&settings);
        if let Some(depth) = depth {
            options.history_depth = depth;
        }
        if self.jobs.running(&project.0) {
            return Err(Error::refused("a scan of this project is running"));
        }
        self.jobs.set(
            &project.0,
            json!({ "state": "running", "scanner": "starting", "finished": 0, "total": 0, "found": 0 }),
        );
        let (store, jobs, clock) = (
            Arc::clone(&self.store),
            Arc::clone(&self.jobs),
            Arc::clone(&self.clock),
        );
        let (registry, timing) = (self.registry.clone(), self.timing);
        let handle = std::thread::spawn(move || {
            let repo = Repo::new(executor.0, executor.1);
            let name = project.0.clone();
            let mut progress = |p: board_import::Progress| {
                jobs.set(
                    &name,
                    json!({
                        "state": "running", "scanner": p.scanner, "finished": p.finished,
                        "total": p.total, "found": p.found,
                    }),
                );
            };
            let outcome = board_import::scan(&repo, &options, &mut progress)
                .map_err(|error| error.to_string())
                .and_then(|scanned| {
                    let context = Context {
                        now: clock(),
                        timing,
                        registry: registry.as_deref(),
                    };
                    let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
                    store
                        .transaction(|tx| apply_scan(tx, &context, &project, &scanned, &settings))
                        .map_err(|error: Error| error.to_string())
                });
            let done = match outcome {
                Ok((found, accepted)) => json!({
                    "state": "done", "new": found.new.len(), "changed": found.changed.len(),
                    "vanished": found.vanished.len(), "accepted": accepted,
                }),
                Err(error) => json!({ "state": "failed", "error": error }),
            };
            jobs.set(&name, done);
        });
        self.jobs
            .handles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
        Ok(json!({ "started": true }))
    }

    /// Waits for the scans that run. For tests and for shutdown.
    pub fn wait_for_imports(&self) {
        let handles: Vec<_> = std::mem::take(
            &mut *self
                .jobs
                .handles
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for handle in handles {
            let _ = handle.join();
        }
    }

    fn root_of(&self, project: &ProjectId) -> String {
        match self
            .registry
            .as_deref()
            .and_then(|registry| registry.project(project))
        {
            Some(info) => info.root.to_string_lossy().into_owned(),
            None => project.0.clone(),
        }
    }

    /// The status of a project's latest scan.
    pub(crate) fn import_status(&self, project: &str) -> Result<Value> {
        let project = self.context().project(project)?;
        Ok(self.jobs.get(&project.0))
    }

    /// Ticks the completed, imported planning-doc items in a new worktree (opt-in).
    pub(crate) fn write_back(&self, project: &str) -> Result<Value> {
        let project = self.context().project(project)?;
        let completed: Vec<ImportCandidate> = {
            let store = self.lock();
            let read = store.read();
            if !settings(&read, Some(&project.0))?.write_back {
                return Err(Error::refused(
                    "write-back is off: importing never changes the repository unless the user turns it on",
                ));
            }
            let mut found = Vec::new();
            for row in read.import_rows(&project)? {
                let done = match row.card {
                    Some(id) => read
                        .card(id)?
                        .is_some_and(|card| card.status == Status::Completed),
                    None => false,
                };
                if done && state(&row) == State::Accepted {
                    found.push(candidate(&row)?);
                }
            }
            found
        };
        let repo = Repo::local(&PathBuf::from(self.root_of(&project)));
        let tag = (self.clock)().to_string();
        let result = board_import::write_back(&repo, &completed, &tag)
            .map_err(|error| Error::refused(error.to_string()))?;
        Ok(match result {
            Some(done) => json!({
                "branch": done.branch, "worktree": done.worktree,
                "commit": done.commit, "ticked": done.ticked,
            }),
            None => json!({ "ticked": 0 }),
        })
    }
}

/// Which candidates a command names, each pending.
fn pending(tx: &Tx<'_>, project: &ProjectId, names: &[String]) -> Result<Vec<ImportRow>> {
    if names.is_empty() {
        return Err(Error::refused("name at least one candidate"));
    }
    if names.len() > FILES * 25 {
        return Err(Error::refused("too many candidates at once"));
    }
    names
        .iter()
        .map(|name| {
            let row = tx
                .read()
                .import_row(project, name)?
                .ok_or_else(|| Error::refused(format!("there is no candidate {name}")))?;
            match state(&row) {
                State::Pending => Ok(row),
                other => Err(Error::refused(format!(
                    "candidate {name} is {}, and only a pending one can be reviewed",
                    other.as_str()
                ))),
            }
        })
        .collect()
}

impl Context<'_> {
    pub(crate) fn import_command(&self, tx: &Tx<'_>, command: crate::Command) -> Result<Value> {
        use crate::Command as C;
        match command {
            C::ImportCandidates {
                project,
                state: wanted,
            } => {
                let project = self.project(&project)?;
                let mut views = Vec::new();
                for row in tx.read().import_rows(&project)? {
                    if wanted.as_deref().is_none_or(|w| w == row.state) {
                        views.push(view(&row)?);
                    }
                }
                let groups: Vec<_> = {
                    let items: Vec<ImportCandidate> = tx
                        .read()
                        .import_rows(&project)?
                        .iter()
                        .filter(|row| state(row) == State::Pending)
                        .map(candidate)
                        .collect::<Result<_>>()?;
                    board_import::group(&items)
                };
                Ok(json!({ "candidates": views, "groups": groups }))
            }
            C::ImportAccept {
                project,
                fingerprints,
            } => {
                let project = self.project(&project)?;
                let rows = pending(tx, &project, &fingerprints)?;
                let mut done = Vec::new();
                for row in rows {
                    done.push(self.accept_row(tx, &project, &row.fingerprint)?);
                }
                Ok(json!({ "accepted": done }))
            }
            C::ImportAcceptAbove { project, threshold } => {
                let project = self.project(&project)?;
                if threshold > 100 {
                    return Err(Error::refused("the threshold is a percentage, at most 100"));
                }
                let mut done = Vec::new();
                for row in tx.read().import_rows(&project)? {
                    if state(&row) == State::Pending && candidate(&row)?.confidence >= threshold {
                        done.push(self.accept_row(tx, &project, &row.fingerprint)?);
                    }
                }
                Ok(json!({ "accepted": done }))
            }
            C::ImportReject {
                project,
                fingerprints,
            } => {
                let project = self.project(&project)?;
                for row in pending(tx, &project, &fingerprints)? {
                    let row = ImportRow {
                        state: State::Rejected.as_str().to_owned(),
                        ..row
                    };
                    save(tx, &project, &row)?;
                    let data = json!({ "fingerprint": row.fingerprint });
                    tx.log(self.now, "import.rejected", None, None, &data)?;
                }
                Ok(json!({}))
            }
            C::ImportEdit {
                project,
                fingerprint,
                title,
                detail,
                target,
            } => {
                let project = self.project(&project)?;
                let mut row = pending(tx, &project, &[fingerprint])?.remove(0);
                let mut item = candidate(&row)?;
                if let Some(title) = title {
                    text("title", &title, TITLE)?;
                    item.title = title;
                }
                if let Some(detail) = detail {
                    text("detail", &detail, TEXT)?;
                    item.detail = detail;
                }
                if let Some(target) = target {
                    item.target = target;
                }
                row.data = serde_json::to_string(&item).map_err(|error| corrupt(&error))?;
                save(tx, &project, &row)?;
                Ok(view(&row)?)
            }
            C::ImportMerge {
                project,
                fingerprints,
                title,
            } => {
                let project = self.project(&project)?;
                if fingerprints.len() < 2 {
                    return Err(Error::refused("merging takes at least two candidates"));
                }
                let mut rows = pending(tx, &project, &fingerprints)?;
                let mut keep = rows.remove(0);
                let mut item = candidate(&keep)?;
                for row in rows {
                    let other = candidate(&row)?;
                    if !other.detail.is_empty() && other.detail != item.detail {
                        item.detail = format!("{}\n\n{}", item.detail, other.detail);
                    }
                    item.provenance.extend(other.provenance);
                    item.confidence = item.confidence.max(other.confidence);
                    let row = ImportRow {
                        state: State::Merged.as_str().to_owned(),
                        ..row
                    };
                    save(tx, &project, &row)?;
                }
                if let Some(title) = title {
                    text("title", &title, TITLE)?;
                    item.title = title;
                }
                keep.data = serde_json::to_string(&item).map_err(|error| corrupt(&error))?;
                save(tx, &project, &keep)?;
                Ok(view(&keep)?)
            }
            C::ImportSplit {
                project,
                fingerprint,
                titles,
            } => {
                let project = self.project(&project)?;
                if titles.len() < 2 {
                    return Err(Error::refused("splitting takes at least two titles"));
                }
                for title in &titles {
                    text("title", title, TITLE)?;
                }
                let parent = pending(tx, &project, &[fingerprint])?.remove(0);
                let item = candidate(&parent)?;
                let mut made = Vec::new();
                for (index, title) in titles.iter().enumerate() {
                    let mut part = item.clone();
                    part.title = title.clone();
                    part.fingerprint =
                        hash(&["split", &parent.fingerprint, &index.to_string(), title]);
                    let row = ImportRow {
                        fingerprint: part.fingerprint.clone(),
                        state: State::Pending.as_str().to_owned(),
                        content_hash: parent.content_hash.clone(),
                        data: serde_json::to_string(&part).map_err(|error| corrupt(&error))?,
                        manual: true,
                        card: None,
                        knowledge: None,
                        seen_ms: self.now,
                    };
                    save(tx, &project, &row)?;
                    made.push(view(&row)?);
                }
                let parent = ImportRow {
                    state: State::Split.as_str().to_owned(),
                    ..parent
                };
                save(tx, &project, &parent)?;
                Ok(json!({ "candidates": made }))
            }
            C::ImportSettings { project } => {
                let project = project.map(|p| self.project(&p)).transpose()?;
                Ok(json!(settings(
                    &tx.read(),
                    project.as_ref().map(|p| p.0.as_str())
                )?))
            }
            C::SetImportSettings { settings, project } => {
                let project = project.map(|p| self.project(&p)).transpose()?;
                let key = settings_key(project.as_ref().map(|p| p.0.as_str()));
                if settings.threshold > 100 || settings.depth > 100_000 {
                    return Err(Error::refused(
                        "the threshold is at most 100, the depth at most 100000",
                    ));
                }
                tx.set_setting(&key, &json!(settings).to_string())?;
                tx.log(
                    self.now,
                    "import.settings",
                    None,
                    None,
                    &json!({ "key": key, "settings": settings }),
                )?;
                Ok(json!({}))
            }
            _ => Err(Error::refused("not an import command")),
        }
    }

    /// Commits one pending candidate: a card, or a knowledge entry.
    fn accept_row(&self, tx: &Tx<'_>, project: &ProjectId, fingerprint: &str) -> Result<Value> {
        let row = tx
            .read()
            .import_row(project, fingerprint)?
            .ok_or_else(|| Error::refused(format!("there is no candidate {fingerprint}")))?;
        let item = candidate(&row)?;
        let body = board_import::truncate(&item.body(), TEXT);
        let (card, knowledge) = match item.target {
            Target::Card { stage } => {
                let mut made = tx.new_card(project, stage, &item.title, &body, self.now)?;
                tx.log(
                    self.now,
                    "card.created",
                    None,
                    Some(made.id),
                    &json!({ "title": item.title, "import": fingerprint }),
                )?;
                self.route(tx, &mut made)?;
                (Some(made.id), None)
            }
            Target::Knowledge { kind } => {
                let mut files: Vec<String> = Vec::new();
                for from in &item.provenance {
                    let Some(file) = &from.file else { continue };
                    let inside =
                        !file.starts_with('/') && !file.split('/').any(|part| part == "..");
                    if inside && !files.contains(file) && files.len() < 20 {
                        files.push(file.clone());
                    }
                }
                let id =
                    tx.add_knowledge(project, kind, &item.title, &body, None, &files, self.now)?;
                tx.log(
                    self.now,
                    "knowledge.recorded",
                    None,
                    None,
                    &json!({ "title": item.title, "import": fingerprint }),
                )?;
                (None, Some(id))
            }
        };
        let row = ImportRow {
            state: State::Accepted.as_str().to_owned(),
            card,
            knowledge,
            ..row
        };
        save(tx, project, &row)?;
        Ok(json!({ "fingerprint": fingerprint, "card": card, "knowledge": knowledge }))
    }
}
