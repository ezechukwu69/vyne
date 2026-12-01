//! What a server says each part of a document is, which it is then coloured by.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vyne_core::{BufferId, Event, Text, Token};

use super::{Client, Document, Out, SHUTDOWN, text};

/// How long a text is left alone before they are asked for.
const QUIET: Duration = Duration::from_millis(300);
/// The most times a server is asked again about a text it was too busy to answer
/// for, each after longer than the last.
const TRIES: u32 = 10;
/// The most taken of an answer.
const TOKENS: usize = 100_000;

/// The kinds the protocol names, each with the part of the syntax that is drawn the
/// same way.
const KINDS: [(&str, &str); 23] = [
    ("namespace", "module"),
    ("type", "type"),
    ("class", "type"),
    ("enum", "type"),
    ("interface", "type"),
    ("struct", "type"),
    ("typeParameter", "type"),
    ("parameter", "variable.parameter"),
    ("variable", "variable"),
    ("property", "property"),
    ("enumMember", "constant"),
    ("event", "property"),
    ("function", "function"),
    ("method", "function.method"),
    ("macro", "function.macro"),
    ("keyword", "keyword"),
    ("modifier", "keyword"),
    ("comment", "comment"),
    ("string", "string"),
    ("number", "number"),
    ("regexp", "string.regexp"),
    ("operator", "operator"),
    ("decorator", "attribute"),
];

/// What may further be said of a token, as far as it changes what it is drawn as.
const MODIFIERS: [&str; 4] = ["readonly", "defaultLibrary", "documentation", DEPRECATED];
/// The modifier of what is not to be used any more, and the face over it.
const DEPRECATED: &str = "deprecated";

/// What a token of a kind is drawn as, given what is further said of it.
fn modified(kind: &'static str, said: impl Fn(&str) -> bool) -> &'static str {
    let kind = match kind {
        "variable" | "property" if said("readonly") => "constant",
        "comment" if said("documentation") => return "comment.documentation",
        kind => kind,
    };
    if !said("defaultLibrary") {
        return kind;
    }
    match kind {
        "constant" => "constant.builtin",
        "function" => "function.builtin",
        "function.method" => "function.method.builtin",
        "function.macro" => "function.macro.builtin",
        "module" => "module.builtin",
        "type" => "type.builtin",
        "variable" => "variable.builtin",
        kind => kind,
    }
}

/// What a client announces it takes.
pub(super) fn announce() -> Value {
    json!({
        "requests": { "full": { "delta": true } },
        "tokenTypes": KINDS.map(|(kind, _)| kind),
        "tokenModifiers": MODIFIERS,
        "formats": ["relative"],
        // Beside the colours of the grammar, which it does not replace.
        "augmentsSyntaxTokens": true,
    })
}

/// When a document is to be asked about, if it is.
#[derive(Default)]
pub(super) struct Due(pub(super) Option<Instant>, u32);

impl Due {
    pub(super) fn soon(&mut self) {
        *self = Self(Some(Instant::now() + QUIET), 0);
    }

    /// Asks again later, unless that has been done often enough.
    pub(super) fn again(&mut self) {
        if self.1 < TRIES {
            self.1 += 1;
            self.0 = Some(Instant::now() + QUIET * self.1);
        }
    }
}

/// Whether an answer is that the server was overtaken as it worked it out, and may
/// be asked again.
pub(super) fn overtaken(message: &Value) -> bool {
    message["error"]["code"] == -32801
}

impl Client {
    /// Asks about the documents whose time has come, numbering the requests from
    /// `last`.
    pub(super) fn ask_tokens(
        &mut self,
        now: Instant,
        last: &mut u64,
        path: impl Fn(BufferId) -> Option<PathBuf>,
    ) {
        let full = &self.offers["semanticTokensProvider"]["full"];
        let offered = full.is_object() || *full == true;
        let delta = full["delta"] == true;
        for (&buffer, told) in &mut self.documents {
            if told.tokens.0.is_none_or(|due| due > now) {
                continue;
            }
            told.tokens.0 = None;
            let (true, false, Some(link)) = (offered, told.texts.is_empty(), &mut self.link) else {
                continue;
            };
            let Some(path) = path(buffer) else {
                continue;
            };
            let mut params = json!({ "textDocument": { "uri": text::uri(&path) } });
            // Only what changed since the last answer, where the server can say that.
            let previous = told.colors.as_ref().filter(|_| delta);
            let previous = previous.map(|(id, _)| id.clone());
            let mut method = "textDocument/semanticTokens/full".to_owned();
            if let Some(previous) = &previous {
                params["previousResultId"] = json!(previous);
                method += "/delta";
            }
            *last += 1;
            let id = SHUTDOWN + *last;
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            self.coloring.insert(id, (buffer, told.number, previous));
        }
    }

    /// Takes a server's answer about the document of a buffer, in the text of a
    /// number, asked as changes to the answer `previous` if that was given. One of a
    /// text since changed is not shown, as another is due.
    pub(super) fn colored(
        &mut self,
        buffer: BufferId,
        number: i64,
        previous: Option<String>,
        message: &Value,
        documents: &BTreeMap<BufferId, Document>,
    ) -> Option<Out> {
        if overtaken(message) {
            self.documents.get_mut(&buffer)?.tokens.again();
            return None;
        }
        // What the server holds now is what its next changes are worked out from,
        // whether or not the text it is about is still the latest.
        let told = self.documents.get_mut(&buffer)?;
        let kept = told.colors.take();
        let result = &message["result"];
        let data = match (result["data"].as_array(), &previous) {
            (Some(data), _) => numbers(data),
            (None, Some(previous)) => kept
                .filter(|(id, _)| id == previous)
                .and_then(|(_, data)| changed(data, &result["edits"])),
            (None, None) => None,
        };
        let Some(data) = data else {
            // Changes that cannot be made sense of are replaced by the whole.
            if previous.is_some() {
                told.tokens.soon();
            }
            return None;
        };
        if let Some(id) = result["resultId"].as_str()
            && data.len() <= TOKENS * 5
        {
            told.colors = Some((id.to_owned(), data.clone()));
        }
        let (_, version, about) = told.texts.back().filter(|(sent, ..)| *sent == number)?;
        documents.get(&buffer)?;
        let legend = &self.offers["semanticTokensProvider"]["legend"];
        let utf8 = self.abilities.is_some_and(|all| all.utf8);
        Some(Out::Event(Event::SemanticTokens {
            buffer,
            server: self.server.name.clone(),
            version: *version,
            tokens: read(&data, legend, about, utf8),
        }))
    }
}

fn numbers(data: &[Value]) -> Option<Vec<u32>> {
    let number = |one: &Value| u32::try_from(one.as_u64()?).ok();
    data.iter().map(number).collect()
}

/// The numbers of an answer with the changes of the next one made, each given by
/// where it begins in the old ones, how many it takes away and what it puts there.
/// None if they do not fit.
fn changed(mut data: Vec<u32>, edits: &Value) -> Option<Vec<u32>> {
    let mut edits = edits
        .as_array()?
        .iter()
        .map(|edit| {
            let number = |name: &str| usize::try_from(edit[name].as_u64()?).ok();
            let start = number("start")?;
            let end = start.checked_add(number("deleteCount")?)?;
            let new = match edit["data"].as_array() {
                Some(new) => numbers(new)?,
                None => Vec::new(),
            };
            Some((start, end, new))
        })
        .collect::<Option<Vec<_>>>()?;
    // The last first, so that each is where it says.
    edits.sort_by_key(|&(start, end, _)| Reverse((start, end)));
    let mut free = data.len();
    for (start, end, new) in edits {
        if end > free {
            return None;
        }
        data.splice(start..end, new);
        free = start;
    }
    Some(data)
}

/// The tokens of an answer: five numbers each, the line and the character counted
/// from the token before, then the length, the kind and what else is said of it.
fn read(data: &[u32], legend: &Value, about: &Text, utf8: bool) -> Vec<Token> {
    let (mut line, mut character) = (0usize, 0usize);
    let numbers = data
        .as_chunks::<5>()
        .0
        .iter()
        .take(TOKENS)
        .map_while(|five| {
            let number = |at: usize| usize::try_from(five[at]).ok();
            let down = number(0)?;
            if down > 0 {
                (line, character) = (line.checked_add(down)?, 0);
            }
            character = character.checked_add(number(1)?)?;
            let end = character.checked_add(number(2)?)?;
            Some((line, character, end, number(3)?, number(4)?))
        });
    let modifiers = legend["tokenModifiers"].as_array();
    let tokens = numbers.filter_map(|(line, start, end, kind, bits)| {
        let named = legend["tokenTypes"][kind].as_str()?;
        let (_, kind) = KINDS.iter().find(|(known, _)| *known == named)?;
        // A bit for each modifier of the legend, in its order.
        let said = |name: &str| {
            let mut all = modifiers.into_iter().flatten().take(usize::BITS as usize);
            all.position(|one| *one == name)
                .is_some_and(|at| bits & (1 << at) != 0)
        };
        let kind = modified(kind, said);
        let start = about.offset_at(line, start, utf8);
        let range = start..about.offset_at(line, end, utf8).max(start);
        // After the token itself, so that it is drawn over it.
        let struck = said(DEPRECATED).then(|| Token {
            range: range.clone(),
            kind: DEPRECATED,
        });
        Some([Some(Token { range, kind }), struck])
    });
    tokens.flatten().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_to_tokens_are_made_where_they_say_or_not_at_all() {
        let edits = json!([
            { "start": 1, "deleteCount": 1, "data": [7, 7] },
            { "start": 3, "deleteCount": 1 },
        ]);
        assert_eq!(changed(vec![1, 2, 3, 4], &edits), Some(vec![1, 7, 7, 3]));
        let past = json!([{ "start": 3, "deleteCount": 2 }]);
        assert_eq!(changed(vec![1, 2, 3, 4], &past), None);
        let across = json!([
            { "start": 0, "deleteCount": 2 },
            { "start": 1, "deleteCount": 1 },
        ]);
        assert_eq!(changed(vec![1, 2, 3, 4], &across), None);
    }

    #[test]
    fn tokens_are_counted_from_the_one_before() {
        let about = Text::from("fn é() {}\n  one");
        let legend = json!({
            "tokenTypes": ["keyword", "unheard-of", "function"],
            "tokenModifiers": ["static", "defaultLibrary", "deprecated"],
        });
        let data = [0, 0, 2, 0, 4, 0, 3, 1, 2, 1, 1, 2, 3, 1, 0, 0, 0, 3, 2, 2];
        let found = read(&data, &legend, &about, false);
        let found: Vec<_> = found
            .iter()
            .map(|one| (one.range.clone(), one.kind))
            .collect();
        assert_eq!(
            found,
            [
                (0..2, "keyword"),
                (0..2, "deprecated"),
                (3..5, "function"),
                (13..16, "function.builtin")
            ]
        );
        let said = |all: &'static [&str]| move |name: &str| all.contains(&name);
        assert_eq!(modified("variable", said(&["readonly"])), "constant");
        assert_eq!(
            modified("property", said(&["readonly", "defaultLibrary"])),
            "constant.builtin"
        );
        assert_eq!(
            modified("comment", said(&["documentation"])),
            "comment.documentation"
        );
    }
}
