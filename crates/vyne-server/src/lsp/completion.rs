//! Completion: when to ask a server, and what its answer offers.

use std::ops::Range;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{BufferId, CompletionItem, Event, RequestId, Text, expand_snippet};

use super::{Client, Document, Out, Servers, ask, text};

/// The most candidates taken from an answer.
const ITEMS: usize = 1000;
/// The most bytes kept of what a candidate puts in the text, and of what is said of
/// it.
const INSERT: usize = 10_000;
const SAID: usize = 200;
const DOCUMENTATION: usize = 4000;

/// How long the slower servers are waited for once one has offered something.
const GATHER: Duration = Duration::from_secs(1);

/// One request for completion put to several servers.
pub(super) struct Gathering {
    pub(super) request: RequestId,
    /// How many have yet to answer.
    left: usize,
    offered: Option<(Vec<CompletionItem>, bool)>,
    /// When what has been offered is passed on without the rest.
    until: Option<Instant>,
}

impl Gathering {
    pub(super) fn new(request: RequestId, left: usize) -> Self {
        Self {
            request,
            left,
            offered: None,
            until: None,
        }
    }

    pub(super) fn until(&self) -> Option<Instant> {
        self.until
    }

    fn add(&mut self, answer: Option<(Vec<CompletionItem>, bool)>) {
        self.left -= 1;
        let Some((items, more)) = answer else {
            return;
        };
        let offered = self.offered.get_or_insert_default();
        offered.0.extend(items);
        offered.0.truncate(ITEMS);
        offered.1 |= more;
        self.until.get_or_insert_with(|| Instant::now() + GATHER);
    }
}

impl Servers {
    /// Holds each answer to a request put to several servers until all are in, and
    /// then gives them as one.
    pub(super) fn gathered(&mut self, out: Vec<Out>) -> Vec<Out> {
        let each = out.into_iter().filter_map(|one| {
            let (request, answer) = match one {
                Out::Event(Event::ServerCompletions { request, answer }) => (request, answer),
                other => return Some(other),
            };
            let mut all = self.gathering.iter();
            let Some(at) = all.position(|gathering| gathering.request == request) else {
                return Some(answered(request, answer));
            };
            self.gathering[at].add(answer);
            let done = self.gathering[at].left == 0;
            done.then(|| answered(request, self.gathering.remove(at).offered))
        });
        each.collect()
    }

    /// Gives what has been offered of requests not to be waited for any longer.
    pub(super) fn overdue(&mut self, now: Instant) -> Vec<Out> {
        let due = |one: &mut Gathering| one.until.is_some_and(|until| until <= now);
        let due = self.gathering.extract_if(.., due);
        due.map(|one| answered(one.request, one.offered)).collect()
    }
}

/// A question a server has yet to answer.
pub(super) struct Pending {
    pub(super) request: RequestId,
    /// The text it was asked about, and where.
    text: Text,
    offset: usize,
}

/// A part of a text and what goes in its place.
type Change = (Range<usize>, String);

/// The characters after which a server asks to be asked.
pub(super) fn triggers(capabilities: &Value) -> Option<Vec<char>> {
    let provider = capabilities["completionProvider"].as_object()?;
    let listed = provider.get("triggerCharacters").and_then(Value::as_array);
    let listed = listed.into_iter().flatten().filter_map(Value::as_str);
    Some(listed.filter_map(|one| one.chars().next()).collect())
}

/// What a client announces it takes.
pub(super) fn announce() -> Value {
    json!({
        "contextSupport": true,
        "completionItem": {
            "documentationFormat": ["markdown", "plaintext"],
            "resolveSupport": { "properties": ["documentation", "additionalTextEdits"] },
            "snippetSupport": true,
            "insertReplaceSupport": true,
            "labelDetailsSupport": true,
        },
    })
}

pub(super) fn answered(request: RequestId, answer: Option<(Vec<CompletionItem>, bool)>) -> Out {
    Out::Event(Event::ServerCompletions { request, answer })
}

/// Why candidates are wanted.
#[derive(Clone, Copy)]
pub(super) struct Wanted {
    pub(super) request: RequestId,
    pub(super) offset: usize,
    pub(super) typed: Option<char>,
    pub(super) word: bool,
    pub(super) more: bool,
}

impl Client {
    /// Asks the server what completes a word, if it does that and has reason to be
    /// asked, numbering the request `id`. Says whether it did.
    pub(super) fn ask_completion(
        &mut self,
        wanted: Wanted,
        buffer: BufferId,
        document: &Document,
        id: u64,
    ) -> bool {
        let (Some(abilities), Some(triggers)) = (self.abilities, &self.completes) else {
            return false;
        };
        let trigger = wanted.typed.filter(|c| triggers.contains(c));
        if self.link.is_none() || !(wanted.word || trigger.is_some()) {
            return false;
        }
        self.flush(buffer, document);
        let kind = match trigger {
            Some(_) => 2,
            None if wanted.more => 3,
            None => 1,
        };
        let mut context = json!({ "triggerKind": kind });
        if let Some(c) = trigger {
            context["triggerCharacter"] = c.to_string().into();
        }
        let params = json!({
            "textDocument": { "uri": text::uri(&document.path) },
            "position": text::position(&document.text, wanted.offset, abilities.utf8),
            "context": context,
        });
        let Some(link) = &mut self.link else {
            return false;
        };
        let method = "textDocument/completion";
        link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let pending = Pending {
            request: wanted.request,
            text: document.text.clone(),
            offset: wanted.offset,
        };
        self.completing.insert(id, pending);
        true
    }

    /// What an answer to a question about completion comes to. Candidates it may say
    /// more of are kept, numbered on from `last`, in place of those kept before.
    pub(super) fn completed(&mut self, pending: &Pending, message: &Value, last: &mut u64) -> Out {
        let utf8 = self.abilities.is_some_and(|all| all.utf8);
        self.candidates.clear();
        let explains = self.explains;
        let candidates = &mut self.candidates;
        let mut keep = |said: &Value| {
            if !explains {
                return 0;
            }
            *last += 1;
            candidates.insert(*last, (said.clone(), pending.text.clone()));
            *last
        };
        let answer = match message.get("result") {
            Some(result) => read(result, &pending.text, pending.offset, utf8, &mut keep),
            // A server that could not say may do so once the word has changed.
            None => (Vec::new(), true),
        };
        answered(pending.request, Some(answer))
    }
}

impl Client {
    /// Asks what more the server says of a candidate it offered, numbering the
    /// request `id`. Says whether it is one of its own.
    pub(super) fn ask_explanation(&mut self, request: RequestId, key: u64, id: u64) -> bool {
        let (Some(link), Some((said, text))) = (&mut self.link, self.candidates.get(&key)) else {
            return false;
        };
        let method = "completionItem/resolve";
        link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": said }));
        self.explaining.insert(id, (request, text.clone()));
        true
    }
}

/// What a server says of a candidate, whose further changes are places in `also`.
pub(super) fn explained(request: RequestId, said: &Value, also: Vec<Change>) -> Out {
    Out::Event(Event::ServerExplained {
        request,
        documentation: documentation(said),
        also,
    })
}

/// The further changes a candidate makes, in the text it was offered on: all of
/// them, or none of it if one cannot be made, as half would be wrong.
pub(super) fn further(one: &Value, text: &Text, utf8: bool) -> Option<Vec<Change>> {
    let place = |position: &Value| text::offset(text, position, utf8);
    let also = one["additionalTextEdits"].as_array();
    let also = also.into_iter().flatten().map(|edit| {
        let from = place(&edit["range"]["start"])?;
        let to = place(&edit["range"]["end"])?;
        let new = edit["newText"].as_str().filter(|new| new.len() <= INSERT)?;
        Some((from..to, new.to_owned()))
    });
    also.collect()
}

/// What is said of a candidate, as Markdown.
fn documentation(said: &Value) -> String {
    let said = &said["documentation"];
    if said.is_null() {
        return String::new();
    }
    let mut written = ask::markdown(said, false);
    written.truncate(written.floor_char_boundary(DOCUMENTATION));
    written
}

/// The candidates of a `completion` answer, in the server's order, and whether
/// there are more. `keep` numbers one to be asked about later.
fn read(
    result: &Value,
    text: &Text,
    offset: usize,
    utf8: bool,
    keep: &mut dyn FnMut(&Value) -> u64,
) -> (Vec<CompletionItem>, bool) {
    let listed = result.as_array().or_else(|| result["items"].as_array());
    let mut listed: Vec<&Value> = listed.into_iter().flatten().collect();
    let more = result["isIncomplete"].as_bool() == Some(true) || listed.len() > ITEMS;
    let order = |one: &&Value| {
        let sort = one["sortText"].as_str().or_else(|| one["label"].as_str());
        sort.unwrap_or_default().to_owned()
    };
    listed.sort_by_cached_key(order);
    let items = listed.into_iter().filter_map(|one| {
        let mut item = item(one, text, offset, utf8)?;
        item.key = keep(one);
        Some(item)
    });
    (items.take(ITEMS).collect(), more)
}

fn item(one: &Value, text: &Text, offset: usize, utf8: bool) -> Option<CompletionItem> {
    let part = |said: &str, most: usize| {
        let line = said.lines().next().unwrap_or_default();
        line[..line.floor_char_boundary(most)].to_owned()
    };
    // `clangd` begins its labels with a mark or a space.
    let label = one["label"].as_str()?;
    let label = label.trim_start_matches(|c: char| c == '•' || c.is_whitespace());
    let edit = &one["textEdit"];
    let new = edit["newText"].as_str();
    let new = new.or_else(|| one["insertText"].as_str()).unwrap_or(label);
    if label.is_empty() || new.len() > INSERT {
        return None;
    }
    let place = |position: &Value| text::offset(text, position, utf8);
    let range = if edit["range"].is_object() {
        &edit["range"]
    } else {
        &edit["insert"]
    };
    let start = place(&range["start"]).filter(|&start| start <= offset);
    let (insert, mut stops) = match one["insertTextFormat"].as_u64() {
        Some(2) => {
            // Lines are put in as far as the first, unless the server says not.
            let as_is = one["insertTextMode"].as_u64() == Some(1);
            let indent = match as_is {
                true => String::new(),
                false => indent_of(text, start.unwrap_or(offset)),
            };
            expand_snippet(new, &indent, INSERT)?
        }
        _ => (new.to_owned(), Vec::new()),
    };
    // After all of it is where the cursor goes without being told.
    if let [only] = &stops[..]
        && let [only] = &only[..]
        && only.start >= insert.len()
    {
        stops.clear();
    }
    let also = further(one, text, utf8)?;
    let labelled = &one["labelDetails"];
    let after = labelled["detail"].as_str().unwrap_or_default();
    let detail = labelled["description"].as_str();
    let detail = detail.or_else(|| one["detail"].as_str());
    Some(CompletionItem {
        label: part(&format!("{label}{after}"), SAID),
        detail: part(detail.unwrap_or_default(), SAID),
        insert,
        stops,
        filter: one["filterText"].as_str().unwrap_or(label).to_owned(),
        start,
        also,
        kind: kind(&one["kind"]),
        documentation: documentation(one),
        key: 0,
    })
}

/// The blanks the line begins with that a place is on, up to the place.
fn indent_of(text: &Text, offset: usize) -> String {
    let line = text.line_range(text.line_of(offset)).start;
    let before = text.slice(line..offset).unwrap_or_default();
    before
        .chars()
        .take_while(|&c| c == ' ' || c == '\t')
        .collect()
}

/// The protocol's kinds of completion, which it numbers from one.
const KINDS: [&str; 25] = [
    "text",
    "method",
    "function",
    "constructor",
    "field",
    "variable",
    "class",
    "interface",
    "module",
    "property",
    "unit",
    "value",
    "enum",
    "keyword",
    "snippet",
    "color",
    "file",
    "reference",
    "folder",
    "enum member",
    "constant",
    "struct",
    "event",
    "operator",
    "type parameter",
];

/// What a completion is, by the number a server gives.
fn kind(said: &Value) -> &'static str {
    let number = said
        .as_u64()
        .and_then(|number| usize::try_from(number).ok());
    let kind = number.and_then(|number| KINDS.get(number.checked_sub(1)?));
    kind.copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_offers_is_read_in_its_order() {
        let text = Text::from("x.é\n");
        let at = |character: u64| json!({ "line": 0, "character": character });
        let range = |from: u64, to: u64| json!({ "start": at(from), "end": at(to) });
        let second = json!({ "label": "•beta", "sortText": "2",
            "labelDetails": { "detail": "(a)", "description": "from here" },
            "textEdit": { "insert": range(2, 3), "replace": range(2, 3), "newText": "beta()" },
            "additionalTextEdits": [{ "range": range(0, 0), "newText": "use b;\n" }] });
        let first = json!({ "label": "alpha", "sortText": "1", "detail": "u8" });
        let snippet = json!({ "label": "s", "insertText": "s($0)", "insertTextFormat": 2 });
        let result = json!({ "isIncomplete": true, "items": [second, first, snippet] });
        let (items, more) = read(&result, &text, 4, true, &mut |_| 0);
        assert!(more);
        assert_eq!(items.len(), 3);
        // One range in a list is what is meant.
        #[allow(clippy::single_range_in_vec_init)]
        let stops = [vec![2..2]];
        assert_eq!(
            (items[2].insert.as_str(), &items[2].stops[..]),
            ("s()", &stops[..])
        );
        assert_eq!((items[0].insert.as_str(), items[0].start), ("alpha", None));
        assert_eq!(items[1].label, "beta(a)");
        assert_eq!(items[1].detail, "from here");
        assert_eq!(items[1].filter, "beta");
        assert_eq!(items[1].start, Some(2));
        assert_eq!(items[1].also, [(0..0, "use b;\n".to_owned())]);
        assert_eq!(items[1].kind, "");
        let kinds = [1, 3, 25, 26].map(|number| kind(&json!(number)));
        assert_eq!(kinds, ["text", "function", "type parameter", ""]);
    }
}
