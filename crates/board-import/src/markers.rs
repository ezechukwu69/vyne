//! Code markers (`TODO`, `FIXME`, `todo!()`) and skipped tests, read line by line. No
//! parser: a marker counts when a comment leader stands before it on its line, so a
//! string that says "TODO" does not.

use std::collections::HashMap;

use board_core::{KnowledgeKind, Stage};

use crate::candidate::{Class, ImportCandidate, Provenance, Source, Target, normalize};
use crate::{Options, Repo, Result, Scanner};

const CODE: &[&str] = &[
    "rs", "py", "js", "jsx", "ts", "tsx", "mjs", "go", "java", "kt", "c", "h", "cc", "cpp", "hpp",
    "cs", "swift", "rb", "php", "sh", "scm", "ss", "lua", "scala", "dart", "zig",
];
/// Directories that hold other people's code, or samples of ours.
const SKIPPED: &[&str] = &[
    "fixtures",
    "vendor",
    "node_modules",
    "target",
    "third_party",
];
const WORDS: &[&str] = &["TODO", "FIXME", "HACK", "XXX"];
const CONTEXT: usize = 2;

fn readable(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, ext)| ext);
    ext.is_some_and(|ext| CODE.contains(&ext))
        && !name.ends_with(".min.js")
        && !path.split('/').any(|part| SKIPPED.contains(&part))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where `word` stands in `line` as a whole word.
fn find_word(line: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = line[from..].find(word) {
        let start = from + at;
        let end = start + word.len();
        let before = line[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word(c));
        let after = line[end..].chars().next().is_none_or(|c| !is_word(c));
        if before && after {
            return Some(start);
        }
        from = end;
    }
    None
}

fn in_comment(before: &str) -> bool {
    let lead = before.trim_start();
    before.contains("//")
        || before.contains('#')
        || before.contains("/*")
        || before.contains("--")
        || before.contains(";;")
        || lead.starts_with('*')
}

/// What follows a marker: no owner in parentheses, no colon, no comment closer.
fn after_marker(rest: &str) -> String {
    let mut rest = rest.trim_start();
    if rest.starts_with('(')
        && let Some(close) = rest.find(')')
    {
        rest = &rest[close + 1..];
    }
    rest.trim_start_matches([':', '-', ' ', '\t'])
        .trim_end_matches("*/")
        .trim()
        .to_owned()
}

/// The name a definition on `line` gives, if it is one.
fn defined(line: &str) -> Option<String> {
    for introducer in ["fn ", "def ", "func ", "fun ", "void "] {
        if let Some(at) = find_word(line, introducer.trim()) {
            let rest = line[at + introducer.len() - 1..].trim_start();
            let rest = rest.strip_prefix('(').map_or(rest, |_| "");
            let name: String = rest.chars().take_while(|c| is_word(*c)).collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

fn enclosing(lines: &[&str], at: usize) -> Option<String> {
    (at.saturating_sub(60)..=at)
        .rev()
        .find_map(|i| defined(lines[i]))
}

fn following(lines: &[&str], at: usize) -> Option<String> {
    (at..lines.len().min(at + 6)).find_map(|i| defined(lines[i]))
}

fn context(lines: &[&str], at: usize) -> String {
    let from = at.saturating_sub(CONTEXT);
    let to = (at + CONTEXT + 1).min(lines.len());
    (from..to)
        .map(|i| format!("{}| {}", i + 1, lines[i].trim_end()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Counts how many of one key came before, so that two identical markers stay two items.
fn numbered(seen: &mut HashMap<String, usize>, key: String) -> String {
    let count = seen.entry(key.clone()).or_default();
    *count += 1;
    format!("{key}|{count}")
}

pub(crate) struct CodeMarkers;

impl Scanner for CodeMarkers {
    fn name(&self) -> &'static str {
        "code markers"
    }

    fn source(&self) -> Source {
        Source::CodeMarker
    }

    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>> {
        let mut found = Vec::new();
        for path in repo.files(options.max_files)? {
            if !readable(path) {
                continue;
            }
            let Some(text) = repo.read(path, options.max_file_bytes)? else {
                continue;
            };
            let lines: Vec<&str> = text.lines().collect();
            let mut seen = HashMap::new();
            for (at, line) in lines.iter().enumerate() {
                if let Some(candidate) = marker(path, &lines, at, line, &mut seen) {
                    found.push(candidate);
                }
            }
        }
        Ok(found)
    }
}

fn marker(
    path: &str,
    lines: &[&str],
    at: usize,
    line: &str,
    seen: &mut HashMap<String, usize>,
) -> Option<ImportCandidate> {
    let provenance = Provenance::file(Source::CodeMarker, path, at + 1);
    for word in WORDS {
        let Some(start) = find_word(line, word) else {
            continue;
        };
        if !in_comment(&line[..start]) {
            continue;
        }
        let text = after_marker(&line[start + word.len()..]);
        // A TODO is titled by what it says, so that a roadmap line saying the same matches.
        let title = match (text.is_empty(), *word) {
            (true, _) => format!("{word} at {path}:{}", at + 1),
            (false, "TODO") => text.clone(),
            (false, _) => format!("{word}: {text}"),
        };
        let (target, confidence) = match *word {
            "TODO" => (Target::Card { stage: Stage::Plan }, 60),
            "FIXME" => (
                Target::Knowledge {
                    kind: KnowledgeKind::KnownIssue,
                },
                65,
            ),
            "HACK" => (
                Target::Knowledge {
                    kind: KnowledgeKind::KnownIssue,
                },
                55,
            ),
            _ => (
                Target::Knowledge {
                    kind: KnowledgeKind::KnownIssue,
                },
                50,
            ),
        };
        let key = numbered(seen, format!("{path}|{word}|{}", normalize(&text)));
        return Some(ImportCandidate::new(
            Source::CodeMarker,
            &key,
            Class::Todo,
            target,
            &title,
            context(lines, at),
            confidence,
            provenance,
        ));
    }
    if path.ends_with(".rs") && !line.trim_start().starts_with("//") {
        for (name, target, confidence) in [
            ("todo!", Target::Card { stage: Stage::Plan }, 55),
            (
                "unimplemented!",
                Target::Knowledge {
                    kind: KnowledgeKind::KnownIssue,
                },
                60,
            ),
        ] {
            let Some(start) = line.find(&format!("{name}(")) else {
                continue;
            };
            let function = enclosing(lines, at).unwrap_or_default();
            let message = line[start..].split('"').nth(1).unwrap_or_default();
            let title = match (function.is_empty(), message.is_empty()) {
                (false, _) => format!("{name}() in {function}"),
                (true, false) => format!("{name}(): {message}"),
                (true, true) => format!("{name}() at {path}:{}", at + 1),
            };
            let key = numbered(
                seen,
                format!("{path}|{name}|{function}|{}", normalize(message)),
            );
            return Some(ImportCandidate::new(
                Source::CodeMarker,
                &key,
                Class::Todo,
                target,
                &title,
                context(lines, at),
                confidence,
                provenance,
            ));
        }
    }
    None
}

pub(crate) struct SkippedTests;

/// Text that marks a test as skipped, for the languages tests are written in.
const SKIPS: &[&str] = &[
    "#[ignore",
    "xit(",
    "xtest(",
    "xdescribe(",
    "it.skip(",
    "test.skip(",
    "describe.skip(",
    "@pytest.mark.skip",
    "@unittest.skip",
    "t.Skip(",
    "t.Skipf(",
    "t.SkipNow(",
    "@Disabled",
    "@Ignore",
];

impl Scanner for SkippedTests {
    fn name(&self) -> &'static str {
        "skipped tests"
    }

    fn source(&self) -> Source {
        Source::SkippedTest
    }

    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>> {
        let mut found = Vec::new();
        for path in repo.files(options.max_files)? {
            if !readable(path) {
                continue;
            }
            let Some(text) = repo.read(path, options.max_file_bytes)? else {
                continue;
            };
            let lines: Vec<&str> = text.lines().collect();
            let mut seen = HashMap::new();
            for (at, line) in lines.iter().enumerate() {
                let trimmed = line.trim_start();
                let Some(skip) = SKIPS.iter().find(|skip| trimmed.starts_with(**skip)) else {
                    continue;
                };
                let name = test_name(&lines, at, skip, trimmed);
                let title = match &name {
                    Some(name) => format!("Un-skip test {name}"),
                    None => format!("Un-skip the test at {path}:{}", at + 1),
                };
                let key = numbered(&mut seen, format!("{path}|{}", name.unwrap_or_default()));
                found.push(ImportCandidate::new(
                    Source::SkippedTest,
                    &key,
                    Class::Todo,
                    Target::Card { stage: Stage::Test },
                    &title,
                    context(&lines, at),
                    70,
                    Provenance::file(Source::SkippedTest, path, at + 1),
                ));
            }
        }
        Ok(found)
    }
}

/// The test's name: a string given to `it.skip("...")`, else the function around or
/// after the skip.
fn test_name(lines: &[&str], at: usize, skip: &str, line: &str) -> Option<String> {
    if skip.ends_with('(') {
        let quoted = line
            .split(['"', '\'', '`'])
            .nth(1)
            .filter(|name| !name.is_empty());
        if let Some(name) = quoted {
            return Some(name.to_owned());
        }
    }
    if skip.starts_with("t.Skip") {
        return enclosing(lines, at);
    }
    following(lines, at)
}
