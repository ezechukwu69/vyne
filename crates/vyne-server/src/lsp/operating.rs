//! Renaming and deleting files: what a server is asked before it is done, and the
//! changes it may make first, such as to the lines that import a file. What waits
//! always goes on, in a short while at the latest where a server is silent.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{BufferId, Event, FileChange, ServerEdit, SessionId, Version};

use super::{Out, SHUTDOWN, Servers, edit};

/// How long files wait for a server's changes.
const ASKING: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Operations {
    waiting: Vec<Waiting>,
    /// Those whose changes the editor is making, by the number it knows them by.
    editing: BTreeMap<u64, Then>,
}

/// What a server is to be asked: which, of the clients, by its place, about which
/// kind of change, and the files.
type Ask = (usize, &'static str, Vec<Value>);

/// The command to run once the servers have had their say.
struct Then {
    session: SessionId,
    command: String,
    data: Vec<String>,
    /// Those still to be asked, one after another so that each one's changes are to
    /// the texts as the one before left them.
    todo: VecDeque<Ask>,
    /// What was said of the changes of those asked so far.
    said: String,
}

impl Then {
    /// Has it run.
    fn go(self) -> Out {
        let first = ["asked".to_owned(), self.said];
        Out::Event(Event::TaskFinished {
            session: self.session,
            command: self.command,
            name: "language servers".to_owned(),
            result: Ok(first.into_iter().chain(self.data).collect()),
        })
    }
}

struct Waiting {
    /// The number the server was asked with, and of its process.
    id: u64,
    link: u64,
    /// The buffers' versions of the texts it had when it was asked.
    versions: BTreeMap<std::path::PathBuf, Version>,
    until: Instant,
    then: Then,
}

fn without(why: &str) -> String {
    format!("; without the language server's changes: {why}")
}

impl Operations {
    pub(super) fn until(&self) -> Option<Instant> {
        self.waiting.iter().map(|one| one.until).min()
    }
}

impl Servers {
    /// Asks the servers what they would change before files are renamed or deleted:
    /// each that offers it, about each kind of change it has files for, in turn.
    pub(super) fn files_will_change(
        &mut self,
        session: SessionId,
        changes: &[FileChange],
        command: String,
        data: Vec<String>,
    ) -> Vec<Out> {
        let mut todo = VecDeque::new();
        for (index, client) in self.clients.iter().enumerate() {
            if client.abilities.is_none() || client.link.is_none() {
                continue;
            }
            let offered = &client.offers["workspace"]["fileOperations"];
            for (kind, files) in edit::notices(&client.root, changes, offered, "will") {
                if !files.is_empty() {
                    todo.push_back((index, kind, files));
                }
            }
        }
        let then = Then {
            session,
            command,
            data,
            todo,
            said: String::new(),
        };
        self.ask_next(then, String::new())
    }

    /// Asks the next that is to be, having been told `said` of the one before, or runs
    /// the command if there are no more.
    fn ask_next(&mut self, mut then: Then, said: String) -> Vec<Out> {
        then.said.push_str(&said);
        while let Some((index, kind, files)) = then.todo.pop_front() {
            let Some(client) = self.clients.get_mut(index) else {
                continue;
            };
            // Its changes are to the texts as they are now.
            let open: Vec<BufferId> = client.documents.keys().copied().collect();
            for buffer in open {
                if let Some(document) = self.documents.get(&buffer) {
                    client.flush(buffer, document);
                }
            }
            let versions = client.sent(&self.documents);
            let Some(link) = &mut client.link else {
                continue;
            };
            self.last += 1;
            let id = SHUTDOWN + self.last;
            link.send(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": format!("workspace/will{kind}Files"),
                "params": { "files": files },
            }));
            self.operations.waiting.push(Waiting {
                id,
                link: link.id,
                versions,
                until: Instant::now() + ASKING,
                then,
            });
            return Vec::new();
        }
        vec![then.go()]
    }

    /// Takes the answer of the server at a place among them, if it is to a question
    /// about files.
    pub(super) fn would_operate(
        &mut self,
        index: usize,
        id: u64,
        message: &Value,
    ) -> Option<Vec<Out>> {
        let mut all = self.operations.waiting.iter();
        let at = all.position(|one| one.id == id)?;
        let one = self.operations.waiting.remove(at);
        if let Some(why) = message["error"]["message"].as_str() {
            return Some(self.ask_next(one.then, without(why)));
        }
        let result = &message["result"];
        if result.is_null() {
            return Some(self.ask_next(one.then, String::new()));
        }
        let read = self.clients[index].read_edit(result, &one.versions, &self.documents);
        match read {
            Ok(ServerEdit {
                files, operations, ..
            }) if files.is_empty() && operations.is_empty() => {
                Some(self.ask_next(one.then, String::new()))
            }
            Ok(edit) => {
                self.last += 1;
                let token = SHUTDOWN + self.last;
                let (session, command) = (one.then.session, one.then.command.clone());
                self.operations.editing.insert(token, one.then);
                Some(vec![Out::Event(Event::ServerEdit {
                    session,
                    token,
                    command,
                    edit: Ok(edit),
                })])
            }
            Err(why) => Some(self.ask_next(one.then, without(&why))),
        }
    }

    /// Goes on once the editor has made the changes of this number, or not. None if
    /// they were not asked for here.
    pub(super) fn operation_edited(
        &mut self,
        token: u64,
        failed: Option<&str>,
    ) -> Option<Vec<Out>> {
        let then = self.operations.editing.remove(&token)?;
        let said = match failed {
            Some(why) => without(why),
            None => "; what the language server changed is not saved".to_owned(),
        };
        Some(self.ask_next(then, said))
    }

    /// Gives up on the servers that have taken too long.
    pub(super) fn overdue_operations(&mut self, now: Instant) -> Vec<Out> {
        let all = std::mem::take(&mut self.operations.waiting).into_iter();
        let (late, waiting): (Vec<_>, Vec<_>) = all.partition(|one| one.until <= now);
        self.operations.waiting = waiting;
        let mut out = Vec::new();
        for one in late {
            let mut links = self.clients.iter_mut().filter_map(|one| one.link.as_mut());
            if let Some(link) = links.find(|link| link.id == one.link) {
                link.notify("$/cancelRequest", json!({ "id": one.id }));
            }
            out.extend(self.ask_next(one.then, without("it did not answer in time")));
        }
        out
    }
}
