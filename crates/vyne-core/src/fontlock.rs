//! Font lock: rules that scripts declare as data, saying which text is shown in which
//! face. They are matched as a view is made, over the lines it shows, so that typing
//! never waits for a script. See `docs/features/font-lock.md`.

use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::editor::BufferMatch;

/// The most rules there may be.
pub const LOCKS: usize = 100;
/// The longest pattern of a rule, in bytes.
const PATTERN: usize = 1000;
/// The most memory one pattern may be compiled into, in bytes.
const COMPILED: usize = 1 << 20;

/// Text that a pattern matches, in the buffers it is about, to be shown in a face.
#[derive(Clone, Debug)]
pub struct Lock {
    /// What tells it from the other rules.
    pub name: String,
    pub buffers: BufferMatch,
    pattern: Regex,
    /// Which part of a match is shown so: a group of the pattern, or 0 for all of it.
    group: usize,
    pub face: String,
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
        if matches!(buffers, BufferMatch::Predicate) {
            return Err("font lock does not ask procedures about buffers yet".to_owned());
        }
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
        Ok(Self {
            name,
            buffers,
            pattern,
            group,
            face,
        })
    }

    /// The stretches of a line that are shown in the face, in order.
    pub fn found<'a>(&'a self, line: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut places = self.pattern.capture_locations();
        let mut from = 0;
        std::iter::from_fn(move || {
            while from <= line.len() {
                let whole = self.pattern.captures_read_at(&mut places, line, from)?;
                // Past an empty match, the next is looked for a character further on.
                from = match whole.is_empty() {
                    true => {
                        whole.end() + line[whole.end()..].chars().next().map_or(1, char::len_utf8)
                    }
                    false => whole.end(),
                };
                match places.get(self.group) {
                    Some((start, end)) if start < end => return Some(start..end),
                    _ => {}
                }
            }
            None
        })
    }
}

/// The rules in the order they are drawn: each over those before it.
#[derive(Debug, Default)]
pub struct Locks(Vec<Lock>);

impl Locks {
    pub(crate) fn apply(&mut self, change: LockChange) {
        let name = match &change {
            LockChange::Add(lock) => &lock.name,
            LockChange::Remove(name) => name,
        };
        self.0.retain(|old| old.name != *name);
        if let LockChange::Add(lock) = change {
            self.0.push(lock);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Lock> {
        self.0.iter()
    }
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
