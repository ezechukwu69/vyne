//! Signature help: when to ask a server for it, and what its answer says.

use std::ops::Range;

use serde_json::{Value, json};
use vyne_core::{Event, RequestId, SignatureHelp, markdown};

use super::{Client, Document, Out, ask, text};

/// The most bytes kept of a signature.
const LABEL: usize = 500;
/// How wide the rows about one are, and the most about the argument being written
/// and about the function.
const COLUMNS: usize = 80;
const ARGUMENT: usize = 2;
const ABOUT: usize = 3;
/// The most bytes kept of all that is said about one.
const WHOLE: usize = 64 * 1024;
/// The most signatures of one name that are kept.
const SIGNATURES: usize = 20;

/// The characters at whose typing a server is to be asked.
#[derive(Default)]
pub(super) struct Triggers {
    /// To begin with.
    first: Vec<char>,
    /// While one is shown.
    then: Vec<char>,
}

impl Triggers {
    pub(super) fn of(capabilities: &Value) -> Option<Self> {
        let provider = capabilities["signatureHelpProvider"].as_object()?;
        let listed = |name: &str| {
            let listed = provider.get(name).and_then(Value::as_array);
            let listed = listed.into_iter().flatten().filter_map(Value::as_str);
            listed.filter_map(|one| one.chars().next()).collect()
        };
        Some(Self {
            first: listed("triggerCharacters"),
            then: listed("retriggerCharacters"),
        })
    }
}

/// What a client announces it takes.
pub(super) fn announce() -> Value {
    json!({
        "contextSupport": true,
        "signatureInformation": {
            "documentationFormat": ["markdown", "plaintext"],
            "parameterInformation": { "labelOffsetSupport": true },
            "activeParameterSupport": true,
        },
    })
}

pub(super) fn answered(request: RequestId, help: Option<SignatureHelp>) -> Out {
    Out::Event(Event::SignatureHelp { request, help })
}

/// Why a signature is wanted.
#[derive(Clone, Copy)]
pub(super) struct Wanted {
    pub(super) request: RequestId,
    pub(super) offset: usize,
    pub(super) typed: Option<char>,
    pub(super) again: bool,
    pub(super) manual: bool,
}

impl Client {
    /// Asks the server for a signature, if it gives them and has reason to be asked,
    /// numbering the request `id`. Says whether it did.
    pub(super) fn ask_signature(
        &mut self,
        wanted: Wanted,
        buffer: vyne_core::BufferId,
        document: &Document,
        id: u64,
    ) -> bool {
        let (Some(abilities), Some(triggers)) = (self.abilities, &self.triggers) else {
            return false;
        };
        let trigger = wanted
            .typed
            .filter(|c| triggers.first.contains(c) || (wanted.again && triggers.then.contains(c)));
        if self.link.is_none() || !(wanted.manual || wanted.again || trigger.is_some()) {
            return false;
        }
        self.flush(buffer, document);
        let kind = match (wanted.manual, trigger) {
            (true, _) => 1,
            (false, Some(_)) => 2,
            // The cursor moved, or the text changed.
            (false, None) => 3,
        };
        let mut context = json!({ "triggerKind": kind, "isRetrigger": wanted.again });
        if let (2, Some(c)) = (kind, trigger) {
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
        let method = "textDocument/signatureHelp";
        link.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        self.signing.insert(id, wanted.request);
        true
    }
}

/// The byte of a label so many UTF-16 units in.
fn unit(label: &str, units: u64) -> usize {
    let mut before = 0;
    for (at, c) in label.char_indices() {
        if before >= units {
            return at;
        }
        before += c.len_utf16() as u64;
    }
    label.len()
}

/// Where in a label the parameter a server names is.
fn named(label: &str, parameter: &Value) -> Option<Range<usize>> {
    let found = match &parameter["label"] {
        Value::String(name) if !name.is_empty() => {
            // The function's own name may hold the parameter's.
            let after = label.find('(').unwrap_or(0);
            let at = after + label[after..].find(name.as_str())?;
            at..at + name.len()
        }
        Value::Array(ends) => {
            let start = unit(label, ends.first()?.as_u64()?);
            start..unit(label, ends.get(1)?.as_u64()?).max(start)
        }
        _ => return None,
    };
    (!found.is_empty()).then_some(found)
}

/// What a `signatureHelp` answer says: the signature in use, if there is one.
pub(super) fn read(result: &Value) -> Option<SignatureHelp> {
    let all = result["signatures"].as_array()?;
    let chosen = result["activeSignature"].as_u64().unwrap_or(0);
    let chosen = usize::try_from(chosen).ok().filter(|&at| at < all.len());
    let chosen = chosen.unwrap_or(0);
    let mut found = signature(result, all, chosen)?;
    // The rest follow it, going round, to be stepped through.
    let rest = (chosen + 1..all.len()).chain(0..chosen);
    let rest = rest.take(SIGNATURES - 1);
    found.others = rest.filter_map(|at| signature(result, all, at)).collect();
    Some(found)
}

/// One signature of those an answer lists, by its place among them.
fn signature(result: &Value, all: &[Value], at: usize) -> Option<SignatureHelp> {
    let one = all.get(at)?;
    let whole = one["label"].as_str()?.replace(['\r', '\n', '\t'], " ");
    let mut label = whole[..whole.floor_char_boundary(LABEL)].to_owned();
    let parameter = one.get("activeParameter");
    let parameter = parameter.unwrap_or(&result["activeParameter"]).as_u64();
    let parameter = parameter.and_then(|at| {
        let at = usize::try_from(at).ok()?;
        one["parameters"].get(at)
    });
    let active = parameter.and_then(|parameter| named(&label, parameter));
    let name = active.clone().and_then(|at| label.get(at));
    let name = name.map(str::to_owned);
    if all.len() > 1 {
        label = format!("{label}  ({} of {})", at + 1, all.len());
    }
    let bounded = |said: &Value| {
        let mut said = ask::markdown(said, false);
        said.truncate(said.floor_char_boundary(WHOLE));
        said
    };
    let said = bounded(&one["documentation"]);
    let argument = parameter.map(|parameter| bounded(&parameter["documentation"]));
    let argument = argument.unwrap_or_default();
    let rows = |said: &str, most| markdown::render(said).opening(COLUMNS, most);
    let mut whole = format!("```\n{label}\n```\n\n");
    if let Some(name) = name.filter(|_| !argument.is_empty()) {
        whole.push_str(&format!("`{name}`\n\n{argument}\n\n"));
    }
    whole.push_str(&said);
    Some(SignatureHelp {
        label,
        active,
        argument: rows(&argument, ARGUMENT),
        about: rows(&said, ABOUT),
        whole,
        others: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameter_being_written_is_found_in_the_signature() {
        assert_eq!(read(&Value::Null), None);
        assert_eq!(read(&json!({ "signatures": [] })), None);
        let help = |parameters: Value, active: u64| {
            let one = json!({ "label": "a(a: u8, é: u8)", "parameters": parameters,
                "documentation": { "value": "Adds.\n\n```c\nx\n```" } });
            read(&json!({ "signatures": [one], "activeParameter": active })).unwrap()
        };
        let named = json!([{ "label": "a: u8" }, { "label": "é: u8" }]);
        assert_eq!(help(named.clone(), 0).active, Some(2..7));
        assert_eq!(help(named.clone(), 1).active, Some(9..15));
        assert_eq!(help(named, 7).active, None);
        // Offsets count UTF-16 units.
        let counted = json!([{ "label": [9, 14] }]);
        assert_eq!(help(counted, 0).active, Some(9..15));
        let rows = |rows: Vec<markdown::StyledLine>| {
            let rows = rows.into_iter().map(|row| row.text);
            rows.collect::<Vec<_>>()
        };
        assert_eq!(rows(help(Value::Null, 0).about), ["Adds."]);
        let one = json!({ "label": "a(b)", "documentation": "*not* marked",
            "parameters": [{ "label": "b",
                "documentation": { "kind": "markdown", "value": "The `b`." } }] });
        let told = read(&json!({ "signatures": [one], "activeParameter": 0 })).unwrap();
        assert_eq!(rows(told.argument), ["The b."]);
        assert_eq!(rows(told.about), ["*not* marked"]);
        let whole = markdown::render(&told.whole).text;
        assert_eq!(whole, "  a(b)\n\nb\n\nThe b.\n\n*not* marked");
        let two = json!({ "signatures": [{ "label": "f()" }, { "label": "f(x)" }],
            "activeSignature": 1 });
        let two = read(&two).unwrap();
        assert_eq!(two.label, "f(x)  (2 of 2)");
        assert_eq!(two.others[0].label, "f()  (1 of 2)");
    }
}
