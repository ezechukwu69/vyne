//! What formatters and linters came to, put in a buffer.

use super::*;
use crate::compare;
use crate::language::{Diagnostic, Finding, Severity};

/// How long finding which lines differ may take, past which all that is between the
/// first and the last difference is replaced.
const COMPARING: std::time::Duration = std::time::Duration::from_millis(200);

/// The edits that make `old` into `new`, keeping what is alike, so that selections in
/// lines that stay where they are stay too.
fn edits(old: &str, new: &str) -> Vec<Edit> {
    let until = std::time::Instant::now() + COMPARING;
    let stop = || std::time::Instant::now() > until;
    let Some(changes) = compare::changes(old, new, &stop) else {
        return revert::difference(old, new).into_iter().collect();
    };
    let starts = |text: &str| {
        let mut starts = vec![0];
        starts.extend(text.split_inclusive('\n').scan(0, |at, line| {
            *at += line.len();
            Some(*at)
        }));
        starts
    };
    let (a, b) = (starts(old), starts(new));
    changes
        .into_iter()
        .filter_map(|change| {
            let from = a[change.old.start];
            let was = &old[from..a[change.old.end]];
            let now = &new[b[change.new.start]..b[change.new.end]];
            let mut edit = revert::difference(was, now)?;
            edit.start += from;
            edit.end += from;
            Some(edit)
        })
        .collect()
}

impl Editor {
    /// Makes a buffer hold what a tool made of the text of a version, as one change,
    /// unless it has changed since. Tells `formatted` and `done`, `unchanged`, `stale`
    /// or `refused`.
    #[expect(clippy::too_many_arguments, reason = "the parts of one ProjectAction")]
    pub(super) fn reformat(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        version: u64,
        text: &str,
        save: bool,
        then: &str,
        effects: &mut Vec<Effect>,
    ) {
        let user = self.sessions.get(&session).map(|state| state.user);
        let said = match self.buffers.get_mut(&buffer) {
            None => "refused",
            Some(open) if open.read_only => "refused",
            // shortcut: a result for an older text is dropped, not rebased onto the new
            // one; rebase if typing while a slow formatter runs proves common.
            Some(open) if open.buffer.version().number() != version => "stale",
            Some(open) => {
                let Some(user) = user else {
                    return;
                };
                let changes = edits(&open.buffer.text().to_string(), text);
                if changes.is_empty() {
                    "unchanged"
                } else {
                    let applied = ChangeSet::new(changes).ok().and_then(|changes| {
                        let origin = Origin::from(Author::User(user)).via("format");
                        let transaction = Transaction::new(open.buffer.version(), changes, origin);
                        open.buffer.apply(transaction).ok()
                    });
                    match applied {
                        Some(applied) => {
                            report(buffer, applied, effects);
                            "done"
                        }
                        None => "refused",
                    }
                }
            }
        };
        if save && said == "done" {
            self.save_quietly(session, buffer, effects);
        }
        if !then.is_empty() {
            let data = ["formatted", said].map(str::to_owned).to_vec();
            self.run(session, then, Asked::About(&data), effects);
        }
    }

    /// Takes in all that a linter found in the text of a version, in place of what it
    /// found before. What was found in an older text is dropped, as the next run says.
    pub(super) fn linted(
        &mut self,
        buffer: BufferId,
        version: u64,
        source: String,
        found: Vec<Finding>,
    ) {
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        if open.buffer.version().number() != version {
            return;
        }
        let text = open.buffer.text();
        let found = found
            .into_iter()
            .map(|one| {
                let line = one.line.saturating_sub(1).min(text.line_count() - 1);
                let range = text.line_range(line);
                let said = text.slice(range.clone()).unwrap_or_default();
                // The column counts characters from one.
                let column = said
                    .chars()
                    .take(one.column.saturating_sub(1))
                    .map(char::len_utf8)
                    .sum::<usize>();
                let start = range.start + column;
                let rest = &said[column..];
                let word = rest
                    .find(|c: char| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(rest.len());
                let word = word.max(rest.chars().next().map_or(0, char::len_utf8));
                let end = (start + word).min(range.end).max(start);
                Diagnostic {
                    range: start..end,
                    severity: match one.severity.as_str() {
                        "error" => Severity::Error,
                        "information" | "info" | "note" => Severity::Information,
                        "hint" => Severity::Hint,
                        _ => Severity::Warning,
                    },
                    message: one.message,
                    source: source.clone(),
                    code: one.code,
                    unused: false,
                    deprecated: false,
                }
            })
            .collect();
        self.languages.lint(buffer, &open.buffer, source, found);
        self.diagnostics_changed(false);
    }

    /// Tells a command everything that is said to be wrong, in the open buffers and
    /// in files that are not open: `diagnostics`, then for each its file or buffer
    /// name, line from one, column in bytes, severity, message and source.
    pub(super) fn list_diagnostics(
        &mut self,
        session: SessionId,
        then: &str,
        effects: &mut Vec<Effect>,
    ) {
        // One file's after another, by name and then by place in it.
        let mut all: Vec<(String, usize, usize, [String; 3])> = Vec::new();
        for (&id, open) in &self.buffers {
            let name = open
                .path()
                .map_or_else(|| open.name.clone(), |path| path.display().to_string());
            let text = open.buffer.text();
            for one in self.languages.diagnostics(id, &open.buffer) {
                let line = text.line_of(one.range.start);
                let column = one.range.start - text.line_range(line).start;
                let rest = [
                    severity_name(one.severity).to_owned(),
                    one.message.clone(),
                    one.source.clone(),
                ];
                all.push((name.clone(), line, column, rest));
            }
        }
        for ((path, _), found) in &self.languages.unopened {
            let name = path.display().to_string();
            for one in found {
                let rest = [
                    severity_name(one.severity).to_owned(),
                    one.message.clone(),
                    one.source.clone(),
                ];
                all.push((name.clone(), one.line, one.column, rest));
            }
        }
        all.sort_by(|a, b| (&a.0, a.1, a.2).cmp(&(&b.0, b.1, b.2)));
        let mut data = vec!["diagnostics".to_owned()];
        for (name, line, column, [severity, message, source]) in all {
            data.extend([
                name,
                (line + 1).to_string(),
                column.to_string(),
                severity,
                message,
                source,
            ]);
        }
        self.run(session, then, Asked::About(&data), effects);
    }
}

fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Information => "information",
        Severity::Hint => "hint",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_differs_is_replaced_line_by_line() {
        let found = edits("a\n  b\nc\nd\n", "a\nb\nc\ndd\n");
        let found: Vec<_> = found
            .iter()
            .map(|one| (one.start, one.end, one.text.as_str()))
            .collect();
        assert_eq!(found, [(2, 4, ""), (9, 9, "d")]);
    }
}
