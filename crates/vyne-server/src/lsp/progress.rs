//! What a server says it is busy with, shown on the status line while it is.

use std::collections::BTreeMap;

use serde_json::Value;
use vyne_core::Event;

use super::{Client, Out};

/// The most pieces of work kept of a server, and characters of a title.
const KEPT: usize = 32;
const TITLE: usize = 60;

#[derive(Default)]
pub(super) struct Progress {
    /// The number the editor knows this server's work by.
    key: u64,
    /// What is under way, by the server's token for it: a title and how far it is.
    under_way: BTreeMap<String, (String, Option<u64>)>,
    /// What the editor was last told.
    told: Option<String>,
}

impl Progress {
    /// Takes in the parameters of `$/progress`. One that reports no work, such as a
    /// part of an answer, changes nothing.
    fn hear(&mut self, params: &Value) {
        let token = params["token"].to_string();
        let value = &params["value"];
        let percentage = value["percentage"].as_u64().map(|all| all.min(100));
        match value["kind"].as_str() {
            Some("begin") if self.under_way.len() < KEPT => {
                let title = value["title"].as_str().unwrap_or("working");
                let title = title.chars().take(TITLE).collect();
                self.under_way.insert(token, (title, percentage));
            }
            Some("report") => {
                if let Some((_, so_far)) = self.under_way.get_mut(&token) {
                    *so_far = percentage.or(*so_far);
                }
            }
            Some("end") => {
                self.under_way.remove(&token);
            }
            _ => {}
        }
    }

    /// What to say of a server of a name, if that is not what was last said.
    fn news(&mut self, name: &str) -> Option<Out> {
        let line = self.under_way.values().next().map(|(title, so_far)| {
            let so_far = so_far.map_or_else(String::new, |all| format!(" {all}%"));
            format!("{name}: {title}{so_far}")
        });
        if line == self.told {
            return None;
        }
        self.told.clone_from(&line);
        Some(Out::Event(Event::ServerProgress {
            server: self.key,
            text: line,
        }))
    }
}

impl Client {
    pub(super) fn progressed(&mut self, link: u64, params: &Value) -> Option<Out> {
        // One number for as long as anything is said to be under way.
        if self.progress.told.is_none() {
            self.progress.key = link;
        }
        self.progress.hear(params);
        self.progress.news(&self.server.name)
    }

    /// Ends all that was under way, as the process has.
    pub(super) fn progress_ended(&mut self) -> Option<Out> {
        self.progress.under_way.clear();
        self.progress.news(&self.server.name)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_first_work_under_way_is_said_when_it_changes() {
        let mut progress = Progress::default();
        let mut said = |token: u64, value: Value| {
            progress.hear(&json!({ "token": token, "value": value }));
            match progress.news("s") {
                Some(Out::Event(Event::ServerProgress { text, .. })) => Some(text),
                _ => None,
            }
        };
        let line = |text: &str| Some(Some(text.to_owned()));
        let begin = json!({ "kind": "begin", "title": "Indexing", "percentage": 0 });
        assert_eq!(said(1, begin), line("s: Indexing 0%"));
        let report = json!({ "kind": "report", "message": "a" });
        assert_eq!(said(1, report), None);
        let report = json!({ "kind": "report", "percentage": 140 });
        assert_eq!(said(1, report), line("s: Indexing 100%"));
        assert_eq!(
            said(2, json!({ "kind": "begin", "title": "Building" })),
            None
        );
        assert_eq!(said(1, json!({ "kind": "end" })), line("s: Building"));
        assert_eq!(said(3, json!({ "items": [] })), None);
        assert_eq!(said(2, json!({ "kind": "end" })), Some(None));
    }
}
