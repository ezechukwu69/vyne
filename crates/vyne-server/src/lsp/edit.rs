//! Changes a server asks for: the answers to renaming and formatting, what its code
//! actions make, and what it asks to have applied while it runs a command. The
//! editor makes them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{
    BufferId, Event, FileChange, FileEdit, FileOperation, Rewriting, ServerEdit, ServerOffer,
    SessionId, TextEdit, Version, expand_snippet,
};

use super::{Client, Document, Out, SHUTDOWN, ask, glob, lens, text};
use crate::files::canonical;

/// How long after a command is run its server may ask for changes.
const RUNNING: Duration = Duration::from_secs(60);
/// The most questions of a server's kept unanswered.
const ASKING: usize = 8;
/// The most files, changes and bytes of new text taken at once.
const FILES: usize = 1000;
const CHANGES: usize = 100_000;
const BYTES: usize = 16 << 20;
/// The most code actions kept of an answer, and the most bytes of what one reads.
const ACTIONS: usize = 200;
/// The most notes asking to be agreed to that are listed, and the bytes of each.
const CONFIRMED: usize = 20;
const SAID: usize = 200;
const TITLE: usize = 120;
/// How the kinds of code action begin, with what each is offered as. The last takes
/// what no other does.
const FAMILIES: [(&str, &str); 4] = [
    ("quickfix", "fix"),
    ("refactor", "refactor"),
    ("source", "source"),
    ("", "other"),
];

/// Whom changes are for, and what the server then had.
#[derive(Clone)]
pub(super) struct Asker {
    session: SessionId,
    command: String,
    /// The version of each document the server had, which is what changes that
    /// name no version are to.
    versions: BTreeMap<PathBuf, Version>,
}

/// A request for changes that a server has yet to answer.
pub(super) struct Pending {
    asker: Asker,
    /// The file asked to be laid out, whose changes an answer lists alone.
    format: Option<PathBuf>,
    again: Again,
}

/// What was asked, to ask of another server that serves the document.
#[derive(Clone)]
pub(super) struct Again {
    pub(super) session: SessionId,
    pub(super) command: String,
    pub(super) buffer: BufferId,
    pub(super) version: Version,
    pub(super) ask: Rewriting,
}

/// What a server asks, while this is under way, is for whom.
#[derive(Default)]
pub(super) struct Edits {
    /// Requests for changes it has yet to answer.
    asked: BTreeMap<u64, Pending>,
    /// Whom the last command it was given is for, and when it was given.
    running: Option<(Asker, Instant)>,
    /// Its own requests for changes, by the number the editor knows them by.
    applying: BTreeMap<u64, Value>,
    /// Its questions yet to be answered, by such a number.
    asking: BTreeMap<u64, Asking>,
    /// Commands to be run once changes are made, by the same number.
    after: BTreeMap<u64, (SessionId, String, Value)>,
    /// What it last offered to do in each document.
    offered: BTreeMap<BufferId, Offer>,
    /// Requests to say the rest of an action chosen.
    resolving: BTreeMap<u64, (SessionId, BufferId, i64)>,
}

/// A question a server asks, offering answers.
struct Asking {
    id: Value,
    offered: Vec<Value>,
    /// What is asked, after the server's name.
    text: String,
}

impl Asking {
    fn titles(&self) -> Vec<String> {
        let titles = self.offered.iter().filter_map(|one| one["title"].as_str());
        titles.map(str::to_owned).collect()
    }

    fn put(&self, session: SessionId, token: u64) -> Out {
        Out::Event(Event::ServerQuestion {
            session,
            token,
            text: self.text.clone(),
            titles: self.titles(),
        })
    }
}

/// What a server offered to do at a place.
struct Offer {
    /// The number of the request for it.
    asked: u64,
    /// The number of the text it was asked about, and what it then had.
    number: i64,
    versions: BTreeMap<PathBuf, Version>,
    actions: Vec<(u64, Value)>,
}

/// Which of [`FAMILIES`] an action is one of.
fn family(action: &Value) -> usize {
    let kind = action["kind"].as_str().unwrap_or_default();
    let found = FAMILIES.iter().position(|one| kind.starts_with(one.0));
    found.unwrap_or(FAMILIES.len() - 1)
}

/// What there is to say of an action besides its title: whether it is the one the
/// server would choose, and what it puts right or else how its kind goes on.
fn noted(action: &Value) -> String {
    let preferred = (action["isPreferred"] == true).then_some("preferred");
    let wrong = action["diagnostics"][0]["message"].as_str();
    let finer = action["kind"]
        .as_str()
        .and_then(|kind| kind.split_once('.'));
    let detail = wrong.or(finer.map(|(_, rest)| rest));
    let detail = detail.and_then(|detail| detail.lines().next());
    let parts: Vec<&str> = [preferred, detail].into_iter().flatten().collect();
    let note = parts.join(" · ");
    note[..note.floor_char_boundary(TITLE)].to_owned()
}

/// What an action reads.
fn titled(action: &Value) -> String {
    let title = action["title"].as_str().unwrap_or("a command");
    title[..title.floor_char_boundary(TITLE)].to_owned()
}

fn changed() -> Out {
    Out::Say("The text has changed: ask again what can be done".to_owned())
}

fn event(asker: Asker, token: u64, edit: Result<ServerEdit, String>) -> Out {
    Out::Event(Event::ServerEdit {
        session: asker.session,
        token,
        command: asker.command,
        edit,
    })
}

/// That there are no changes, and why.
pub(super) fn refused(session: SessionId, command: String, token: u64, why: String) -> Out {
    Out::Event(Event::ServerEdit {
        session,
        token,
        command,
        edit: Err(why),
    })
}

/// What is to be agreed to of changes marked with these notes: a line for each note
/// that asks it.
fn to_agree_to(notes: &Value, marked: BTreeSet<&str>) -> Vec<String> {
    let asking = marked.into_iter().map(|name| &notes[name]);
    let asking = asking.filter(|note| note["needsConfirmation"] == true);
    let lines = asking.take(CONFIRMED).map(|note| {
        let part = |name: &str| note[name].as_str().unwrap_or_default();
        let (label, about) = (part("label"), part("description"));
        let mut line = match (label.is_empty(), about.is_empty()) {
            (_, true) => label.to_owned(),
            (true, false) => about.to_owned(),
            (false, false) => format!("{label}: {about}"),
        };
        line = line.replace(['\r', '\n'], " ");
        line.truncate(line.floor_char_boundary(SAID));
        line
    });
    lines.collect()
}

/// What a client announces it takes of a server's requests about its workspace.
pub(super) fn announce(workspace: &mut Value) {
    workspace["applyEdit"] = true.into();
    workspace["workspaceEdit"] = json!({
        "documentChanges": true,
        "changeAnnotationSupport": { "groupsOnLabel": false },
        "snippetEditSupport": true,
        "resourceOperations": ["create", "rename", "delete"],
        // What was done to files before one that fails stays done.
        "failureHandling": "abort",
    });
    let told = json!({ "didCreate": true, "didRename": true, "didDelete": true,
        "willCreate": true, "willRename": true, "willDelete": true });
    workspace["fileOperations"] = told;
}

/// Whether a file is told of to a server, by the filters it registered for the
/// operation: it is, if it is under no filters at all, or one takes it.
fn filtered(filters: &Value, path: &Path) -> bool {
    let Some(all) = filters.as_array().filter(|all| !all.is_empty()) else {
        return true;
    };
    let name = path.to_string_lossy();
    // Whether it is a file or a folder is known only of what is there.
    let kind = match std::fs::metadata(path) {
        Ok(found) if found.is_dir() => Some("folder"),
        Ok(_) => Some("file"),
        Err(_) => None,
    };
    all.iter().any(|filter| {
        let pattern = &filter["pattern"];
        let scheme = filter["scheme"]
            .as_str()
            .is_none_or(|scheme| scheme == "file");
        let of_kind = match (pattern["matches"].as_str(), kind) {
            (Some(wanted), Some(kind)) => wanted == kind,
            _ => true,
        };
        let case = pattern["options"]["ignoreCase"] == true;
        let glob = pattern["glob"].as_str();
        scheme && of_kind && glob.is_some_and(|glob| glob::matches(glob, &name, case))
    })
}

/// What is said of changes to files under a root: for each of making, renaming and
/// deleting, as the protocol names it, the files it names, as far as the filters
/// registered for `will` or `did` of it take them. None are named where it is not
/// registered.
pub(super) fn notices(
    root: &Path,
    changes: &[FileChange],
    offered: &Value,
    when: &str,
) -> [(&'static str, Vec<Value>); 3] {
    let (mut made, mut renamed, mut deleted) = (Vec::new(), Vec::new(), Vec::new());
    for (was, is) in changes {
        let mut either = [was, is].into_iter().flatten();
        if !either.any(|path| path.starts_with(root)) {
            continue;
        }
        let uri = |path: &PathBuf| text::uri(path);
        let wanted = |kind: &str, paths: &[&PathBuf]| {
            let registered = &offered[format!("{when}{kind}")];
            registered.is_object()
                && paths
                    .iter()
                    .any(|path| filtered(&registered["filters"], path))
        };
        match (was, is) {
            (Some(was), Some(is)) if wanted("Rename", &[was, is]) => {
                renamed.push(json!({ "oldUri": uri(was), "newUri": uri(is) }));
            }
            (None, Some(is)) if wanted("Create", &[is]) => made.push(json!({ "uri": uri(is) })),
            (Some(was), None) if wanted("Delete", &[was]) => {
                deleted.push(json!({ "uri": uri(was) }));
            }
            _ => {}
        }
    }
    [("Create", made), ("Rename", renamed), ("Delete", deleted)]
}

impl Client {
    /// Tells the server what was done to files under its root, as far as it asks to
    /// hear of it.
    pub(super) fn files_changed(&mut self, changes: &[FileChange]) {
        let (Some(link), Some(_)) = (&mut self.link, &self.abilities) else {
            return;
        };
        let offered = &self.offers["workspace"]["fileOperations"];
        for (kind, files) in notices(&self.root, changes, offered, "did") {
            if !files.is_empty() {
                let method = format!("workspace/did{kind}Files");
                link.notify(&method, json!({ "files": files }));
            }
        }
    }

    fn asker(
        &mut self,
        session: SessionId,
        command: String,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Asker {
        Asker {
            session,
            command,
            versions: self.sent(documents),
        }
    }

    /// The versions the server has, having been sent all that was due.
    pub(super) fn sent(
        &mut self,
        documents: &BTreeMap<BufferId, Document>,
    ) -> BTreeMap<PathBuf, Version> {
        let held: Vec<BufferId> = self.documents.keys().copied().collect();
        let mut versions = BTreeMap::new();
        for buffer in held {
            if let Some(document) = documents.get(&buffer) {
                self.flush(buffer, document);
                versions.insert(document.path.clone(), document.version);
            }
        }
        versions
    }

    /// The request for what can be done at a place in a document, numbered `id`.
    pub(super) fn actions_at(
        &mut self,
        buffer: BufferId,
        offset: usize,
        documents: &BTreeMap<BufferId, Document>,
        id: u64,
    ) -> Option<Value> {
        let utf8 = self.abilities?.utf8;
        let versions = self.sent(documents);
        let document = documents.get(&buffer)?;
        let told = self.documents.get(&buffer)?;
        let at = text::position(&document.text, offset, utf8);
        // What is wrong on the line, which a server may offer to put right.
        // shortcut: its lines are those of the text it was said of; move them with
        // edits if a server is found to miss a fix after them.
        let line = at["line"].as_u64()?;
        let here = told.wrong.iter().chain(&told.pull.wrong).filter(|one| {
            let of = |end: &str| one["range"][end]["line"].as_u64();
            of("start") <= Some(line) && of("end") >= Some(line)
        });
        let params = json!({
            "textDocument": { "uri": text::uri(&document.path) },
            "range": { "start": at, "end": at },
            "context": { "diagnostics": here.collect::<Vec<_>>(), "triggerKind": 1 },
        });
        let offer = Offer {
            asked: id,
            number: told.number,
            versions,
            actions: Vec::new(),
        };
        self.edits.offered.insert(buffer, offer);
        let method = "textDocument/codeAction";
        Some(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
    }

    /// Keeps what an answer offers to do, numbering each from `last`, and gives the
    /// numbers with what each reads.
    pub(super) fn offer(&mut self, id: u64, result: &Value, last: &mut u64) -> Vec<ServerOffer> {
        let mut offers = self.edits.offered.values_mut();
        let Some(offer) = offers.find(|offer| offer.asked == id) else {
            return Vec::new();
        };
        let all = result.as_array().map(Vec::as_slice).unwrap_or_default();
        let mut able: Vec<&Value> = all
            .iter()
            .filter(|one| one["title"].is_string() && one.get("disabled").is_none())
            .collect();
        // Those of a kind go together, the one it would choose before the others.
        able.sort_by_key(|one| (family(one), one["isPreferred"] != true));
        offer.actions = Vec::new();
        let mut read = Vec::new();
        for one in able.into_iter().take(ACTIONS) {
            *last += 1;
            let title = one["title"].as_str().unwrap_or_default();
            let title = title.lines().next().unwrap_or_default();
            read.push(ServerOffer {
                key: *last,
                title: title[..title.floor_char_boundary(TITLE)].to_owned(),
                kind: FAMILIES[family(one)].1,
                note: noted(one),
            });
            offer.actions.push((*last, one.clone()));
        }
        read
    }

    /// Does what was offered under a number, if it was this server that offered it,
    /// numbering what is asked of it from `last`.
    pub(super) fn run_action(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        key: u64,
        documents: &BTreeMap<BufferId, Document>,
        last: &mut u64,
    ) -> Option<Option<Out>> {
        let offer = self.edits.offered.get(&buffer)?;
        let (_, action) = offer.actions.iter().find(|(known, _)| *known == key)?;
        let action = action.clone();
        let number = offer.number;
        let current = self.documents.get(&buffer).map(|told| told.number);
        if current != Some(number) {
            return Some(Some(changed()));
        }
        // A command alone names itself with a string.
        let bare = action["command"].is_string();
        let resolves = self.abilities.is_some_and(|all| all.actions == Some(true));
        if !bare && resolves && action.get("edit").is_none() {
            *last += 1;
            let id = SHUTDOWN + *last;
            if let Some(link) = &mut self.link {
                let method = "codeAction/resolve";
                link.send(
                    &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": action }),
                );
                self.edits.resolving.insert(id, (session, buffer, number));
            }
            return Some(None);
        }
        Some(self.carry_out(session, buffer, &action, documents, last))
    }

    /// What the rest of an action, asked for when it was chosen, comes to.
    pub(super) fn resolved(
        &mut self,
        id: u64,
        message: &Value,
        documents: &BTreeMap<BufferId, Document>,
        last: &mut u64,
    ) -> Option<Option<Out>> {
        let (session, buffer, number) = self.edits.resolving.remove(&id)?;
        if self.documents.get(&buffer).map(|told| told.number) != Some(number) {
            return Some(Some(changed()));
        }
        if let Some(error) = message.get("error") {
            let why = error["message"].as_str().unwrap_or("no reason given");
            let name = &self.server.name;
            return Some(Some(Out::Say(format!("{name}: {why}"))));
        }
        Some(self.carry_out(session, buffer, &message["result"], documents, last))
    }

    /// Makes an action's changes and then runs its command, whichever it has.
    fn carry_out(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        action: &Value,
        documents: &BTreeMap<BufferId, Document>,
        last: &mut u64,
    ) -> Option<Out> {
        let command = match &action["command"] {
            Value::String(_) => Some(action),
            Value::Object(_) => Some(&action["command"]),
            _ => None,
        };
        // A command the server does not list is one a client is to carry out.
        if let Some(command) = command {
            let named = command["command"].as_str().unwrap_or_default();
            if !self.executable.iter().any(|known| known == named) {
                let name = &self.server.name;
                return Some(Out::Say(format!(
                    "That is for the editor to carry out, which Vyne cannot yet: {name} does not run it"
                )));
            }
        }
        let command = command.map(|command| {
            let mut params = json!({ "command": command["command"] });
            if let Some(arguments) = command.get("arguments") {
                params["arguments"] = arguments.clone();
            }
            params
        });
        *last += 1;
        let token = SHUTDOWN + *last;
        match (action.get("edit"), command) {
            (Some(edit), command) => {
                let versions = self.edits.offered.get(&buffer)?.versions.clone();
                let asker = Asker {
                    session,
                    command: "code-actions".to_owned(),
                    versions,
                };
                let read = self.read_edit(edit, &asker.versions, documents);
                if let (Ok(_), Some(command)) = (&read, command) {
                    self.edits
                        .after
                        .insert(token, (session, titled(action), command));
                }
                Some(event(asker, token, read))
            }
            (None, Some(command)) => {
                let title = titled(action);
                self.execute(session, title, "code-actions", command, documents, token);
                None
            }
            (None, None) => Some(Out::Say("That does nothing".to_owned())),
        }
    }

    /// Asks the server to work out changes to a document, numbering the request
    /// `id`. Says whether it does that.
    pub(super) fn ask_rewrite(
        &mut self,
        again: &Again,
        documents: &BTreeMap<BufferId, Document>,
        id: u64,
    ) -> bool {
        let (buffer, ask) = (again.buffer, &again.ask);
        let (Some(abilities), Some(document)) = (self.abilities, documents.get(&buffer)) else {
            return false;
        };
        let offered = match ask {
            Rewriting::Rename { .. } => abilities.renames.is_some(),
            Rewriting::Format { range: None, .. } => abilities.formats,
            Rewriting::Format { .. } => abilities.formats_ranges,
        };
        if !offered || self.link.is_none() {
            return false;
        }
        let asker = self.asker(again.session, again.command.clone(), documents);
        let at = |offset| text::position(&document.text, offset, abilities.utf8);
        let named = json!({ "uri": text::uri(&document.path) });
        let mut params = json!({ "textDocument": named });
        let (method, format) = match ask {
            Rewriting::Rename { offset, name } => {
                params["position"] = at(*offset);
                params["newName"] = name.as_str().into();
                ("textDocument/rename", None)
            }
            Rewriting::Format {
                range,
                tab_size,
                spaces,
            } => {
                params["options"] = json!({ "tabSize": tab_size, "insertSpaces": spaces });
                let method = match range {
                    Some(range) => {
                        params["range"] = json!({ "start": at(range.start), "end": at(range.end) });
                        "textDocument/rangeFormatting"
                    }
                    None => "textDocument/formatting",
                };
                (method, Some(document.path.clone()))
            }
        };
        let Some(link) = &mut self.link else {
            return false;
        };
        link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let again = again.clone();
        let pending = Pending {
            asker,
            format,
            again,
        };
        self.edits.asked.insert(id, pending);
        true
    }

    /// Whether it has been asked to lay text out and has not answered.
    pub(super) fn formatting(&self) -> bool {
        let mut asked = self.edits.asked.values();
        asked.any(|pending| pending.format.is_some())
    }

    /// What was asked by a request, if its answer is that there is nothing to
    /// change: another server of the document may do what this one does not, as
    /// Vue's lays out what TypeScript's leaves alone.
    pub(super) fn left_to_others(&self, id: u64, message: &Value) -> Option<Again> {
        let result = &message["result"];
        let nothing = result.is_null() || result.as_array().is_some_and(Vec::is_empty);
        let nothing = nothing && message.get("error").is_none();
        let pending = self.edits.asked.get(&id).filter(|_| nothing)?;
        Some(pending.again.clone())
    }

    /// Lets go of a request that another server has been asked in place of.
    pub(super) fn leave(&mut self, id: u64) {
        self.edits.asked.remove(&id);
    }

    /// What an answer to a request for changes comes to, if it is one.
    pub(super) fn rewritten(
        &mut self,
        id: u64,
        message: &Value,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Option<Out> {
        let Pending { asker, format, .. } = self.edits.asked.remove(&id)?;
        let edit = match message.get("error") {
            Some(error) => {
                let why = error["message"].as_str().unwrap_or("no reason given");
                Err(format!("{}: {why}", self.server.name))
            }
            None => {
                let result = &message["result"];
                let whole = match &format {
                    // No changes to make is also said as nothing.
                    Some(path) if result.is_array() => {
                        let mut changes = serde_json::Map::new();
                        let uri = text::uri(path);
                        changes.insert(uri, result.clone());
                        json!({ "changes": changes })
                    }
                    _ => result.clone(),
                };
                self.read_edit(&whole, &asker.versions, documents)
            }
        };
        Some(event(asker, id, edit))
    }

    /// Has the server carry out a command for someone, numbering the request `id`.
    /// `title` is what the user knows it by, to say that it failed.
    pub(super) fn execute(
        &mut self,
        session: SessionId,
        title: String,
        command: &str,
        params: Value,
        documents: &BTreeMap<BufferId, Document>,
        id: u64,
    ) {
        let asker = self.asker(session, command.to_owned(), documents);
        self.edits.running = Some((asker, Instant::now()));
        if let Some(link) = &mut self.link {
            let method = "workspace/executeCommand";
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            self.lensing.insert(id, lens::Pending::Run(title));
        }
    }

    /// Takes a server's `workspace/applyEdit`, which is answered once the editor
    /// has made the changes. Gives what the editor is to be told, numbered `token`.
    pub(super) fn apply_asked(
        &mut self,
        id: Value,
        params: &Value,
        documents: &BTreeMap<BufferId, Document>,
        token: u64,
    ) -> Option<Out> {
        let running = self.edits.running.as_ref();
        let asker = running
            .filter(|(_, since)| since.elapsed() < RUNNING)
            .map(|(asker, _)| asker.clone());
        let Some(asker) = asker else {
            // Nothing is changed that nobody asked to have changed.
            self.answer_applied(id, Some("no command of a user's is running"));
            return None;
        };
        match self.read_edit(&params["edit"], &asker.versions, documents) {
            Ok(edit) => {
                self.edits.applying.insert(token, id);
                Some(event(asker, token, Ok(edit)))
            }
            Err(why) => {
                self.answer_applied(id, Some(&why));
                Some(event(asker, token, Err(why)))
            }
        }
    }

    /// Takes a server's `window/showDocument`. Only a file is shown, in Vyne, and
    /// only to whoever's command is running. Gives who that is, where to go, and
    /// whether the server counts in UTF-8.
    // shortcut: answered before the file is read, and `takeFocus` is not heeded.
    pub(super) fn show_asked(
        &mut self,
        id: Value,
        params: &Value,
    ) -> Option<(SessionId, ask::Found, bool)> {
        let running = self.edits.running.as_ref();
        let asker = running.filter(|(_, since)| since.elapsed() < RUNNING);
        let start = json!({ "start": { "line": 0, "character": 0 } });
        let range = match params.get("selection") {
            Some(selection) => selection,
            None => &start,
        };
        let place = ask::found(&json!({ "uri": params["uri"], "range": range })).pop();
        let shown = asker
            .zip(place)
            .filter(|_| params["external"] != true)
            .map(|((asker, _), place)| (asker.session, place));
        if let Some(link) = &mut self.link {
            let result = json!({ "success": shown.is_some() });
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        }
        let utf8 = self.abilities.as_ref().is_some_and(|does| does.utf8);
        shown.map(|(session, place)| (session, place, utf8))
    }

    /// Takes a server's `window/showMessageRequest`, if it offers something, under
    /// the number `token`: whoever's command is running is asked, and otherwise it
    /// is said, to be answered later. Nothing, if it is only to be read.
    pub(super) fn question_asked(&mut self, id: &Value, params: &Value, token: u64) -> Option<Out> {
        let offered = params["actions"].as_array()?;
        let asking = Asking {
            id: id.clone(),
            offered: offered.clone(),
            text: {
                let message = params["message"].as_str().unwrap_or_default();
                let first = message.lines().next().unwrap_or_default();
                format!("{}: {first}", self.server.name)
            },
        };
        if asking.titles().is_empty() {
            return None;
        }
        let running = self.edits.running.as_ref();
        let running = running.filter(|(_, since)| since.elapsed() < RUNNING);
        let out = match running {
            Some((asker, _)) => asking.put(asker.session, token),
            None => self.aloud(format!("{} (M-x answer-language-server)", asking.text)),
        };
        self.edits.asking.insert(token, asking);
        // The oldest is told that nothing was chosen, to make room.
        while self.edits.asking.len() > ASKING {
            let Some(&oldest) = self.edits.asking.keys().next() else {
                break;
            };
            self.chose(oldest, None);
        }
        Some(out)
    }

    /// Puts the latest of its questions yet to be answered to a session.
    pub(super) fn waiting_question(&self, session: SessionId) -> Option<Out> {
        let latest = self.edits.asking.iter().next_back();
        latest.map(|(&token, asking)| asking.put(session, token))
    }

    /// Answers the question of this number, if it was this server's, with what was
    /// chosen of what it offered.
    pub(super) fn chose(&mut self, token: u64, title: Option<&str>) {
        let Some(Asking { id, offered, .. }) = self.edits.asking.remove(&token) else {
            return;
        };
        let chosen = title.and_then(|title| {
            let mut all = offered.into_iter();
            all.find(|one| one["title"] == title)
        });
        if let Some(link) = &mut self.link {
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "result": chosen }));
        }
    }

    fn answer_applied(&mut self, id: Value, failed: Option<&str>) {
        let mut result = json!({ "applied": failed.is_none() });
        if let Some(why) = failed {
            result["failureReason"] = why.into();
        }
        if let Some(link) = &mut self.link {
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        }
    }

    /// Tells the server what came of changes it asked for, if these were its, and
    /// runs what was to follow changes made, numbering the request `id`.
    pub(super) fn edited(
        &mut self,
        token: u64,
        failed: Option<&str>,
        documents: &BTreeMap<BufferId, Document>,
        id: u64,
    ) {
        if let Some(asked) = self.edits.applying.remove(&token) {
            self.answer_applied(asked, failed);
        }
        if let Some((session, title, command)) = self.edits.after.remove(&token)
            && failed.is_none()
        {
            self.execute(session, title, "code-actions", command, documents, id);
        }
    }

    /// Gives up on the requests for changes of a process that has stopped.
    pub(super) fn abandon_edits(&mut self, why: &str) -> Vec<Out> {
        let edits = std::mem::take(&mut self.edits);
        let asked = edits.asked.into_iter();
        asked
            .map(|(id, pending)| event(pending.asker, id, Err(why.to_owned())))
            .collect()
    }

    /// The changes a `WorkspaceEdit` asks for. Nothing, if it asks for none.
    pub(super) fn read_edit(
        &self,
        said: &Value,
        versions: &BTreeMap<PathBuf, Version>,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Result<ServerEdit, String> {
        let utf8 = self.abilities.is_some_and(|all| all.utf8);
        let named = |uri: &Value| {
            let path = uri.as_str().and_then(text::path);
            path.ok_or("it changes something that is not a file")
        };
        let mut listed: Vec<(PathBuf, Option<i64>, &Value)> = Vec::new();
        let mut operations = Vec::new();
        // The notes that changes are marked with.
        let mut marked: BTreeSet<&str> = BTreeSet::new();
        if let Some(changes) = said["documentChanges"].as_array() {
            let operating = changes.iter().any(|one| one.get("kind").is_some());
            // What a file is called by now, and what it was called before; and the
            // names that a renaming that may be skipped is to.
            let mut moved: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
            let mut unsure: BTreeSet<PathBuf> = BTreeSet::new();
            for one in changes {
                let flag = |name: &str| one["options"][name] == true;
                let file = |uri: &Value| self.operated(&named(uri)?);
                let operation = match one["kind"].as_str() {
                    None => {
                        let document = &one["textDocument"];
                        let mut path = named(&document["uri"])?;
                        // Compared with the paths of operations, which hold no links.
                        if operating {
                            path = canonical(&path).map_err(|error| error.to_string())?;
                        }
                        if unsure.contains(&path) {
                            return Err("it changes a file that may not be renamed".to_owned());
                        }
                        let path = moved.get(&path).cloned().unwrap_or(path);
                        let number = document["version"].as_i64();
                        listed.push((path, number, &one["edits"]));
                        continue;
                    }
                    Some("create") => FileOperation::Create {
                        path: file(&one["uri"])?,
                        overwrite: flag("overwrite"),
                        ignore_if_exists: flag("ignoreIfExists"),
                    },
                    Some("rename") => {
                        let (from, to) = (file(&one["oldUri"])?, file(&one["newUri"])?);
                        let before = moved.remove(&from).unwrap_or_else(|| from.clone());
                        if flag("ignoreIfExists") && !flag("overwrite") {
                            unsure.insert(to.clone());
                        }
                        moved.insert(to.clone(), before);
                        FileOperation::Rename {
                            from,
                            to,
                            overwrite: flag("overwrite"),
                            ignore_if_exists: flag("ignoreIfExists"),
                        }
                    }
                    Some("delete") => FileOperation::Delete {
                        path: file(&one["uri"])?,
                        recursive: flag("recursive"),
                        ignore_if_not_exists: flag("ignoreIfNotExists"),
                    },
                    Some(_) => return Err("it asks for something Vyne does not know".to_owned()),
                };
                marked.extend(one["annotationId"].as_str());
                operations.push(operation);
            }
        } else if let Some(changes) = said["changes"].as_object() {
            for (uri, edits) in changes {
                let path = text::path(uri).ok_or("it changes something that is not a file")?;
                listed.push((path, None, edits));
            }
        }
        if listed.len() + operations.len() > FILES {
            return Err("it changes too many files".to_owned());
        }
        let (mut changes, mut bytes) = (0, 0);
        let mut files = Vec::new();
        for (path, number, edits) in listed {
            let version = match number {
                Some(number) => self.numbered(&path, number, documents)?,
                None => versions.get(&path).copied(),
            };
            let edits = edits.as_array().ok_or("it lists no changes for a file")?;
            changes += edits.len();
            if changes > CHANGES {
                return Err("it makes too many changes".to_owned());
            }
            let notes = edits
                .iter()
                .filter_map(|edit| edit["annotationId"].as_str());
            marked.extend(notes);
            let edits = edits.iter().map(|edit| {
                // A snippet goes in as its text, with its lines as they are written.
                // shortcut: nothing is selected after it: carry its first place to
                // the editor when a server is found to send these.
                let new = match edit["snippet"]["value"].as_str() {
                    Some(source) => expand_snippet(source, "", BYTES).map(|(text, _)| text),
                    None => edit["newText"].as_str().map(str::to_owned),
                };
                let new = new.ok_or("it holds a change that cannot be read")?;
                bytes += new.len();
                let range = &edit["range"];
                let start = place(&range["start"]);
                let end = place(&range["end"]);
                let (Some(start), Some(end)) = (start, end) else {
                    return Err("it holds a change that cannot be read");
                };
                let text = new.replace("\r\n", "\n");
                Ok(TextEdit { start, end, text })
            });
            let edits = edits.collect::<Result<Vec<_>, _>>()?;
            if bytes > BYTES {
                return Err("it puts in too much text".to_owned());
            }
            if !edits.is_empty() {
                files.push(FileEdit {
                    path,
                    version,
                    edits,
                });
            }
        }
        Ok(ServerEdit {
            confirm: to_agree_to(&said["changeAnnotations"], marked),
            files,
            operations,
            utf8,
        })
    }

    /// The path of a file a server asks to have made, moved or deleted, without links
    /// in its directories. It has to be within the project the server was started
    /// for: what a server says is not to reach further.
    fn operated(&self, path: &Path) -> Result<PathBuf, String> {
        let root = canonical(&self.root).map_err(|error| error.to_string())?;
        let outside = || format!("it would change files outside {}", root.display());
        // The last part is what is named, be it a link.
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(outside());
        };
        if path.components().any(|part| part == Component::ParentDir) {
            return Err(outside());
        }
        let parent = canonical(parent).map_err(|error| error.to_string())?;
        let path = parent.join(name);
        match path.starts_with(&root) && path != root {
            true => Ok(path),
            false => Err(outside()),
        }
    }

    /// The buffer's version of the text of a number, which is to be the last the
    /// server was sent. A file it was sent no text of has none, and `gopls` says 0 of
    /// such a one: the editor then changes it only if it has no unsaved changes.
    fn numbered(
        &self,
        path: &Path,
        number: i64,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Result<Option<Version>, String> {
        let told = self.documents.iter().find(|(buffer, _)| {
            let document = documents.get(buffer);
            document.is_some_and(|document| document.path == path)
        });
        if told.is_none() && number == 0 {
            return Ok(None);
        }
        let sent = told.and_then(|(_, told)| told.texts.back());
        let current = sent.filter(|(sent, ..)| *sent == number);
        let version = current.map(|&(_, version, _)| Some(version));
        version.ok_or_else(|| "it was worked out from an earlier text".to_owned())
    }
}

fn place(said: &Value) -> Option<(usize, usize)> {
    let number = |name: &str| usize::try_from(said.get(name)?.as_u64()?).ok();
    Some((number("line")?, number("character")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(offered: &Value, changes: &[FileChange]) -> Vec<(&'static str, usize)> {
        let all = notices(Path::new("/p"), changes, offered, "will");
        all.into_iter()
            .map(|(kind, files)| (kind, files.len()))
            .collect()
    }

    fn at(path: &str) -> Option<PathBuf> {
        Some(PathBuf::from(path))
    }

    #[test]
    fn a_mixed_listing_is_told_by_kind_and_only_where_registered() {
        let offered = json!({ "willRename": { "filters": [] }, "willDelete": {} });
        let changes = [
            (at("/p/a.rs"), at("/p/b.rs")),
            (at("/p/c.rs"), None),
            (None, at("/p/d.rs")),
            (at("/elsewhere/e.rs"), None),
        ];
        let all = told(&offered, &changes);
        assert_eq!(all, [("Create", 0), ("Rename", 1), ("Delete", 1)]);
    }

    #[test]
    fn filters_take_the_files_whose_paths_they_match() {
        let filters = |one: Value| json!({ "willDelete": { "filters": [one] } });
        let gone = [(at("/p/src/a.rs"), None), (at("/p/Cargo.toml"), None)];
        let rs = filters(json!({ "pattern": { "glob": "**/*.rs" } }));
        assert_eq!(told(&rs, &gone)[2], ("Delete", 1));
        // Case counts unless it is told not to.
        let big = filters(json!({ "pattern": { "glob": "**/*.RS" } }));
        assert_eq!(told(&big, &gone)[2], ("Delete", 0));
        let loose = json!({ "pattern": { "glob": "**/*.RS", "options": { "ignoreCase": true } } });
        assert_eq!(told(&filters(loose), &gone)[2], ("Delete", 1));
        // Another scheme is not of files.
        let other = filters(json!({ "scheme": "ssh", "pattern": { "glob": "**" } }));
        assert_eq!(told(&other, &gone)[2], ("Delete", 0));
        let file = filters(json!({ "scheme": "file", "pattern": { "glob": "**" } }));
        assert_eq!(told(&file, &gone)[2], ("Delete", 2));
    }

    #[test]
    fn a_file_or_a_folder_is_asked_for_by_what_is_there() {
        let folder = std::env::temp_dir();
        let root = folder.parent().unwrap_or(&folder);
        let (glob, here) = ("**", Some(folder.clone()));
        let of = |kind: &str| {
            let one = json!({ "pattern": { "glob": glob, "matches": kind } });
            let offered = json!({ "willDelete": { "filters": [one] } });
            let all = notices(root, &[(here.clone(), None)], &offered, "will");
            all[2].1.len()
        };
        assert_eq!((of("folder"), of("file")), (1, 0));
    }
}
