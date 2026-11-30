//! What a server's list of a document's symbols says, and what it finds searching
//! those of a project.

use std::cmp::Reverse;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{BufferId, Event, ProjectSymbol, RequestId, ServerSymbol, Text};

use super::{Heard, Out, SHUTDOWN, Servers, ask, text};

/// The most symbols kept of a search, and how long one is waited for.
const MATCHES: usize = 200;
const SEARCHING: Duration = Duration::from_secs(3);

/// A symbol a search found, whose place has yet to be found in its file.
pub(super) struct Named {
    name: String,
    kind: &'static str,
    within: String,
}

impl Named {
    /// With where it is.
    pub(super) fn at(self, at: vyne_core::Location) -> ProjectSymbol {
        let Self { name, kind, within } = self;
        ProjectSymbol {
            name,
            kind,
            within,
            at,
        }
    }
}

/// What a client announces it takes of a search. Without a way to ask later for
/// where one is, a server says it at once.
pub(super) fn announce_search() -> Value {
    json!({
        "symbolKind": { "valueSet": (1..=KINDS.len()).collect::<Vec<_>>() },
        "tagSupport": { "valueSet": [DEPRECATED] },
    })
}

/// The tag of a symbol that is not to be used any more.
const DEPRECATED: u64 = 1;

/// What is noted beside a symbol found: what it is within, and whether it is no
/// longer to be used.
fn noted(one: &Value) -> String {
    let within = one["containerName"].as_str().and_then(tidy);
    let within = within.unwrap_or_default();
    let tags = one["tags"].as_array();
    let old = tags.is_some_and(|tags| tags.iter().any(|tag| tag == DEPRECATED));
    match (old || one["deprecated"] == true, within.is_empty()) {
        (false, _) => within,
        (true, true) => "deprecated".to_owned(),
        (true, false) => format!("{within}, deprecated"),
    }
}

/// The symbols found, and the place of each in the same order.
fn matches(result: &Value) -> (Vec<Named>, Vec<ask::Found>) {
    let all = result.as_array().map(Vec::as_slice).unwrap_or_default();
    let found = all.iter().filter_map(|one| {
        let place = ask::found(&one["location"]).pop()?;
        let named = Named {
            name: one["name"].as_str().and_then(tidy)?,
            kind: kind(one),
            within: noted(one),
        };
        Some((named, place))
    });
    found.take(MATCHES).unzip()
}

fn found(request: RequestId, symbols: Vec<ProjectSymbol>) -> Out {
    Out::Event(Event::ProjectSymbols { request, symbols })
}

impl Servers {
    /// Asks the first server of a document that searches its project.
    pub(super) fn search(&mut self, request: RequestId, buffer: BufferId, query: &str) -> Vec<Out> {
        for client in &mut self.clients {
            let document = self.documents.get(&buffer);
            let Some(document) = document.filter(|_| client.documents.contains_key(&buffer)) else {
                continue;
            };
            if !client.abilities.is_some_and(|abilities| abilities.searches) {
                continue;
            }
            // It is to search the text as it is.
            client.flush(buffer, document);
            let Some(link) = &mut client.link else {
                continue;
            };
            self.last += 1;
            let id = SHUTDOWN + self.last;
            let params = json!({ "query": query });
            link.send(&json!({
                "jsonrpc": "2.0", "id": id, "method": "workspace/symbol", "params": params,
            }));
            client.searching.insert(id, request);
            self.searches.push((request, Instant::now() + SEARCHING));
            return Vec::new();
        }
        vec![found(request, Vec::new())]
    }

    /// Takes a server's answer to a search, if that is what this is. Where each
    /// symbol is is found on another thread, which has it heard again.
    pub(super) fn searched(&mut self, index: usize, id: u64, message: &Value) -> bool {
        let client = &mut self.clients[index];
        let Some(request) = client.searching.remove(&id) else {
            return false;
        };
        self.searches.retain(|&(one, _)| one != request);
        // One that failed has found nothing.
        let (names, places) = matches(&message["result"]);
        let utf8 = client.abilities.is_some_and(|abilities| abilities.utf8);
        self.place(places, utf8, move |places| {
            let found = names.into_iter().zip(places);
            let symbols = found.map(|(named, at)| named.at(at)).collect();
            Heard::Searched { request, symbols }
        });
        true
    }

    /// Gives up on the searches that have taken too long.
    pub(super) fn overdue_searches(&mut self, now: Instant) -> Vec<Out> {
        let all = std::mem::take(&mut self.searches).into_iter();
        let (late, waiting): (Vec<_>, Vec<_>) = all.partition(|&(_, until)| until <= now);
        self.searches = waiting;
        let mut out = Vec::new();
        for (request, _) in late {
            if self.forget(request) {
                out.push(found(request, Vec::new()));
            }
        }
        out
    }
}

/// A name on one line, if there is anything to it.
fn tidy(name: &str) -> Option<String> {
    let words = name.split_whitespace();
    let name = words.collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(NAME).collect();
    (!name.is_empty()).then_some(name)
}

/// What a symbol is.
fn kind(one: &Value) -> &'static str {
    let number = one["kind"].as_u64().unwrap_or_default();
    let number = usize::try_from(number).unwrap_or_default();
    let kind = number.checked_sub(1).and_then(|at| KINDS.get(at));
    kind.copied().unwrap_or("symbol")
}

/// The most symbols kept of one document, and characters of a name.
const SYMBOLS: usize = 5_000;
const NAME: usize = 100;

/// The protocol's kinds of symbol, which it numbers from one.
const KINDS: [&str; 26] = [
    "file",
    "module",
    "namespace",
    "package",
    "class",
    "method",
    "property",
    "field",
    "constructor",
    "enum",
    "interface",
    "function",
    "variable",
    "constant",
    "string",
    "number",
    "boolean",
    "array",
    "object",
    "key",
    "null",
    "enum member",
    "struct",
    "event",
    "operator",
    "type parameter",
];

/// What a client announces it takes.
pub(super) fn announce() -> Value {
    json!({
        "hierarchicalDocumentSymbolSupport": true,
        "symbolKind": { "valueSet": (1..=KINDS.len()).collect::<Vec<_>>() },
    })
}

/// The symbols an answer lists, in the order of the text, each before those within
/// it. A server lists them within one another, or else one after another with the
/// stretch each covers.
pub(super) fn read(result: &Value, about: &Text, utf8: bool) -> Vec<ServerSymbol> {
    let all = result.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut found = Vec::new();
    if all.iter().any(|one| one.get("location").is_some()) {
        let listed = all.iter().filter_map(|one| {
            let range = &one["location"]["range"];
            symbol(one, range, range, about, utf8)
        });
        found.extend(listed.take(SYMBOLS));
        found.sort_by_key(|one| (one.range.start, Reverse(one.range.end)));
        // Where those that hold the one at hand end.
        let mut ends: Vec<usize> = Vec::new();
        for one in &mut found {
            while ends.last().is_some_and(|&end| end <= one.range.start) {
                ends.pop();
            }
            one.depth = ends.len();
            ends.push(one.range.end);
        }
    } else {
        within(all, 0, about, utf8, &mut found);
    }
    found
}

/// Adds those of a list and those within them. The reader of messages bounds how
/// deep they go.
fn within(all: &[Value], depth: usize, about: &Text, utf8: bool, found: &mut Vec<ServerSymbol>) {
    let mut here: Vec<(Option<ServerSymbol>, &Value)> = all
        .iter()
        .map(|one| {
            let (range, name) = (&one["range"], &one["selectionRange"]);
            (symbol(one, range, name, about, utf8), &one["children"])
        })
        .collect();
    here.sort_by_key(|(one, _)| one.as_ref().map(|one| one.range.start));
    for (one, children) in here {
        if found.len() >= SYMBOLS {
            return;
        }
        // One that cannot be listed still has its children listed in its place.
        let deeper = depth + usize::from(one.is_some());
        found.extend(one.map(|one| ServerSymbol { depth, ..one }));
        if let Some(children) = children.as_array() {
            within(children, deeper, about, utf8, found);
        }
    }
}

fn symbol(
    one: &Value,
    range: &Value,
    named: &Value,
    about: &Text,
    utf8: bool,
) -> Option<ServerSymbol> {
    let name = one["name"].as_str().and_then(tidy)?;
    let place = |at: &Value| text::offset(about, at, utf8);
    let start = place(&range["start"])?;
    let end = place(&range["end"])?.max(start);
    Some(ServerSymbol {
        name,
        kind: kind(one),
        depth: 0,
        range: start..end,
        at: place(&named["start"]).unwrap_or(start),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_no_longer_to_be_used_is_noted_so() {
        let one = json!({ "containerName": "a", "tags": [1] });
        assert_eq!(noted(&one), "a, deprecated");
        assert_eq!(noted(&json!({ "deprecated": true })), "deprecated");
        assert_eq!(noted(&json!({ "containerName": "a" })), "a");
    }

    #[test]
    fn symbols_listed_one_after_another_are_put_within_those_that_cover_them() {
        let about = Text::from("mod a {\n    fn b() {}\n}\nfn c() {}\n");
        let one = |name: &str, kind: u64, from: [u64; 2], to: [u64; 2]| {
            let range = json!({
                "start": { "line": from[0], "character": from[1] },
                "end": { "line": to[0], "character": to[1] },
            });
            json!({ "name": name, "kind": kind, "location": { "range": range } })
        };
        // In no order, and one without a name.
        let result = json!([
            one("c", 12, [3, 0], [3, 9]),
            one("b", 99, [1, 4], [1, 13]),
            one("a", 2, [0, 0], [2, 1]),
            one(" ", 12, [0, 0], [0, 1]),
        ]);
        let found = read(&result, &about, false);
        let found: Vec<_> = found
            .iter()
            .map(|one| (one.name.as_str(), one.kind, one.depth, one.at))
            .collect();
        assert_eq!(
            found,
            [
                ("a", "module", 0, 0),
                ("b", "symbol", 1, 12),
                ("c", "function", 0, 24)
            ]
        );
        assert!(read(&Value::Null, &about, false).is_empty());
    }
}
