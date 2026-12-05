//! Font lock: rules that scripts declare, saying which text is shown in which face. A
//! pattern is matched as a view is made, over the lines it shows. A procedure is asked
//! about lines beside typing, and what it said of each is remembered. So typing never
//! waits for a script. See `docs/features/font-lock.md`.

use std::collections::HashMap;
use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::editor::{BufferMatch, RequestId};

/// The most rules there may be, Vyne's own for directory listings and compiling
/// among them.
pub const LOCKS: usize = 250;
/// The longest pattern of a rule, in bytes.
const PATTERN: usize = 1000;
/// The most memory one pattern may be compiled into, in bytes.
const COMPILED: usize = 1 << 20;

/// The most lines a procedure is asked about at a time.
const ASKED: usize = 200;
/// How many bytes of lines are remembered for a procedure before it starts afresh.
const REMEMBERED: usize = 4 << 20;
/// How many runs of a procedure in a row may fail before its rule is removed.
const FAILURES: u8 = 3;

/// The most lines [`regexp_lines`] finds.
const FOUND: usize = 10_000;

/// The lines of a text that one of some patterns fits, the first that does counting:
/// for each the number of the line from zero, then what the first three groups of the
/// pattern hold, empty for one that holds nothing.
pub fn regexp_lines(patterns: &[String], text: &str) -> Result<Vec<Vec<String>>, String> {
    regexp_groups(patterns, text, 3)
}

/// As [`regexp_lines`], with as many groups as asked for.
pub fn regexp_groups(
    patterns: &[String],
    text: &str,
    groups: usize,
) -> Result<Vec<Vec<String>>, String> {
    let compiled = patterns.iter().map(|pattern| {
        if pattern.len() > PATTERN {
            return Err(format!("a pattern is longer than {PATTERN} bytes"));
        }
        let mut builder = RegexBuilder::new(pattern);
        let built = builder.size_limit(COMPILED).build();
        built.map_err(|error| error.to_string())
    });
    let compiled: Vec<Regex> = compiled.collect::<Result<_, _>>()?;
    let lines = text.lines().enumerate();
    let found = lines.filter_map(|(number, line)| {
        let held = compiled.iter().find_map(|pattern| pattern.captures(line))?;
        let group = |at| held.get(at).map_or("", |found| found.as_str()).to_owned();
        let mut one = vec![number.to_string()];
        one.extend((1..=groups).map(group));
        Some(one)
    });
    Ok(found.take(FOUND).collect())
}

/// Text in the buffers a rule is about, to be shown in a face.
#[derive(Clone, Debug)]
pub struct Lock {
    /// What tells it from the other rules.
    pub name: String,
    pub buffers: BufferMatch,
    matcher: Matcher,
    pub face: String,
}

/// How a rule says which text.
#[derive(Clone, Debug)]
enum Matcher {
    /// What a pattern matches, or a group of it; 0 is all of a match.
    Pattern { pattern: Regex, group: usize },
    /// What a script's procedure of the rule's name says of each line.
    Procedure,
}

/// Something a script declares about font lock.
#[derive(Clone, Debug)]
pub enum LockChange {
    /// Adds a rule, in place of any of its name, over those there are.
    Add(Lock),
    Remove(String),
}

impl Lock {
    pub fn new(
        name: String,
        buffers: BufferMatch,
        pattern: &str,
        group: usize,
        face: String,
    ) -> Result<Self, String> {
        let rule = Self::procedure(name, buffers, face)?;
        if pattern.len() > PATTERN {
            return Err(format!("a pattern has at most {PATTERN} bytes"));
        }
        let pattern = RegexBuilder::new(pattern)
            .size_limit(COMPILED)
            .build()
            .map_err(|error| error.to_string())?;
        if group >= pattern.captures_len() {
            return Err(format!("the pattern has no group {group}"));
        }
        let matcher = Matcher::Pattern { pattern, group };
        Ok(Self { matcher, ..rule })
    }

    /// A rule whose text a procedure picks out.
    pub fn procedure(name: String, buffers: BufferMatch, face: String) -> Result<Self, String> {
        if matches!(buffers, BufferMatch::Predicate) {
            return Err("font lock does not ask procedures about buffers yet".to_owned());
        }
        Ok(Self {
            name,
            buffers,
            matcher: Matcher::Procedure,
            face,
        })
    }

    /// Whether it is a procedure that has to be asked.
    pub fn asks(&self) -> bool {
        matches!(self.matcher, Matcher::Procedure)
    }

    /// The stretches of a line that a pattern shows in the face, in order; none of a
    /// rule that is a procedure.
    pub fn found<'a>(&'a self, line: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut matching = match &self.matcher {
            Matcher::Pattern { pattern, group } => {
                Some((pattern, *group, pattern.capture_locations()))
            }
            Matcher::Procedure => None,
        };
        let mut from = 0;
        std::iter::from_fn(move || {
            let (pattern, group, places) = matching.as_mut()?;
            while from <= line.len() {
                let whole = pattern.captures_read_at(places, line, from)?;
                // Past an empty match, the next is looked for a character further on.
                from = match whole.is_empty() {
                    true => {
                        whole.end() + line[whole.end()..].chars().next().map_or(1, char::len_utf8)
                    }
                    false => whole.end(),
                };
                match places.get(*group) {
                    Some((start, end)) if start < end => return Some(start..end),
                    _ => {}
                }
            }
            None
        })
    }
}

/// What a rule's procedure has said, and what it is being asked.
#[derive(Debug, Default)]
struct Said {
    /// The stretches of each line it has answered for, in bytes.
    lines: HashMap<String, Vec<Range<usize>>>,
    bytes: usize,
    asked: Option<(RequestId, Vec<String>)>,
    failures: u8,
}

/// The rules in the order they are drawn, each over those before it, and what those
/// that are procedures have said.
#[derive(Debug, Default)]
pub struct Locks {
    rules: Vec<Lock>,
    said: HashMap<String, Said>,
}

impl Locks {
    pub(crate) fn apply(&mut self, change: LockChange) {
        let name = match &change {
            LockChange::Add(lock) => &lock.name,
            LockChange::Remove(name) => name,
        };
        self.rules.retain(|old| old.name != *name);
        self.said.remove(name);
        if let LockChange::Add(lock) = change {
            self.rules.push(lock);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Lock> {
        self.rules.iter()
    }

    /// What the procedure of a rule has said of a line, if it has answered for it.
    pub(crate) fn said(&self, name: &str, line: &str) -> Option<&[Range<usize>]> {
        self.said.get(name)?.lines.get(line).map(Vec::as_slice)
    }

    /// Notes that a rule's procedure is wanted for some lines, and gives those it is
    /// to be asked about now: none while it is still at others.
    pub(crate) fn ask(
        &mut self,
        name: &str,
        mut lines: Vec<String>,
        request: RequestId,
    ) -> Option<Vec<String>> {
        if !self
            .rules
            .iter()
            .any(|rule| rule.name == name && rule.asks())
        {
            return None;
        }
        let said = self.said.entry(name.to_owned()).or_default();
        if said.asked.is_some() {
            return None;
        }
        lines.retain(|line| !said.lines.contains_key(line));
        lines.sort_unstable();
        lines.dedup();
        lines.truncate(ASKED);
        if lines.is_empty() {
            return None;
        }
        said.asked = Some((request, lines.clone()));
        Some(lines)
    }

    /// Takes in what a procedure said, if its rule is still there. Gives the rule's
    /// name and why, if it has failed so often that the rule is now removed.
    pub(crate) fn answered(
        &mut self,
        request: RequestId,
        result: Result<Vec<String>, String>,
    ) -> Option<(String, String)> {
        let (name, said) = self.said.iter_mut().find(|(_, said)| {
            said.asked
                .as_ref()
                .is_some_and(|(asked, _)| *asked == request)
        })?;
        let (_, lines) = said.asked.take()?;
        let result = result.and_then(|found| {
            if found.len() != lines.len() {
                return Err("it did not answer for each line".to_owned());
            }
            let found = lines.iter().zip(&found);
            let found: Result<Vec<_>, String> = found
                .map(|(line, written)| stretches(line, written))
                .collect();
            found
        });
        match result {
            Ok(found) => {
                said.failures = 0;
                if said.bytes > REMEMBERED {
                    said.lines.clear();
                    said.bytes = 0;
                }
                for (line, found) in lines.into_iter().zip(found) {
                    said.bytes += line.len();
                    said.lines.insert(line, found);
                }
                None
            }
            Err(why) => {
                said.failures += 1;
                if said.failures < FAILURES {
                    return None;
                }
                let name = name.clone();
                // shortcut: scripts still count the name towards LOCKS until it is
                // declared again; tell them if removed rules ever fill the limit.
                self.apply(LockChange::Remove(name.clone()));
                Some((name, why))
            }
        }
    }
}

/// The bytes of a line that its stretches cover, written as the character where each
/// starts and the one it ends before, in turn, with spaces between.
fn stretches(line: &str, written: &str) -> Result<Vec<Range<usize>>, String> {
    let ends = std::iter::once(line.len());
    let places: Vec<usize> = line.char_indices().map(|(at, _)| at).chain(ends).collect();
    let numbers: Result<Vec<usize>, _> = written.split_whitespace().map(str::parse).collect();
    let numbers = numbers.map_err(|_| "a stretch is two numbers of characters".to_owned())?;
    let pairs = numbers.chunks(2).map(|pair| match *pair {
        [from, to] if from <= to && to < places.len() => Ok(places[from]..places[to]),
        _ => Err("it gave a stretch that is not within its line".to_owned()),
    });
    let mut found: Vec<Range<usize>> = pairs.collect::<Result<_, _>>()?;
    found.retain(|stretch| !stretch.is_empty());
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(pattern: &str, group: usize, line: &str) -> Vec<(usize, usize)> {
        let face = "f".to_owned();
        let lock = Lock::new("a".to_owned(), BufferMatch::Any, pattern, group, face);
        let lock = lock.unwrap();
        lock.found(line)
            .map(|found| (found.start, found.end))
            .collect()
    }

    #[test]
    fn a_rule_finds_each_match_or_a_group_of_it() {
        assert_eq!(found("ab", 0, "ab cab"), [(0, 2), (4, 6)]);
        let named = found(r"TODO\((\w+)\)", 1, "TODO(ann) TODO(bo)");
        assert_eq!(named, [(5, 8), (15, 17)]);
        // Empty matches show nothing, and do not stop the search.
        assert_eq!(found("x*", 0, "é x xx"), [(3, 4), (5, 7)]);
        // A group that takes no part in a match shows nothing.
        assert_eq!(found("a(b)?", 1, "a ab"), [(3, 4)]);
        assert_eq!(found("^a$", 0, "a"), [(0, 1)]);
    }

    #[test]
    fn a_procedure_is_asked_once_and_remembered_until_it_keeps_failing() {
        let mut locks = Locks::default();
        let rule = Lock::procedure("p".to_owned(), BufferMatch::Any, "f".to_owned()).unwrap();
        locks.apply(LockChange::Add(rule));
        let lines = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect();
        let asked = locks.ask("p", lines(&["é b", "é b", "a"]), RequestId(1));
        assert_eq!(asked.unwrap(), ["a", "é b"]);
        // Not again while it is at them.
        assert!(locks.ask("p", lines(&["c"]), RequestId(2)).is_none());
        let found = vec![String::new(), "2 3".to_owned()];
        assert!(locks.answered(RequestId(1), Ok(found)).is_none());
        let said = locks.said("p", "é b").unwrap();
        assert_eq!((said.len(), said[0].clone()), (1, 3..4));
        assert!(locks.ask("p", lines(&["a"]), RequestId(3)).is_none());
        // A stretch outside the line is a failure, as an error is.
        for (request, result) in [
            (4, Ok(vec!["0 2".to_owned()])),
            (5, Err("no".to_owned())),
            (6, Ok(Vec::new())),
        ] {
            assert!(locks.ask("p", lines(&["c"]), RequestId(request)).is_some());
            let removed = locks.answered(RequestId(request), result);
            assert_eq!(removed.is_some(), request == 6);
        }
        assert_eq!(locks.iter().count(), 0);
    }

    #[test]
    fn rules_that_cannot_work_are_refused() {
        let refused = |buffers, pattern: &str, group| {
            Lock::new("a".to_owned(), buffers, pattern, group, "f".to_owned()).unwrap_err()
        };
        assert!(refused(BufferMatch::Any, "(", 0).contains("unclosed"));
        assert!(refused(BufferMatch::Any, "a", 1).contains("no group 1"));
        assert!(refused(BufferMatch::Predicate, "a", 0).contains("procedures"));
        let long = "a".repeat(PATTERN + 1);
        assert!(refused(BufferMatch::Any, &long, 0).contains("at most"));
        assert!(refused(BufferMatch::Any, r"\w{1000}{1000}", 0).contains("size limit"));
    }
}
