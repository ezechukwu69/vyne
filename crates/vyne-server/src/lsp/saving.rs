//! Saving: what servers are told before a document is written, and the changes one
//! may ask for first. The editor holds the write until it has an answer, so every
//! question gets one, in a short while at the latest.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{BufferId, Event, RequestId, ServerEdit, Version};

use super::{Out, SHUTDOWN, Servers, text};

/// How long a file waits for a server's changes.
const SAVING: Duration = Duration::from_secs(1);

/// The writes that wait, and whether none is to wait any longer.
#[derive(Default)]
pub(super) struct Saves {
    waiting: Vec<Waiting>,
    over: bool,
}

struct Waiting {
    request: RequestId,
    /// The number the server was asked with, and of its process.
    id: u64,
    link: u64,
    path: PathBuf,
    version: Version,
    until: Instant,
}

impl Saves {
    pub(super) fn until(&self) -> Option<Instant> {
        self.waiting.iter().map(|one| one.until).min()
    }
}

fn answered(request: RequestId, edit: Option<ServerEdit>) -> Out {
    Out::Event(Event::ServerSaving { request, edit })
}

impl Servers {
    /// Tells the servers of a document that it is about to be saved, and asks one
    /// that would change it first for its changes.
    pub(super) fn will_save(
        &mut self,
        request: RequestId,
        buffer: BufferId,
        version: Version,
    ) -> Vec<Out> {
        let document = self.documents.get(&buffer);
        let document = document.filter(|document| document.version == version);
        let Some(document) = document.filter(|_| !self.saves.over) else {
            return vec![answered(request, None)];
        };
        let mut asked = false;
        for client in &mut self.clients {
            let Some(abilities) = client.abilities else {
                continue;
            };
            let told = abilities.before_saving || abilities.changes_before_saving;
            if !told || !client.documents.contains_key(&buffer) || client.spared("will-save") {
                continue;
            }
            client.flush(buffer, document);
            let Some(link) = &mut client.link else {
                continue;
            };
            // The reason given is that the user saved it.
            let params = json!({
                "textDocument": { "uri": text::uri(&document.path) },
                "reason": 1,
            });
            if abilities.before_saving {
                link.notify("textDocument/willSave", params.clone());
            }
            // shortcut: only the first that would change the text is asked, as the
            // changes of two would be to the same text; ask in turn if two do.
            if abilities.changes_before_saving && !asked {
                self.last += 1;
                let id = SHUTDOWN + self.last;
                link.send(&json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "textDocument/willSaveWaitUntil",
                    "params": params,
                }));
                self.saves.waiting.push(Waiting {
                    request,
                    id,
                    link: link.id,
                    path: document.path.clone(),
                    version,
                    until: Instant::now() + SAVING,
                });
                asked = true;
            }
        }
        match asked {
            true => Vec::new(),
            false => vec![answered(request, None)],
        }
    }

    /// Takes the answer of the server at a place among them, if it is to a question
    /// about saving. Changes that cannot be read are done without.
    pub(super) fn would_save(&mut self, index: usize, id: u64, message: &Value) -> Option<Out> {
        let at = self.saves.waiting.iter().position(|one| one.id == id)?;
        let one = self.saves.waiting.remove(at);
        let result = &message["result"];
        if result.as_array().is_none_or(Vec::is_empty) {
            return Some(answered(one.request, None));
        }
        let mut changes = serde_json::Map::new();
        changes.insert(text::uri(&one.path), result.clone());
        let versions = [(one.path, one.version)].into();
        let said = json!({ "changes": changes });
        let edit = self.clients[index].read_edit(&said, &versions, &self.documents);
        Some(answered(one.request, edit.ok()))
    }

    /// Gives up on the servers that have taken too long.
    pub(super) fn overdue_saves(&mut self, now: Instant) -> Vec<Out> {
        let all = std::mem::take(&mut self.saves.waiting).into_iter();
        let (late, waiting): (Vec<_>, Vec<_>) = all.partition(|one| one.until <= now);
        self.saves.waiting = waiting;
        for one in &late {
            let mut links = self.clients.iter_mut().filter_map(|one| one.link.as_mut());
            if let Some(link) = links.find(|link| link.id == one.link) {
                link.notify("$/cancelRequest", json!({ "id": one.id }));
            }
        }
        late.into_iter()
            .map(|one| answered(one.request, None))
            .collect()
    }

    /// Has every file written that waits, and none wait from now on.
    pub(crate) fn release_saves(&mut self) -> Vec<Out> {
        self.saves.over = true;
        let waiting = std::mem::take(&mut self.saves.waiting).into_iter();
        waiting.map(|one| answered(one.request, None)).collect()
    }
}
