//! Diagnostics a server gives only when asked for them, for one document at a time.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::BufferId;

use super::{Client, Document, Out, SHUTDOWN, text};

/// How long a text is left alone before they are asked for.
const QUIET: Duration = Duration::from_millis(500);
/// The errors of a server that could not say yet, as one whose text changed under a
/// request does, and how often it is asked again after them.
const LATER: [i64; 2] = [-32801, -32802];
const AGAIN: u8 = 10;

/// What a client knows of what a server says is wrong with a document when asked.
#[derive(Default)]
pub(super) struct Pull {
    /// When it is next to be asked.
    pub(super) due: Option<Instant>,
    /// How often it has been asked again since the text was last changed.
    again: u8,
    /// What it last answered, as it said it.
    pub(super) wrong: Vec<Value>,
}

impl Pull {
    pub(super) fn soon(&mut self) {
        self.again = 0;
        self.due = Some(Instant::now() + QUIET);
    }
}

/// What the diagnostics asked of a server are called beside those it sends, which
/// they neither replace nor are replaced by.
pub(super) fn slot(server: &str) -> String {
    format!("{server} (asked)")
}

impl Client {
    /// Asks about the documents whose time has come, numbering the requests from
    /// `last`.
    pub(super) fn ask_diagnostics(
        &mut self,
        now: Instant,
        last: &mut u64,
        path: impl Fn(BufferId) -> Option<PathBuf>,
    ) {
        let offered = self.abilities.is_some_and(|all| all.pulls.is_some());
        let offered = offered && !self.spared("diagnostics");
        let identifier = self.offers["diagnosticProvider"]["identifier"].clone();
        for (&buffer, told) in &mut self.documents {
            if told.pull.due.is_none_or(|due| due > now) {
                continue;
            }
            told.pull.due = None;
            let (true, false, Some(link)) = (offered, told.texts.is_empty(), &mut self.link) else {
                continue;
            };
            let Some(path) = path(buffer) else {
                continue;
            };
            let mut params = json!({ "textDocument": { "uri": text::uri(&path) } });
            if identifier.is_string() {
                params["identifier"] = identifier.clone();
            }
            *last += 1;
            let id = SHUTDOWN + *last;
            let method = "textDocument/diagnostic";
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            self.pulling.insert(id, (buffer, told.number));
        }
    }

    /// Takes a server's answer about the document of a buffer, in the text of a
    /// number.
    pub(super) fn pulled(
        &mut self,
        buffer: BufferId,
        number: i64,
        message: &Value,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Option<Out> {
        let told = self.documents.get_mut(&buffer)?;
        // Of a text that has since changed, another answer is due.
        if told.number != number {
            return None;
        }
        let later = message["error"]["code"].as_i64();
        if later.is_some_and(|code| LATER.contains(&code)) && told.pull.again < AGAIN {
            told.pull.again += 1;
            told.pull.due = Some(Instant::now() + QUIET * u32::from(told.pull.again));
        }
        // Nothing is said to be unchanged, as no earlier answer is named.
        let said = message["result"]["items"].as_array()?;
        let path = &documents.get(&buffer)?.path;
        let params = json!({ "uri": text::uri(path), "version": number, "diagnostics": said });
        self.diagnosed(&params, documents, true)
    }
}
