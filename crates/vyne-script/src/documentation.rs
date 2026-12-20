//! What Vyne says about each function it gives Scheme, for help and the reference.

use std::collections::BTreeMap;

use crate::sources;

/// One function, written in Rust or Scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Documentation {
    pub name: String,
    /// The group it is listed under.
    pub category: String,
    /// The names of its arguments, separated by spaces.
    pub arguments: String,
    /// What it does and returns, and how it fails.
    pub description: String,
    /// Scheme that uses it. Within a command, `cx` is the command's context.
    pub example: String,
}

impl Documentation {
    /// The part that is missing, if any. Only the arguments may be empty.
    pub(crate) fn missing(&self) -> Option<&'static str> {
        [
            ("name", &self.name),
            ("category", &self.category),
            ("description", &self.description),
            ("example", &self.example),
        ]
        .into_iter()
        .find_map(|(part, text)| text.trim().is_empty().then_some(part))
    }
}

/// What the functions written in Scheme return, those that return something.
const RETURNED: [(&str, &str); 220] = [
    ("debug-adapters", "list of strings"),
    ("debug-start!", "integer"),
    ("%buffer-place", "string or #f"),
    ("%default-state-directory", "string"),
    ("%file-there?", "boolean"),
    ("%kept-bookmarks", "list of lists of strings"),
    ("%kill-choices", "list of lists of strings"),
    ("%kill-whole", "string"),
    ("%kept-projects", "list of strings"),
    ("%added-projects", "list of strings"),
    ("%add-project!", "string"),
    ("add-project!", "string"),
    ("%known-candidates", "list of lists of strings"),
    ("%marked-root", "string or #f"),
    ("%new-listing!", "integer"),
    ("%project-candidates", "list of lists of strings"),
    ("%project-entry", "list or #f"),
    ("%project-markers", "list of strings"),
    (
        "%project-matches",
        "list of a list of strings, an integer and a boolean",
    ),
    ("%project-grep", "list of lists of strings"),
    ("%outside-grant", "list of strings"),
    ("%outside-grants", "list of lists of strings"),
    ("%outside-revoke", "string"),
    ("%tags", "list of lists of strings"),
    ("%spell-check", "list of integers"),
    ("%spell-suggest", "list of strings"),
    ("%run-tool", "list of strings"),
    ("%lint-lines", "list of lists of strings"),
    ("%tool-found?", "boolean"),
    ("%project-path", "string"),
    ("%project-settings-text", "string or #f"),
    ("%project-source", "procedure"),
    ("%project-state", "string"),
    ("%projects-but", "list of strings"),
    ("%read-settings", "list of lists"),
    ("%size-written", "string"),
    ("%without-slash", "string"),
    ("apply-file-changes", "list of lists of two strings"),
    ("bookmarks", "list of lists of strings"),
    ("find-bookmark", "list of strings or #f"),
    ("link-at", "string or #f"),
    ("loaded-packages", "list of strings"),
    ("planned-file-changes", "list of lists of two strings"),
    ("prompt-history", "list of strings"),
    ("query-replace-matches", "list of strings"),
    ("regexp-lines", "list of lists of four strings"),
    ("replace-regexp-lines", "list of strings"),
    ("take-file-changes", "list of lists of two strings"),
    ("buffer-setting", "boolean, integer, string or symbol"),
    ("cancel-task!", "boolean"),
    ("changed-lines", "list of lists of three strings"),
    ("check-file-changes", "list of lists of two strings"),
    ("current-project", "string or #f"),
    ("default-directory", "string"),
    ("define-command", "command"),
    ("define-helper-command", "command"),
    ("define-interactive", "command"),
    ("define-major-mode", "command"),
    ("define-menu", "command"),
    ("define-minor-mode", "command"),
    (
        "definition-place",
        "list of a string, a string and an integer, or #f",
    ),
    ("definition-source", "list of two strings or #f"),
    ("display-buffer-function", "procedure"),
    ("function-documentation", "list of strings or #f"),
    ("function-names", "list of strings"),
    ("grammar-names", "list of strings"),
    ("git-changes", "list of lists"),
    ("git-statuses", "list of lists of two strings"),
    ("vc-root", "list of two strings or #f"),
    ("vc-home-path", "string"),
    ("vc-git-status", "list of lists of strings"),
    ("vc-git-file-hunks", "list of lists of strings"),
    ("vc-git-numstat", "list of lists of strings"),
    ("vc-git-renamed-hunks", "list of lists of strings"),
    ("vc-git-untracked-hunks", "list of lists of strings"),
    ("vc-git-unmerged-hunks", "list of lists of strings"),
    ("vc-git-trash-ready", "boolean"),
    ("vc-git-recent", "list of lists of strings"),
    ("vc-jj-status", "list of lists of strings"),
    ("vc-jj-file-hunks", "list of lists of strings"),
    ("vc-jj-log", "list of lists of strings"),
    ("vc-jj-show", "list of strings"),
    ("vc-jj-operations", "list of lists of strings"),
    ("vc-jj-bookmarks", "list of lists of strings"),
    ("vc-jj-workspaces", "list of lists of strings"),
    ("vc-jj-remotes", "list of lists of strings"),
    ("vc-jj-description", "string"),
    ("vc-jj-push-plan", "list of lists of strings"),
    ("vc-jj-command", "list of strings"),
    ("vc-jj-summary", "list of strings"),
    ("vc-jj-take-snapshot", "string"),
    ("vc-jj-write-message", "string"),
    ("vc-git-log", "list of lists of strings"),
    ("vc-log-lines", "list of two lists of strings"),
    ("vc-git-act", "string"),
    ("vc-git-branches", "list of lists of strings"),
    ("vc-git-worktrees", "list of lists of strings"),
    ("vc-git-worktree-paths", "list of lists of strings"),
    ("vc-git-branch-act", "string"),
    ("vc-git-worktree-act", "string"),
    ("vc-git-remotes", "list of strings"),
    ("vc-git-operation", "list of strings"),
    ("vc-git-blame", "list of lists of strings"),
    ("vc-blame-age", "string"),
    ("vc-blame-pull-of", "string"),
    ("vc-git-bisect", "list of lists of strings"),
    ("vc-git-conflicts", "list of strings"),
    ("vc-git-behind", "string"),
    ("vc-git-command", "list of strings"),
    ("vc-git-summary", "list of strings"),
    ("vc-git-stashes", "list of lists of strings"),
    ("vc-git-stash-preview", "list of strings"),
    ("vc-git-file-versions", "list of lists of strings"),
    ("vc-git-file-version-lines", "list of lists of strings"),
    ("vc-git-file-restore", "string"),
    ("vc-merge-files", "list of lists of strings"),
    ("vc-merge-open", "list of strings"),
    ("vc-merge-labels", "list of strings"),
    ("vc-merge-choose", "list of strings"),
    ("vc-merge-standing", "list of lists of strings"),
    ("vc-merge-taken", "list of lists of strings"),
    ("vc-merge-markers", "list of strings"),
    ("vc-merge-panes", "list of strings"),
    ("vc-merge-resolve", "string"),
    ("vc-merge-conflicts", "list of lists of strings"),
    ("vc-merge-act", "list of strings"),
    ("vc-merge-side-diff", "string"),
    ("vc-askpass-next", "list of strings"),
    ("vc-askpass-answer", "boolean"),
    ("vc-mergetool-asked", "list of lists of strings"),
    ("vc-mergetool-open", "list of strings"),
    ("vc-mergetool-resolve", "string"),
    ("vc-mergetool-leave", "string"),
    ("vc-jj-mergetool-open", "list of strings"),
    ("vc-jj-conflict-labels", "list of strings"),
    ("vc-jj-change-line", "list of strings"),
    ("vc-diffedit-asked", "list of lists of strings"),
    ("vc-diffedit-open", "list of lists of strings"),
    ("vc-diffedit-apply", "string"),
    ("vc-diffedit-cancel", "string"),
    ("vc-git-rebase-todo", "list of strings"),
    ("vc-git-rebase-todo-for", "list of strings"),
    ("vc-git-commit-parents", "list of strings"),
    ("vc-git-rebase-save", "string"),
    ("vc-git-rebase-forget", "boolean"),
    ("vc-git-squash-message", "string"),
    ("vc-strip-userinfo", "string"),
    ("vc-now-ms", "integer"),
    ("vc-git-hooks", "list of strings"),
    ("vc-git-hook-text", "string"),
    ("vc-git-diff", "list of strings"),
    ("vc-git-diff-with", "list of strings"),
    ("vc-diff-hunk-text", "list of strings"),
    ("vc-git-integration-base", "list of strings"),
    ("vc-git-log-total", "string"),
    ("vc-git-staged-diff", "string"),
    ("forge-of", "list of strings"),
    ("forge-pull-for-branch", "string"),
    ("forge-review", "list of strings"),
    ("forge-changes", "list of strings"),
    ("forge-check-log", "list of strings"),
    ("forge-check-rerun", "string"),
    ("forge-signin", "list of strings"),
    ("forge-cached", "list of strings"),
    ("forge-refresh", "list of strings"),
    ("forge-topic-cached", "list of strings"),
    ("forge-topic", "list of strings"),
    ("forge-act", "list of strings"),
    ("forge-draft", "string"),
    ("forge-draft!", "void"),
    ("forge-pull-draft", "list of strings"),
    ("forge-pull-line", "string"),
    ("forge-merge-facts", "list of strings"),
    ("forge-checkout", "string"),
    ("forge-ago", "string"),
    ("forge-agent-review", "list of strings"),
    ("forge-anchor", "list of strings"),
    ("forge-keep-token", "string"),
    ("forge-suggestions", "list of lists"),
    ("hook-data", "list of strings"),
    ("ignored-entries", "list of strings"),
    ("known-projects", "list of strings"),
    ("list-directory", "list of two integers"),
    ("listing-entries", "list of lists of strings"),
    ("listing-entry", "list of strings or #f"),
    ("menu-action", "menu entry"),
    ("menu-destructive", "menu entry"),
    ("menu-option", "menu entry"),
    ("menu-submenu", "menu entry"),
    ("menu-switch", "menu entry"),
    ("menu-unavailable", "menu entry"),
    ("open-projects", "list of strings"),
    ("project-buffers", "list of strings"),
    ("project-data", "string or #f"),
    ("project-data-keys", "list of strings"),
    ("project-directory", "string"),
    ("project-name", "string"),
    ("project-root", "string or #f"),
    ("project-state", "any value, or #f"),
    ("read-buffer", "reader"),
    ("read-choice", "reader"),
    ("read-file", "reader"),
    ("read-number", "reader"),
    ("read-text", "reader"),
    ("running-tasks", "list of lists of an integer and a string"),
    ("setting", "boolean, integer, string or symbol"),
    ("setting-documentation", "string or #f"),
    ("setting-names", "list of strings"),
    ("start-task!", "integer"),
    ("theme-names", "list of strings"),
    ("ui-event-context", "context or #f"),
    ("ui-event-key", "string"),
    ("ui-event-name", "string"),
    ("ui-event-surface", "string"),
    ("ui-event-value", "string"),
    ("ui-model-cursor", "string"),
    ("ui-schema-version", "integer"),
    ("ui-state", "hash map or #f"),
    ("vyne-api-version", "integer"),
    ("vyne-source", "string or #f"),
];

/// A Rust helper's result, as Scheme sees it.
fn scheme_type(rust: &str) -> Option<String> {
    let of = |wrapper| rust.strip_prefix(wrapper)?.strip_suffix('>');
    if let Some(inner) = of("Option<") {
        return Some(format!("{} or #f", scheme_type(inner)?));
    }
    if let Some(inner) = of("Vec<") {
        let inner = scheme_type(inner)?;
        return Some(match inner.strip_prefix("list ") {
            Some(of) => format!("list of lists {of}"),
            None => format!("list of {inner}s"),
        });
    }
    match rust {
        "bool" => Some("boolean".to_owned()),
        "String" => Some("string".to_owned()),
        // One of several kinds.
        "SteelVal" => Some("value".to_owned()),
        "usize" | "isize" => Some("integer".to_owned()),
        _ => None,
    }
}

/// The result in the signature of the Rust helper of a name.
fn helper_result(name: &str) -> Option<String> {
    let source = sources::helper(name)?.text;
    let signature = source.split(" {").next()?;
    // A free function that answers nothing has no arrow.
    let Some((_, result)) = signature.rsplit_once("-> ") else {
        return Some("()".to_owned());
    };
    let result = result.trim();
    match result.strip_prefix("Result<") {
        Some(result) => Some(result.strip_suffix(", String>")?.to_owned()),
        // A free function may answer without a way to fail.
        None => Some(result.to_owned()),
    }
}

/// What the function of Vyne's of a name returns, or None if it returns nothing.
pub fn returns(name: &str) -> Option<String> {
    match RETURNED.iter().find(|(function, _)| *function == name) {
        Some((_, returned)) => Some((*returned).to_owned()),
        None => scheme_type(&helper_result(name)?),
    }
}

/// Plain text as Markdown shows it unchanged: descriptions name buffers such as
/// `*help*` and hooks such as `<mode>-hook`.
fn literal(text: &str) -> String {
    let mut markdown = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '`' | '*' | '_' | '<' | '[') {
            markdown.push('\\');
        }
        markdown.push(character);
    }
    markdown
}

/// The reference pages, as file names and their contents: one page per category and
/// an index of them.
pub fn reference(functions: &[Documentation]) -> BTreeMap<String, String> {
    let mut categories: BTreeMap<&str, BTreeMap<&str, &Documentation>> = BTreeMap::new();
    for function in functions {
        categories
            .entry(&function.category)
            .or_default()
            .insert(&function.name, function);
    }
    let notice = "<!-- Generated from the functions' documentation; do not edit. -->\n\n";
    let mut index = format!("{notice}# Scheme function reference\n\n");
    let mut pages = BTreeMap::new();
    for (category, functions) in categories {
        index += &format!("- [{category}]({category}.md)\n");
        let mut page = format!("{notice}# Scheme functions: {category}\n");
        for function in functions.values() {
            let call = format!("{} {}", function.name, function.arguments);
            page += &format!(
                "\n## `{}`\n\n```scheme\n({})\n```\n\n{}\n\nExample:\n\n```scheme\n{}\n```\n",
                function.name,
                call.trim_end(),
                literal(&function.description),
                function.example,
            );
        }
        pages.insert(format!("{category}.md"), page);
    }
    pages.insert("index.md".to_owned(), index);
    pages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers;

    #[test]
    fn what_every_helper_returns_has_a_name_in_scheme() {
        for function in helpers::documentation() {
            // Those of Vyne's own workings are not listed for anyone.
            if function.category == "internal" {
                continue;
            }
            let result = helper_result(&function.name);
            let result = result.unwrap_or_else(|| panic!("{}: no result", function.name));
            let known = result == "()" || scheme_type(&result).is_some();
            assert!(known, "{}: {result}", function.name);
        }
        assert_eq!(returns("buffer-name").as_deref(), Some("string"));
        assert_eq!(returns("mark").as_deref(), Some("list of integers or #f"));
        assert_eq!(
            returns("key-bindings").as_deref(),
            Some("list of lists of strings")
        );
        assert_eq!(returns("message!"), None);
    }
}
