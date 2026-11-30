//! The parts of the protocol a server can be spared: those a user turns off, and
//! those one refuses or stops over, which it is then gone without.

use serde_json::Value;

/// A part of the protocol that can be left out.
struct Feature {
    name: &'static str,
    /// Where `initialize` announces it, within the capabilities.
    announced: &'static [&'static str],
    /// What a server says of it among its own.
    offered: &'static [&'static str],
    /// The requests that are part of it, whichever side sends them.
    requests: &'static [&'static str],
}

const fn feature(
    name: &'static str,
    announced: &'static [&'static str],
    offered: &'static [&'static str],
    requests: &'static [&'static str],
) -> Feature {
    Feature {
        name,
        announced,
        offered,
        requests,
    }
}

/// Every one, by the names of [`vyne_core::SERVER_FEATURES`]. The first
/// [`SPARE`] are those least missed.
const FEATURES: [Feature; 33] = [
    feature("experimental", &["experimental"], &[], &[]),
    feature("progress", &["window/workDoneProgress"], &[], &[]),
    feature("configuration", &["workspace/configuration"], &[], &[]),
    feature(
        "workspace-folders",
        &["workspace/workspaceFolders"],
        &[],
        &[],
    ),
    feature(
        "diagnostics",
        &["textDocument/publishDiagnostics"],
        &[],
        &[],
    ),
    feature(
        "code-lens",
        &["textDocument/codeLens", "workspace/codeLens"],
        &["codeLensProvider"],
        &["textDocument/codeLens", "codeLens/resolve"],
    ),
    feature(
        "completion",
        &["textDocument/completion"],
        &["completionProvider"],
        &["textDocument/completion"],
    ),
    feature(
        "signature-help",
        &["textDocument/signatureHelp"],
        &["signatureHelpProvider"],
        &["textDocument/signatureHelp"],
    ),
    feature(
        "hover",
        &["textDocument/hover"],
        &["hoverProvider"],
        &["textDocument/hover"],
    ),
    feature(
        "highlights",
        &["textDocument/documentHighlight"],
        &["documentHighlightProvider"],
        &["textDocument/documentHighlight"],
    ),
    feature(
        "code-action",
        &["textDocument/codeAction"],
        &["codeActionProvider"],
        &["textDocument/codeAction"],
    ),
    feature(
        "rename",
        &["textDocument/rename"],
        &["renameProvider"],
        &["textDocument/rename", "textDocument/prepareRename"],
    ),
    feature(
        "format",
        &["textDocument/formatting", "textDocument/rangeFormatting"],
        &[
            "documentFormattingProvider",
            "documentRangeFormattingProvider",
        ],
        &["textDocument/formatting", "textDocument/rangeFormatting"],
    ),
    feature(
        "commands",
        &["workspace/executeCommand", "window/showDocument"],
        &["executeCommandProvider"],
        &["workspace/executeCommand"],
    ),
    feature(
        "definition",
        &["textDocument/definition"],
        &["definitionProvider"],
        &["textDocument/definition"],
    ),
    feature(
        "declaration",
        &["textDocument/declaration"],
        &["declarationProvider"],
        &["textDocument/declaration"],
    ),
    feature(
        "type-definition",
        &["textDocument/typeDefinition"],
        &["typeDefinitionProvider"],
        &["textDocument/typeDefinition"],
    ),
    feature(
        "implementation",
        &["textDocument/implementation"],
        &["implementationProvider"],
        &["textDocument/implementation"],
    ),
    feature(
        "references",
        &["textDocument/references"],
        &["referencesProvider"],
        &["textDocument/references"],
    ),
    feature(
        "symbols",
        &["textDocument/documentSymbol", "workspace/symbol"],
        &["documentSymbolProvider", "workspaceSymbolProvider"],
        &["textDocument/documentSymbol", "workspace/symbol"],
    ),
    feature(
        "did-save",
        &["textDocument/synchronization/didSave"],
        &[],
        &[],
    ),
    feature(
        "call-hierarchy",
        &["textDocument/callHierarchy"],
        &["callHierarchyProvider"],
        &[
            "textDocument/prepareCallHierarchy",
            "callHierarchy/incomingCalls",
            "callHierarchy/outgoingCalls",
        ],
    ),
    feature(
        "type-hierarchy",
        &["textDocument/typeHierarchy"],
        &["typeHierarchyProvider"],
        &[
            "textDocument/prepareTypeHierarchy",
            "typeHierarchy/supertypes",
            "typeHierarchy/subtypes",
        ],
    ),
    feature(
        "document-links",
        &["textDocument/documentLink"],
        &["documentLinkProvider"],
        &["textDocument/documentLink", "documentLink/resolve"],
    ),
    feature(
        "monikers",
        &["textDocument/moniker"],
        &["monikerProvider"],
        &["textDocument/moniker"],
    ),
    feature(
        "pull-diagnostics",
        &["textDocument/diagnostic", "workspace/diagnostics"],
        &["diagnosticProvider"],
        &["textDocument/diagnostic"],
    ),
    feature(
        "will-save",
        &[
            "textDocument/synchronization/willSave",
            "textDocument/synchronization/willSaveWaitUntil",
        ],
        &[],
        &["textDocument/willSaveWaitUntil"],
    ),
    feature(
        "semantic-tokens",
        &["textDocument/semanticTokens", "workspace/semanticTokens"],
        &["semanticTokensProvider"],
        &["textDocument/semanticTokens/full"],
    ),
    feature(
        "folding-ranges",
        &["textDocument/foldingRange"],
        &["foldingRangeProvider"],
        &["textDocument/foldingRange"],
    ),
    feature(
        "selection-ranges",
        &["textDocument/selectionRange"],
        &["selectionRangeProvider"],
        &["textDocument/selectionRange"],
    ),
    feature(
        "on-type-formatting",
        &["textDocument/onTypeFormatting"],
        &["documentOnTypeFormattingProvider"],
        &["textDocument/onTypeFormatting"],
    ),
    feature(
        "linked-editing",
        &["textDocument/linkedEditingRange"],
        &["linkedEditingRangeProvider"],
        &["textDocument/linkedEditingRange"],
    ),
    feature(
        "inlay-hints",
        &["textDocument/inlayHint", "workspace/inlayHint"],
        &["inlayHintProvider"],
        &["textDocument/inlayHint"],
    ),
];

/// How many are left out one at a time before the rest go together.
const SPARE: usize = 4;

/// Takes the key a path ends in from what holds it.
fn remove(within: &mut Value, path: &str) {
    let (parent, key) = match path.rsplit_once('/') {
        Some((parent, key)) => (format!("/{parent}"), key),
        None => (String::new(), path),
    };
    if let Some(held) = within.pointer_mut(&parent).and_then(Value::as_object_mut) {
        held.remove(key);
    }
}

fn announces(capabilities: &Value, feature: &Feature) -> bool {
    let mut paths = feature.announced.iter();
    paths.any(|path| capabilities.pointer(&format!("/{path}")).is_some())
}

/// Takes what is left out from the parameters of `initialize`.
pub(super) fn unannounced(params: &mut Value, gone: impl Fn(&str) -> bool) {
    for feature in FEATURES.iter().filter(|feature| gone(feature.name)) {
        for path in feature.announced {
            remove(&mut params["capabilities"], path);
        }
        if feature.name == "workspace-folders" {
            remove(params, "workspaceFolders");
        }
    }
}

/// Takes what is left out from what a server says it does.
pub(super) fn unoffered(capabilities: &mut Value, gone: impl Fn(&str) -> bool) {
    for feature in FEATURES.iter().filter(|feature| gone(feature.name)) {
        for key in feature.offered {
            remove(capabilities, key);
        }
    }
}

/// What a request is part of.
pub(super) fn of(method: &str) -> Option<&'static str> {
    let mut features = FEATURES.iter();
    let found = features.find(|feature| feature.requests.contains(&method));
    found.map(|feature| feature.name)
}

/// What a notification of Vyne's is part of, for those it can do without.
pub(super) fn telling(method: &str) -> Option<&'static str> {
    match method {
        "workspace/didChangeConfiguration" => Some("configuration"),
        "textDocument/didSave" => Some("did-save"),
        "textDocument/willSave" => Some("will-save"),
        _ => None,
    }
}

/// What to leave out next for a server that would not start, of what it was
/// announced: what its reason names, else one of those least missed, else all the
/// rest. None once nothing is left to leave out.
pub(super) fn next(why: &str, capabilities: &Value) -> Vec<&'static str> {
    let there = || FEATURES.iter().filter(|one| announces(capabilities, one));
    let named = there().filter(|feature| {
        let mut paths = feature.announced.iter();
        paths.any(|path| why.contains(path.rsplit('/').next().unwrap_or(path)))
    });
    let named: Vec<_> = named.map(|feature| feature.name).collect();
    if !named.is_empty() {
        return named;
    }
    let spare = &FEATURES[..SPARE];
    if let Some(one) = spare.iter().find(|one| announces(capabilities, one)) {
        return vec![one.name];
    }
    there().map(|feature| feature.name).collect()
}

/// What to leave out for a server that ends before it has started, having done so
/// that often already: nothing at first, then those least missed, then everything.
pub(super) fn crashed(failures: usize, capabilities: &Value) -> Vec<&'static str> {
    let announced = |count: usize| {
        let some = FEATURES.iter().take(count);
        let there = some.filter(|one| announces(capabilities, one));
        there.map(|one| one.name).collect::<Vec<_>>()
    };
    let spare = announced(SPARE);
    match failures {
        0 => Vec::new(),
        1 if !spare.is_empty() => spare,
        _ => announced(FEATURES.len()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_server_is_spared_a_part_at_a_time() {
        let names: Vec<_> = FEATURES.iter().map(|feature| feature.name).collect();
        assert_eq!(names, vyne_core::SERVER_FEATURES);
        let mut params = json!({ "capabilities": {
            "window": { "workDoneProgress": true },
            "workspace": { "configuration": true },
            "textDocument": { "hover": {}, "typeDefinition": {} },
        } });
        // What the reason names, then the least missed, then the rest.
        let capabilities = &params["capabilities"];
        assert_eq!(next("no typeDefinition", capabilities), ["type-definition"]);
        assert_eq!(next("invalid params", capabilities), ["progress"]);
        let gone = |name: &str| ["progress", "configuration"].contains(&name);
        unannounced(&mut params, gone);
        let capabilities = &params["capabilities"];
        assert_eq!(next("?", capabilities), ["hover", "type-definition"]);
        unannounced(&mut params, |_| true);
        assert!(next("hover", &params["capabilities"]).is_empty());
        assert_eq!(of("codeLens/resolve"), Some("code-lens"));
    }
}
