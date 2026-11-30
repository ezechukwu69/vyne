//! Questions about a place in a document, and what a server's answers say.

use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vyne_core::{Answer, Location, Query, Text};

use super::{symbols, text};

/// Places kept of one answer, and bytes of the line each reads.
const PLACES: usize = 1000;
const LINE: usize = 200;
/// The longest file read to say what a place in it reads.
const FILE: u64 = 16 << 20;

/// The method that puts a question, and what a server that answers it calls that
/// among its capabilities.
fn method(query: Query) -> (&'static str, &'static str) {
    match query {
        Query::Definition => ("textDocument/definition", "definitionProvider"),
        Query::Declaration => ("textDocument/declaration", "declarationProvider"),
        Query::TypeDefinition => ("textDocument/typeDefinition", "typeDefinitionProvider"),
        Query::Implementation => ("textDocument/implementation", "implementationProvider"),
        Query::References => ("textDocument/references", "referencesProvider"),
        Query::Hover => ("textDocument/hover", "hoverProvider"),
        Query::PrepareRename => ("textDocument/prepareRename", "renameProvider"),
        Query::CodeActions => ("textDocument/codeAction", "codeActionProvider"),
        Query::Symbols => ("textDocument/documentSymbol", "documentSymbolProvider"),
        Query::Highlights => (
            "textDocument/documentHighlight",
            "documentHighlightProvider",
        ),
        // These two ask first what is there, and then about that: see `further`.
        Query::IncomingCalls | Query::OutgoingCalls => {
            ("textDocument/prepareCallHierarchy", "callHierarchyProvider")
        }
        Query::Supertypes | Query::Subtypes => {
            ("textDocument/prepareTypeHierarchy", "typeHierarchyProvider")
        }
        Query::Link => ("textDocument/documentLink", "documentLinkProvider"),
        Query::Moniker => ("textDocument/moniker", "monikerProvider"),
        Query::Folds => ("textDocument/foldingRange", "foldingRangeProvider"),
        Query::Selections => ("textDocument/selectionRange", "selectionRangeProvider"),
        Query::LinkedRanges => (
            "textDocument/linkedEditingRange",
            "linkedEditingRangeProvider",
        ),
    }
}

fn bit(query: Query) -> u32 {
    1 << query as u32
}

/// The questions a server's capabilities say it answers.
pub(super) fn offered(capabilities: &Value) -> u32 {
    let offers = Query::ALL.iter().filter(|(query, _)| {
        let provider = &capabilities[method(*query).1];
        provider.is_object() || *provider == true
    });
    offers.fold(0, |offered, &(query, _)| offered | bit(query))
}

pub(super) fn offers(offered: u32, query: Query) -> bool {
    offered & bit(query) != 0
}

/// The request that puts a question about a position in a document.
pub(super) fn request(id: u64, query: Query, path: &Path, position: Value) -> Value {
    let mut params = json!({ "textDocument": { "uri": text::uri(path) } });
    match query {
        // The symbols, links and folds are those of the whole document.
        Query::Symbols | Query::Link | Query::Folds => {}
        Query::Selections => params["positions"] = json!([position]),
        _ => params["position"] = position,
    }
    if query == Query::References {
        params["context"] = json!({ "includeDeclaration": true });
    }
    json!({ "jsonrpc": "2.0", "id": id, "method": method(query).0, "params": params })
}

/// What a client announces it takes of the answers, added to what else it says of
/// text documents.
pub(super) fn announce(documents: &mut Value) {
    for (query, _) in Query::ALL {
        // Said with the changes they lead to, or named otherwise than their
        // methods.
        if matches!(query, Query::PrepareRename | Query::CodeActions) || named(query) {
            continue;
        }
        let (method, _) = method(query);
        let name = method.trim_start_matches("textDocument/");
        documents[name] = match query {
            Query::References => json!({}),
            Query::Hover => json!({ "contentFormat": ["markdown", "plaintext"] }),
            Query::Symbols => symbols::announce(),
            Query::Highlights | Query::Selections | Query::LinkedRanges => json!({}),
            Query::Folds => json!({ "lineFoldingOnly": true }),
            _ => json!({ "linkSupport": true }),
        };
    }
    for name in ["callHierarchy", "typeHierarchy", "documentLink", "moniker"] {
        documents[name] = json!({});
    }
}

/// Whether what announces a question is not called what its method is.
fn named(query: Query) -> bool {
    use Query::{IncomingCalls, Link, Moniker, OutgoingCalls, Subtypes, Supertypes};
    matches!(
        query,
        IncomingCalls | OutgoingCalls | Supertypes | Subtypes | Link | Moniker
    )
}

/// What is asked of the first thing a hierarchy's answer names.
pub(super) fn further(query: Query) -> Option<&'static str> {
    match query {
        Query::IncomingCalls => Some("callHierarchy/incomingCalls"),
        Query::OutgoingCalls => Some("callHierarchy/outgoingCalls"),
        Query::Supertypes => Some("typeHierarchy/supertypes"),
        Query::Subtypes => Some("typeHierarchy/subtypes"),
        _ => None,
    }
}

/// The places a hierarchy's answer names: for those calling, where each of them
/// calls, and for the others where each is named.
pub(super) fn related(query: Query, result: &Value) -> Vec<Found> {
    let all = result.as_array().into_iter().flatten();
    let at = |item: &Value, range: &Value| json!({ "uri": item["uri"], "range": range });
    let places = all.flat_map(|one| {
        let item = match query {
            Query::IncomingCalls => &one["from"],
            Query::OutgoingCalls => &one["to"],
            _ => one,
        };
        let calls = one["fromRanges"].as_array();
        match calls.filter(|calls| query == Query::IncomingCalls && !calls.is_empty()) {
            Some(calls) => calls.iter().map(|range| at(item, range)).collect(),
            None => vec![at(item, &item["selectionRange"])],
        }
    });
    found(&Value::Array(places.take(PLACES).collect()))
}

/// The link of a `documentLink` answer that holds a place.
pub(super) fn link_at<'a>(
    result: &'a Value,
    about: &Text,
    offset: usize,
    utf8: bool,
) -> Option<&'a Value> {
    let mut all = result.as_array().into_iter().flatten();
    all.find(|one| {
        let place = |name: &str| text::offset(about, &one["range"][name], utf8);
        let ends = place("start").zip(place("end"));
        ends.is_some_and(|(start, end)| (start..end).contains(&offset))
    })
}

/// The file a link goes to, or what to say of one that goes elsewhere.
pub(super) fn target(link: &Value) -> Result<Found, String> {
    let url = link["target"].as_str();
    let url = url.ok_or("That link does not say where it goes")?;
    // A file's may name a line after a `#`, as `L12` or `12,3`.
    let (file, mark) = url.split_once('#').unwrap_or((url, ""));
    let Some(path) = text::path(file) else {
        return Err(format!("That link goes to {url}, which Vyne does not open"));
    };
    let mark = mark.trim_start_matches('L');
    let line = mark.split(|c: char| !c.is_ascii_digit()).next();
    let line: u64 = line.and_then(|line| line.parse().ok()).unwrap_or(1);
    let position = json!({ "line": line.saturating_sub(1), "character": 0 });
    Ok(Found { path, position })
}

/// What a `moniker` answer says the first of them is.
pub(super) fn moniker(result: &Value) -> String {
    let one = &result[0];
    let part = |name: &str| one[name].as_str().unwrap_or_default();
    let (scheme, identifier, kind) = (part("scheme"), part("identifier"), part("kind"));
    match (identifier.is_empty(), kind.is_empty()) {
        (true, _) => String::new(),
        (false, true) => format!("{scheme}: {identifier}"),
        (false, false) => format!("{scheme}: {identifier} ({kind})"),
    }
}

/// A place in a file, its position still as a server counts it.
#[derive(Debug, PartialEq)]
pub(super) struct Found {
    pub(super) path: PathBuf,
    position: Value,
}

/// The places an answer names: none, a location, or a list of locations or of links
/// to them. Those that are not files are left out.
pub(super) fn found(result: &Value) -> Vec<Found> {
    let several = result.as_array().map(Vec::as_slice);
    let all = several.unwrap_or(std::slice::from_ref(result));
    let places = all.iter().filter_map(|one| {
        let (uri, range) = match one.get("targetUri") {
            Some(uri) => (uri, &one["targetSelectionRange"]),
            None => (one.get("uri")?, &one["range"]),
        };
        Some(Found {
            path: text::path(uri.as_str()?)?,
            position: range.get("start")?.clone(),
        })
    });
    places.take(PLACES).collect()
}

/// The stretches of a text a `documentHighlight` answer names, in bytes of it. What
/// is read and what is written are not told apart.
pub(super) fn ranges(result: &Value, about: &Text, utf8: bool) -> Vec<Range<usize>> {
    let all = result.as_array().into_iter().flatten().take(PLACES);
    all.filter_map(|one| stretch(&one["range"], about, utf8))
        .collect()
}

/// The stretches a `linkedEditingRange` answer names.
pub(super) fn linked(result: &Value, about: &Text, utf8: bool) -> Vec<Range<usize>> {
    let all = result["ranges"].as_array().into_iter().flatten();
    all.take(PLACES)
        .filter_map(|range| stretch(range, about, utf8))
        .collect()
}

/// A range that holds something, in bytes of the text.
fn stretch(range: &Value, about: &Text, utf8: bool) -> Option<Range<usize>> {
    let place = |name: &str| text::offset(about, &range[name], utf8);
    let (start, end) = (place("start")?, place("end")?);
    (start < end).then_some(start..end)
}

/// The parts a `foldingRange` answer says may be folded away, in order, each from
/// where its first line starts to where its last one does.
pub(super) fn folds(result: &Value, about: &Text, utf8: bool) -> Vec<Range<usize>> {
    let all = result.as_array().into_iter().flatten().take(PLACES);
    let mut found: Vec<_> = all
        .filter_map(|one| {
            let line = |name: &str| {
                let position = json!({ "line": one[name].as_u64()?, "character": 0 });
                text::offset(about, &position, utf8)
            };
            let (start, end) = (line("startLine")?, line("endLine")?);
            (start < end).then_some(start..end)
        })
        .collect();
    // Of those starting on one line, the largest comes first.
    found.sort_by_key(|one| (one.start, std::cmp::Reverse(one.end)));
    found
}

/// The stretches a `selectionRange` answer names about its one position: the
/// smallest first, and then each of those around it.
pub(super) fn selections(result: &Value, about: &Text, utf8: bool) -> Vec<Range<usize>> {
    let parts = std::iter::successors(result.get(0), |one| one.get("parent"));
    parts
        .take(PLACES)
        .filter_map(|one| stretch(&one["range"], about, utf8))
        .collect()
}

/// Whether an answer to a question leaves it for another server to answer: an
/// error, or nothing found. Only for questions whose answers are not acted on by the
/// server that gave them.
pub(super) fn goes_on(query: Query, message: &Value) -> bool {
    if matches!(query, Query::PrepareRename | Query::CodeActions) {
        return false;
    }
    let result = &message["result"];
    let empty = result.is_null() || result.as_array().is_some_and(Vec::is_empty);
    empty || query == Query::Hover && told(result).is_empty()
}

/// What a `hover` answer says, in Markdown: it is markup, a marked string or a list
/// of those.
pub(super) fn told(result: &Value) -> String {
    fn said(contents: &Value) -> String {
        match contents {
            Value::Array(parts) => {
                let parts = parts.iter().map(said).filter(|part| !part.is_empty());
                parts.collect::<Vec<_>>().join("\n\n")
            }
            other => markdown(other, true),
        }
    }
    said(&result["contents"]).trim().to_owned()
}

/// What a server says in markup, a marked string or a string of its own, as
/// Markdown: plain text is kept as it is by a block of it. A string of its own is
/// Markdown where `marked`, as a marked string is, and plain text else.
pub(super) fn markdown(said: &Value, marked: bool) -> String {
    let (text, plain) = match said {
        Value::String(text) => (text.as_str(), !marked),
        other => {
            let text = other["value"].as_str().unwrap_or_default();
            if let Some(language) = other["language"].as_str() {
                return format!("```{language}\n{text}\n```");
            }
            (text, other["kind"] == "plaintext")
        }
    };
    if !plain || text.trim().is_empty() {
        return text.to_owned();
    }
    // A fence longer than any the text has at the start of a line.
    let marks = |line: &str| line.trim_start().chars().take_while(|&c| c == '~').count();
    let longest = text.lines().map(marks).max().unwrap_or_default();
    let fence = "~".repeat(longest.max(2) + 1);
    format!("{fence}text\n{text}\n{fence}")
}

/// The letters, digits and `_` around a place.
pub(super) fn word_at(text: &Text, offset: usize) -> String {
    let line = text.line_range(text.line_of(offset));
    let from = offset - line.start;
    let Some(line) = text.slice(line) else {
        return String::new();
    };
    let line = line.to_string();
    let other = |c: char| !c.is_alphanumeric() && c != '_';
    let start = line[..from].rfind(other).map_or(0, |at| {
        at + line[at..].chars().next().map_or(1, char::len_utf8)
    });
    let end = line[from..].find(other).map_or(line.len(), |at| from + at);
    line[start..end].to_owned()
}

/// What a `prepareRename` answer comes to: the name that would be given another.
pub(super) fn renaming(result: &Value, about: &Text, offset: usize, utf8: bool) -> Answer {
    if result.is_null() {
        return Answer::Failed("What is at the cursor cannot be renamed".to_owned());
    }
    if let Some(name) = result["placeholder"].as_str() {
        return Answer::Told(name.to_owned());
    }
    let range = match result.get("range") {
        Some(range) => range,
        None => result,
    };
    let place = |name: &str| text::offset(about, &range[name], utf8);
    let (from, to) = (place("start"), place("end"));
    let named = from.zip(to).and_then(|(from, to)| about.slice(from..to));
    // It may leave the finding of the name to the editor.
    Answer::Told(named.map_or_else(|| word_at(about, offset), |name| name.to_string()))
}

/// Says where in their files places are, taking the text of a file from `open` if it
/// is there and reading it otherwise, so it is not for the core thread.
pub(super) fn locate(
    found: Vec<Found>,
    open: BTreeMap<PathBuf, Text>,
    utf8: bool,
) -> Vec<Location> {
    let mut texts: BTreeMap<PathBuf, Option<Text>> = open
        .into_iter()
        .map(|(path, text)| (path, Some(text)))
        .collect();
    let places = found.into_iter().map(|Found { path, position }| {
        let known = texts.entry(path.clone()).or_insert_with(|| read(&path));
        let placed = known.as_ref().and_then(|text| {
            let offset = text::offset(text, &position, utf8)?;
            let line = text.line_of(offset);
            let within = text.line_range(line);
            let end = text.floor_char_boundary(within.end.min(within.start + LINE));
            let reads = text.slice(within.start..end)?.to_string();
            Some((line, offset - within.start, reads.trim().to_owned()))
        });
        let (line, column, text) = placed.unwrap_or_else(|| {
            let line = position["line"].as_u64().unwrap_or_default();
            (usize::try_from(line).unwrap_or_default(), 0, String::new())
        });
        Location {
            path,
            line: line + 1,
            column,
            text,
        }
    });
    places.collect()
}

fn read(path: &Path) -> Option<Text> {
    // Only a file, since reading a pipe or a device might never end.
    let found = fs::metadata(path).ok()?;
    let fits = found.is_file() && found.len() <= FILE;
    let text = fits.then(|| fs::read_to_string(path).ok()).flatten()?;
    Some(Text::from(text.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_are_ordered_and_selections_go_outwards() {
        let text = Text::from("a {\n b {\n  c\n }\n}\n");
        let line = |start: u64, end: u64| json!({ "startLine": start, "endLine": end });
        let said = json!([line(1, 2), line(0, 1), line(0, 3), line(2, 2), line(4, 90)]);
        // A line past the end is taken as the end.
        assert_eq!(folds(&said, &text, false), [0..13, 0..4, 4..9, 16..18]);

        let range = |from: u64, to: u64| {
            let at = |character| json!({ "line": 1, "character": character });
            json!({ "start": at(from), "end": at(to) })
        };
        let outer = json!({ "range": range(0, 4) });
        let said = json!([{ "range": range(1, 2), "parent": outer }]);
        assert_eq!(selections(&said, &text, false), [5..6, 4..8]);
    }

    #[test]
    fn every_shape_of_answer_is_read() {
        let range = json!({ "start": { "line": 2, "character": 1 } });
        let one = json!({ "uri": "file:///a", "range": range });
        let link = json!({
            "targetUri": "file:///b",
            "targetRange": {},
            "targetSelectionRange": range,
        });
        let paths = |result: Value| {
            let found = found(&result).into_iter();
            found.map(|place| place.path).collect::<Vec<_>>()
        };
        assert!(paths(Value::Null).is_empty());
        assert_eq!(paths(one.clone()), [Path::new("/a")]);
        let other = json!({ "uri": "untitled:1", "range": range });
        assert_eq!(
            paths(json!([one, link, other])),
            [Path::new("/a"), Path::new("/b")]
        );

        assert_eq!(told(&Value::Null), "");
        assert_eq!(told(&json!({ "contents": "a" })), "a");
        let marked = json!({ "language": "rust", "value": "b" });
        assert_eq!(
            told(&json!({ "contents": ["a", marked, ""] })),
            "a\n\n```rust\nb\n```"
        );
        // Plain text is kept as it is, whatever marks it has.
        let plain = json!({ "kind": "plaintext", "value": "*p*\n~~~~" });
        assert_eq!(
            told(&json!({ "contents": plain })),
            "~~~~~text\n*p*\n~~~~\n~~~~~"
        );
        let markup = json!({ "kind": "markdown", "value": "c\n" });
        assert_eq!(told(&json!({ "contents": markup })), "c");

        let text = Text::from("a = é_1.b\n");
        assert_eq!(word_at(&text, 4), "é_1");
        assert_eq!(word_at(&text, 8), "é_1");
        assert_eq!(word_at(&text, 10), "b");
        assert_eq!(word_at(&text, 3), "");

        let announced = &mut json!({});
        announce(announced);
        assert_eq!(announced["typeDefinition"]["linkSupport"], true);
    }
}
