//! Inlay hints: what a server would write among the code, such as the type of a
//! name, written where it belongs, or at the end of its line where that cannot be.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::{Value, json};
use vyne_core::{BufferId, Event, InlayHint, Text};

use super::{Client, Out, SHUTDOWN, text, tokens};

/// The most hints taken of an answer, and the bytes kept of each.
const HINTS: usize = 5000;
const SAID: usize = 100;
/// The most characters named of the code a hint is about.
const NAMED: usize = 30;

impl Client {
    /// Asks about the documents whose time has come and whose hints are wanted,
    /// numbering the requests from `last`.
    // shortcut: the whole document is asked about each time; ask about the lines
    // shown once a large file is found slow.
    pub(super) fn ask_hints(
        &mut self,
        now: Instant,
        last: &mut u64,
        wanted: &BTreeSet<BufferId>,
        path: impl Fn(BufferId) -> Option<PathBuf>,
    ) {
        let offered = &self.offers["inlayHintProvider"];
        let offered = offered.is_object() || *offered == true;
        let utf8 = self.abilities.is_some_and(|all| all.utf8);
        for (&buffer, told) in &mut self.documents {
            if told.hints.0.is_none_or(|due| due > now) {
                continue;
            }
            told.hints.0 = None;
            let (true, true, Some(link)) = (offered, wanted.contains(&buffer), &mut self.link)
            else {
                continue;
            };
            let (Some(path), Some((.., about))) = (path(buffer), told.texts.back()) else {
                continue;
            };
            let end = text::position(about, about.len(), utf8);
            let start = json!({ "line": 0, "character": 0 });
            let params = json!({
                "textDocument": { "uri": text::uri(&path) },
                "range": { "start": start, "end": end },
            });
            *last += 1;
            let id = SHUTDOWN + *last;
            let method = "textDocument/inlayHint";
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            self.hinting.insert(id, (buffer, told.number));
        }
    }

    /// Takes a server's answer about the document of a buffer, in the text of a
    /// number. One of a text since changed is dropped, as another is due.
    pub(super) fn hinted(&mut self, buffer: BufferId, number: i64, message: &Value) -> Option<Out> {
        if tokens::overtaken(message) {
            self.documents.get_mut(&buffer)?.hints.again();
            return None;
        }
        let told = self.documents.get(&buffer)?;
        let (_, version, about) = told.texts.back().filter(|(sent, ..)| *sent == number)?;
        let result = &message["result"];
        if message.get("error").is_some() {
            return None;
        }
        let utf8 = self.abilities.is_some_and(|all| all.utf8);
        Some(Out::Event(Event::InlayHints {
            buffer,
            server: self.server.name.clone(),
            version: *version,
            hints: read(result, about, utf8),
        }))
    }
}

/// The hints of an answer.
fn read(result: &Value, about: &Text, utf8: bool) -> Vec<InlayHint> {
    let all = result.as_array().into_iter().flatten().take(HINTS);
    all.filter_map(|one| {
        let offset = text::offset(about, &one["position"], utf8)?;
        // It is a string, or parts of which each has some.
        let label = match &one["label"] {
            Value::String(label) => label.clone(),
            parts => {
                let parts = parts.as_array()?.iter();
                parts.filter_map(|part| part["value"].as_str()).collect()
            }
        };
        let label = label.replace(['\r', '\n', '\t'], " ");
        let label = label.trim();
        let label = &label[..label.floor_char_boundary(SAID)];
        let text = written(about, offset, label);
        let space = |side: &str| if one[side] == true { " " } else { "" };
        let (left, right) = (space("paddingLeft"), space("paddingRight"));
        let inline = format!("{left}{label}{right}");
        (!label.is_empty()).then_some(InlayHint {
            offset,
            text,
            inline,
        })
    })
    .collect()
}

/// A hint as it reads away from its place: a type follows the name before it, and an
/// argument's name goes before what is given for it.
fn written(about: &Text, offset: usize, label: &str) -> String {
    let line = about.line_range(about.line_of(offset));
    let part = |range| about.slice(range).unwrap_or_default();
    if label.starts_with(':') {
        let before = part(line.start..offset);
        let named = before
            .chars()
            .rev()
            .take_while(|&c| c.is_alphanumeric() || c == '_');
        let mut named: Vec<char> = named.take(NAMED).collect();
        named.reverse();
        format!("{}{label}", named.into_iter().collect::<String>())
    } else if label.ends_with(':') {
        let after = part(offset..line.end.max(offset));
        let given = after
            .chars()
            .take_while(|c| !matches!(c, ',' | ')' | ' ' | ';' | '\n'));
        format!("{label} {}", given.take(NAMED).collect::<String>())
    } else {
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_reads_with_what_it_is_about() {
        let about = Text::from("let é = f(10, x);\n");
        let at = |character: u64| json!({ "line": 0, "character": character });
        let said = json!([
            { "position": at(5), "label": ": u8" },
            { "position": at(10), "label": [{ "value": "count" }, { "value": ":" }],
              "paddingRight": true },
            { "position": at(16), "label": " Vec<u8> " },
            { "position": at(16), "label": "" },
        ]);
        let found = read(&said, &about, false);
        let inline: Vec<_> = found.iter().map(|one| one.inline.as_str()).collect();
        assert_eq!(inline, [": u8", "count: ", "Vec<u8>"]);
        let found = found.into_iter();
        let found: Vec<_> = found.map(|one| (one.offset, one.text)).collect();
        let hint = |offset, text: &str| (offset, text.to_owned());
        assert_eq!(
            found,
            [hint(6, "é: u8"), hint(11, "count: 10"), hint(17, "Vec<u8>")]
        );
    }
}
