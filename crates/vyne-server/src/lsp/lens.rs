//! Code lenses: what a server offers beside a line, and running one.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{BufferId, Event, Lens, SessionId, Text, Version};

use super::{Client, Document, Out, SHUTDOWN, Told, ask, text};

/// How long a text is left alone before its lenses are asked for.
const QUIET: Duration = Duration::from_millis(500);
/// The most lenses kept of a document, and the most that are resolved.
const KEPT: usize = 500;
const RESOLVED: usize = 200;
/// The most bytes kept of what a lens reads.
const TITLE: usize = 120;
/// The error of a server whose text changed under a request, as rust-analyzer's does
/// while it loads, and how often lenses are asked for again after it.
const MODIFIED: i64 = -32801;
const AGAIN: u8 = 10;
/// The commands a client is to carry out that Vyne does: listing places, which are
/// the third argument.
const SHOWING: [&str; 2] = [
    "rust-analyzer.showReferences",
    "editor.action.showReferences",
];
/// The command of the lenses that run a program, which is the client's to start.
const RUN: &str = "rust-analyzer.runSingle";

/// What came of running a lens.
pub(super) enum Ran {
    /// It was asked of the server, or there is something to say.
    Done(Option<Out>),
    /// A program is to be run: this is what the command that runs it is given.
    Run(Vec<String>),
    /// These places are to be shown, their positions in UTF-8 if so said.
    Show(Vec<ask::Found>, bool),
}

/// What a client announces to `rust-analyzer` of the commands it carries out: it
/// offers a lens only to one that names its command.
pub(super) fn announce() -> Value {
    let carried: Vec<_> = SHOWING.into_iter().chain([RUN]).collect();
    json!({ "commands": { "commands": carried } })
}

/// What running what `rust-analyzer` says takes: that it is a run, the directory,
/// the command line to show, and the words to start, those that set its environment
/// first. None if it cannot be read.
fn runnable(said: &Value, root: &Path) -> Option<Vec<String>> {
    let args = &said["args"];
    let words = |name: &str| match &args[name] {
        Value::Null => Some(Vec::new()),
        all => {
            let all = all.as_array()?.iter();
            all.map(|one| one.as_str().map(str::to_owned)).collect()
        }
    };
    let program: Vec<String> = match said["kind"].as_str()? {
        "cargo" => {
            let cargo = args["overrideCargo"].as_str().unwrap_or("cargo");
            let mut program = vec![cargo.to_owned()];
            program.extend(words("cargoArgs")?);
            program.extend(words("cargoExtraArgs")?);
            let rest = words("executableArgs")?;
            if !rest.is_empty() {
                program.push("--".to_owned());
                program.extend(rest);
            }
            program
        }
        "shell" => {
            let mut program = vec![args["program"].as_str()?.to_owned()];
            program.extend(words("args")?);
            program
        }
        _ => return None,
    };
    // `env` takes a first word with `=` in it to set a variable.
    if program[0].contains('=') {
        return None;
    }
    let (mut run, mut shown) = (Vec::new(), Vec::new());
    for (name, value) in args["environment"].as_object().into_iter().flatten() {
        let named = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if name.is_empty() || !name.chars().all(named) {
            return None;
        }
        let value = value.as_str()?;
        run.push(format!("{name}={value}"));
        shown.push(format!("{name}={}", quoted(value)));
    }
    shown.extend(program.iter().map(|word| quoted(word)));
    run.extend(program);
    let directory = args["cwd"].as_str().or(args["workspaceRoot"].as_str());
    let directory = directory.map_or_else(|| root.display().to_string(), str::to_owned);
    let mut told = vec!["run".to_owned(), directory, shown.join(" ")];
    told.extend(run);
    Some(told)
}

/// A word as a shell reads it back, since the line shown can be run again by one.
fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:,+@%=".contains(c);
    match !word.is_empty() && word.chars().all(plain) {
        true => word.to_owned(),
        false => format!("'{}'", word.replace('\'', "'\\''")),
    }
}

/// What a server offers for a document, in the text of one number.
#[derive(Default)]
pub(super) struct Lenses {
    /// When they are next to be asked for.
    pub(super) due: Option<Instant>,
    /// The number of the text they were found in.
    number: i64,
    found: Vec<Found>,
    /// How many are still being resolved.
    unresolved: usize,
    /// How often they have been asked for again since the text was last changed.
    again: u8,
}

struct Found {
    key: u64,
    /// The lens as the server gave it, and resolved if it was.
    said: Value,
}

/// A request about lenses that a server has yet to answer.
pub(super) enum Pending {
    List(BufferId, i64),
    /// By the key of the lens, which one listed again does not have.
    Resolve(BufferId, i64, u64),
    Run(String),
}

impl Lenses {
    pub(super) fn soon(&mut self) {
        self.again = 0;
        self.due = Some(Instant::now() + QUIET);
    }

    /// Has them asked for once more if a server says it could not answer, waiting
    /// longer each time.
    fn failed(&mut self, message: &Value) {
        let modified = message["error"]["code"].as_i64() == Some(MODIFIED);
        if modified && self.due.is_none() && self.again < AGAIN {
            self.again += 1;
            self.due = Some(Instant::now() + QUIET * u32::from(self.again));
        }
    }
}

fn title(said: &Value) -> Option<&str> {
    let title = said["command"]["title"].as_str()?;
    let title = &title[..title.floor_char_boundary(TITLE)];
    (!title.is_empty()).then_some(title)
}

impl Client {
    fn send_numbered(&mut self, id: u64, method: &str, params: Value, pending: Pending) {
        if let Some(link) = &mut self.link {
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            self.lensing.insert(id, pending);
        }
    }

    /// Asks for the lenses of the documents whose time has come, numbering the
    /// requests from `last`.
    pub(super) fn ask_lenses(
        &mut self,
        now: Instant,
        last: &mut u64,
        path: impl Fn(BufferId) -> Option<std::path::PathBuf>,
    ) {
        let offered = self.abilities.is_some_and(|all| all.lenses.is_some());
        let mut due = Vec::new();
        for (&buffer, told) in &mut self.documents {
            if told.lenses.due.is_some_and(|due| due <= now) {
                told.lenses.due = None;
                if offered && !told.texts.is_empty() {
                    due.push((buffer, told.number));
                }
            }
        }
        for (buffer, number) in due {
            let Some(path) = path(buffer) else {
                continue;
            };
            *last += 1;
            let params = json!({ "textDocument": { "uri": text::uri(&path) } });
            let pending = Pending::List(buffer, number);
            self.send_numbered(SHUTDOWN + *last, "textDocument/codeLens", params, pending);
        }
    }

    /// Takes a server's answer to a request about lenses, and gives what is to be
    /// done about it.
    pub(super) fn lensed(
        &mut self,
        pending: Pending,
        message: &Value,
        last: &mut u64,
    ) -> Option<Out> {
        let result = message.get("result");
        match pending {
            Pending::Run(title) => {
                let error = message.get("error")?;
                let why = error["message"].as_str().unwrap_or("no reason given");
                let name = &self.server.name;
                Some(Out::Say(format!("{name} did not run {title}: {why}")))
            }
            Pending::List(buffer, number) => {
                let resolves = self.abilities?.lenses?;
                let told = self.documents.get_mut(&buffer)?;
                // Of a text that has since changed, others are due.
                if told.number != number {
                    return None;
                }
                told.lenses.failed(message);
                let all = result?.as_array()?;
                let found = all.iter().take(KEPT).map(|said| {
                    *last += 1;
                    let said = said.clone();
                    Found { key: *last, said }
                });
                told.lenses.found = found.collect();
                told.lenses.number = number;
                let bare = told.lenses.found.iter();
                let bare = bare.filter(|one| resolves && title(&one.said).is_none());
                let bare: Vec<_> = bare
                    .take(RESOLVED)
                    .map(|one| (one.key, one.said.clone()))
                    .collect();
                told.lenses.unresolved = bare.len();
                if bare.is_empty() {
                    return self.offering(buffer);
                }
                for (key, said) in bare {
                    *last += 1;
                    let pending = Pending::Resolve(buffer, number, key);
                    self.send_numbered(SHUTDOWN + *last, "codeLens/resolve", said, pending);
                }
                None
            }
            Pending::Resolve(buffer, number, key) => {
                let told = self.documents.get_mut(&buffer)?;
                if told.lenses.number != number || told.lenses.unresolved == 0 {
                    return None;
                }
                let one = told.lenses.found.iter_mut().find(|one| one.key == key)?;
                if let Some(said) = result.filter(|said| said.is_object()) {
                    one.said = said.clone();
                }
                told.lenses.unresolved -= 1;
                if told.number == number {
                    told.lenses.failed(message);
                }
                match told.lenses.unresolved {
                    0 => self.offering(buffer),
                    _ => None,
                }
            }
        }
    }

    /// Tells the editor of the lenses of a document that can be read.
    fn offering(&self, buffer: BufferId) -> Option<Out> {
        let utf8 = self.abilities?.utf8;
        let told: &Told = self.documents.get(&buffer)?;
        let mut sent = told.texts.iter();
        let (_, version, read) = sent.find(|(number, ..)| *number == told.lenses.number)?;
        let lenses = told.lenses.found.iter().filter_map(|one| {
            let offset = placed(&one.said, read, utf8)?;
            let title = title(&one.said)?.to_owned();
            let key = one.key;
            Some(Lens { offset, title, key })
        });
        Some(self.offered(buffer, *version, lenses.collect()))
    }

    pub(super) fn offered(&self, buffer: BufferId, version: Version, lenses: Vec<Lens>) -> Out {
        Out::Event(Event::CodeLenses {
            buffer,
            server: self.server.name.clone(),
            version,
            lenses,
        })
    }

    /// Has the server carry out a lens's command. None if the lens is not one of
    /// this server's.
    pub(super) fn run_lens(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        key: u64,
        documents: &BTreeMap<BufferId, Document>,
        id: u64,
    ) -> Option<Ran> {
        let told = self.documents.get(&buffer)?;
        let one = told.lenses.found.iter().find(|one| one.key == key)?;
        // Its arguments say where things were in the text it was found in.
        if told.lenses.number != told.number {
            let text = "the text has changed: wait for the code lens to be brought up to date";
            return Some(Ran::Done(Some(Out::Say(text.to_owned()))));
        }
        let command = &one.said["command"];
        let named = command["command"].as_str().unwrap_or_default();
        let title = title(&one.said).unwrap_or(named).to_owned();
        // A command the server does not list is one a client is to carry out.
        if !self.executable.iter().any(|known| known == named) {
            if SHOWING.contains(&named) {
                let utf8 = self.abilities.is_some_and(|abilities| abilities.utf8);
                let places = ask::found(&command["arguments"][2]);
                return Some(Ran::Show(places, utf8));
            }
            if named == RUN
                && let Some(told) = runnable(&command["arguments"][0], &self.root)
            {
                return Some(Ran::Run(told));
            }
            let name = &self.server.name;
            return Some(Ran::Done(Some(Out::Say(format!(
                "{title} is for the editor to carry out, which Vyne cannot yet: {name} does not run it"
            )))));
        }
        let mut params = json!({ "command": named });
        if let Some(arguments) = command.get("arguments") {
            params["arguments"] = arguments.clone();
        }
        self.execute(session, title, "run-code-lens", params, documents, id);
        Some(Ran::Done(None))
    }
}

fn placed(said: &Value, read: &Text, utf8: bool) -> Option<usize> {
    text::offset(read, &said["range"]["start"], utf8)
}
