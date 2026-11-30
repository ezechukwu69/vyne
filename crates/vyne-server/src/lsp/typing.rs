//! Formatting as you type: a server that lays text out after certain characters is
//! asked to once one is typed.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Map, Value, json};
use vyne_core::{BufferId, Event, SessionId, Version};

use super::{Client, Document, Out, text};

/// What was typed, and how what it leads to is to be laid out.
#[derive(Clone, Copy)]
pub(super) struct Typed {
    pub(super) session: SessionId,
    pub(super) buffer: BufferId,
    pub(super) version: Version,
    pub(super) offset: usize,
    pub(super) typed: char,
    pub(super) tab_size: usize,
    pub(super) spaces: bool,
}

/// A request a server has yet to answer.
pub(super) struct Pending {
    session: SessionId,
    path: PathBuf,
    version: Version,
}

/// The characters after which a server lays text out.
pub(super) fn triggers(capabilities: &Value) -> Vec<char> {
    let provider = &capabilities["documentOnTypeFormattingProvider"];
    let more = provider["moreTriggerCharacter"].as_array();
    let all = std::iter::once(&provider["firstTriggerCharacter"]).chain(more.into_iter().flatten());
    all.filter_map(|one| one.as_str()?.chars().next()).collect()
}

impl Client {
    /// Asks the server to lay out after a character, if it does that after this one,
    /// numbering the request `id`. Says whether it did.
    pub(super) fn ask_typed(&mut self, wanted: Typed, document: &Document, id: u64) -> bool {
        let Some(abilities) = self.abilities else {
            return false;
        };
        if self.link.is_none() || !self.formats_after.contains(&wanted.typed) {
            return false;
        }
        self.flush(wanted.buffer, document);
        let params = json!({
            "textDocument": { "uri": text::uri(&document.path) },
            "position": text::position(&document.text, wanted.offset, abilities.utf8),
            "ch": wanted.typed.to_string(),
            "options": { "tabSize": wanted.tab_size, "insertSpaces": wanted.spaces },
        });
        let Some(link) = &mut self.link else {
            return false;
        };
        let method = "textDocument/onTypeFormatting";
        link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let pending = Pending {
            session: wanted.session,
            path: document.path.clone(),
            version: wanted.version,
        };
        self.typing.insert(id, pending);
        true
    }

    /// The changes an answer asks for, if it asks for any that can be read.
    pub(super) fn typed(
        &mut self,
        pending: Pending,
        message: &Value,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Option<Out> {
        let changes = &message["result"];
        if changes.as_array().is_none_or(Vec::is_empty) {
            return None;
        }
        let mut files = Map::new();
        files.insert(text::uri(&pending.path), changes.clone());
        let versions = BTreeMap::from([(pending.path, pending.version)]);
        let said = json!({ "changes": files });
        let edit = self.read_edit(&said, &versions, documents).ok()?;
        let session = pending.session;
        Some(Out::Event(Event::TypedFormat { session, edit }))
    }
}
