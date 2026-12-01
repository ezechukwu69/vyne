//! Renaming and deleting files: what a server is asked before it is done, and the
//! changes it may make first, such as to the lines that import a file. What waits
//! always goes on, in a short while at the latest where a server is silent.

use std::collections::BTreeMap;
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

/// The command to run once the servers have had their say.
struct Then {
    session: SessionId,
    command: String,
    data: Vec<String>,
}

impl Then {
    /// Has it run, saying `said` of the changes.
    fn go(self, said: String) -> Out {
        let first = ["asked".to_owned(), said];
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
    /// Asks a server what it would change before files are renamed or deleted.
    // shortcut: only the first server that offers it is asked, and about one kind of
    // change: renames, then deletions, then new files; ask each in turn if a mixed
    // listing is found to need it.
    pub(super) fn files_will_change(
        &mut self,
        session: SessionId,
        changes: &[FileChange],
        command: String,
        data: Vec<String>,
    ) -> Vec<Out> {
        let then = Then {
            session,
            command,
            data,
        };
        let mut asked = None;
        for (index, client) in self.clients.iter().enumerate() {
            if client.abilities.is_none() || client.link.is_none() {
                continue;
            }
            let offered = &client.offers["workspace"]["fileOperations"];
            let found = edit::notices(&client.root, changes)
                .into_iter()
                .find(|(kind, files)| {
                    let asks = offered[format!("will{kind}")].is_object();
                    asks && !files.is_empty()
                });
            if let Some((kind, files)) = found {
                asked = Some((index, kind, files));
                break;
            }
        }
        let Some((index, kind, files)) = asked else {
            return vec![then.go(String::new())];
        };
        let client = &mut self.clients[index];
        // Its changes are to the texts as they are now.
        let open: Vec<BufferId> = client.documents.keys().copied().collect();
        for buffer in open {
            if let Some(document) = self.documents.get(&buffer) {
                client.flush(buffer, document);
            }
        }
        let versions = client.sent(&self.documents);
        let Some(link) = &mut client.link else {
            return vec![then.go(String::new())];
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
        Vec::new()
    }

    /// Takes the answer of the server at a place among them, if it is to a question
    /// about files.
    pub(super) fn would_operate(&mut self, index: usize, id: u64, message: &Value) -> Option<Out> {
        let mut all = self.operations.waiting.iter();
        let at = all.position(|one| one.id == id)?;
        let one = self.operations.waiting.remove(at);
        if let Some(why) = message["error"]["message"].as_str() {
            return Some(one.then.go(without(why)));
        }
        let result = &message["result"];
        if result.is_null() {
            return Some(one.then.go(String::new()));
        }
        let read = self.clients[index].read_edit(result, &one.versions, &self.documents);
        match read {
            Ok(ServerEdit {
                files, operations, ..
            }) if files.is_empty() && operations.is_empty() => Some(one.then.go(String::new())),
            Ok(edit) => {
                self.last += 1;
                let token = SHUTDOWN + self.last;
                let (session, command) = (one.then.session, one.then.command.clone());
                self.operations.editing.insert(token, one.then);
                Some(Out::Event(Event::ServerEdit {
                    session,
                    token,
                    command,
                    edit: Ok(edit),
                }))
            }
            Err(why) => Some(one.then.go(without(&why))),
        }
    }

    /// Goes on once the editor has made the changes of this number, or not. None if
    /// they were not asked for here.
    pub(super) fn operation_edited(&mut self, token: u64, failed: Option<&str>) -> Option<Out> {
        let then = self.operations.editing.remove(&token)?;
        let said = match failed {
            Some(why) => without(why),
            None => "; what the language server changed is not saved".to_owned(),
        };
        Some(then.go(said))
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
            out.push(one.then.go(without("it did not answer in time")));
        }
        out
    }
}
