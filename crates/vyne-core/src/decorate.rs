//! What plugins draw on text without changing it: marks in the gutter, text at the end
//! of a line or above it, faces over a stretch, and which status items can be clicked.
//! Each belongs to an owner (the package that was loading, else `user`) and a key, and
//! is taken back with its owner. Views are built from these as data; no script runs.

use std::collections::BTreeMap;

use crate::BufferId;
use crate::change::{Assoc, ChangeSet};
use crate::text::Text;

/// The most decorations one buffer holds, and the most clickable status items.
pub const MAX_PER_BUFFER: usize = 5_000;
pub const MAX_ACTIONS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A mark in the gutter.
    Gutter,
    /// Text after the line's own.
    End,
    /// A row above the line that names a command to run.
    Above,
    /// Text before the line's own, kept in a column of its own (a blame margin).
    Margin,
    /// A row of its own after the line's rows.
    Below,
    /// A face over bytes `start..end` of the buffer.
    Range { start: usize, end: usize },
    /// Text (Markdown) shown beside a cursor that is within bytes `start..end`.
    Hover { start: usize, end: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub owner: String,
    pub key: String,
    /// The line, from zero; not used by a range.
    pub line: usize,
    pub kind: Kind,
    pub text: String,
    pub face: String,
    pub command: String,
    /// The byte where the line starts, which follows edits to give the line its new
    /// number; set when it is added to a buffer.
    pub anchor: usize,
}

/// What a status item says to a reader who cannot see it, and who owns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub owner: String,
    pub label: String,
}

#[derive(Debug, Default)]
pub struct Decorations {
    by_buffer: BTreeMap<BufferId, Vec<Decoration>>,
    actions: BTreeMap<String, Action>,
    /// Those added this round, by buffer, owner, key and line: placed on the text as it
    /// is after the round's edits, they do not follow them again.
    fresh: std::collections::BTreeSet<(BufferId, String, String, usize)>,
}

impl Decorations {
    /// Adds a decoration, in the place of one of the owner's with the same key and line
    /// and kind of place.
    pub fn add(&mut self, buffer: BufferId, one: Decoration) -> Result<(), String> {
        let fresh = (buffer, one.owner.clone(), one.key.clone(), one.line);
        let all = self.by_buffer.entry(buffer).or_default();
        let same = |old: &Decoration| {
            old.owner == one.owner
                && old.key == one.key
                && old.line == one.line
                && std::mem::discriminant(&old.kind) == std::mem::discriminant(&one.kind)
        };
        match all.iter().position(same) {
            Some(at) => all[at] = one,
            None if all.len() >= MAX_PER_BUFFER => {
                return Err(format!(
                    "a buffer holds at most {MAX_PER_BUFFER} decorations"
                ));
            }
            None => all.push(one),
        }
        self.fresh.insert(fresh);
        Ok(())
    }

    /// Has the decorations of a buffer follow a change, as a mark at a place in the
    /// text does: a line goes with its text, a range grows and shrinks with the text in
    /// it, and one whose text is deleted is gone (a range) or lands on the line where
    /// the deletion ended, where one of the same key and place already there stays
    /// (a line). `skip` are owners that follow by themselves. `text` is the text after.
    pub fn follow(&mut self, buffer: BufferId, changes: &ChangeSet, text: &Text, skip: &str) {
        let Some(all) = self.by_buffer.get_mut(&buffer) else {
            return;
        };
        let last = text.len();
        let fresh = &self.fresh;
        all.retain_mut(|one| {
            let placed = (buffer, one.owner.clone(), one.key.clone(), one.line);
            if one.owner == skip || fresh.contains(&placed) {
                return true;
            }
            if let Kind::Range { start, end } | Kind::Hover { start, end } = &mut one.kind {
                let (from, to) = (
                    changes.map_offset(*start, Assoc::After),
                    changes.map_offset(*end, Assoc::Before),
                );
                (*start, *end) = (from, to);
                return from < to;
            }
            one.anchor = changes.map_offset(one.anchor, Assoc::After);
            one.line = text.line_of(one.anchor.min(last));
            true
        });
        let mut seen = std::collections::BTreeSet::new();
        all.retain(|one| {
            let place = (
                one.owner.clone(),
                one.key.clone(),
                one.line,
                format!("{:?}", one.kind),
            );
            matches!(one.kind, Kind::Range { .. } | Kind::Hover { .. }) || seen.insert(place)
        });
    }

    /// Ends a round: what was added in it follows the edits of the next.
    pub fn settled(&mut self) {
        self.fresh.clear();
    }

    /// Keeps the ranges of a buffer within its text, once the changes of a round are
    /// followed; those that came to nothing there are gone.
    pub fn fit(&mut self, buffer: BufferId, len: usize) {
        if let Some(all) = self.by_buffer.get_mut(&buffer) {
            all.retain_mut(|one| match &mut one.kind {
                Kind::Range { start, end } | Kind::Hover { start, end } => {
                    *end = (*end).min(len);
                    *start < *end
                }
                _ => true,
            });
        }
    }

    /// Takes back the decorations of an owner in a buffer, those of this key or all.
    pub fn remove(&mut self, buffer: BufferId, owner: &str, key: Option<&str>) {
        if let Some(all) = self.by_buffer.get_mut(&buffer) {
            all.retain(|one| one.owner != owner || key.is_some_and(|key| one.key != key));
        }
    }

    /// Takes back everything of an owner.
    pub fn remove_owner(&mut self, owner: &str) {
        self.by_buffer
            .values_mut()
            .for_each(|all| all.retain(|one| one.owner != owner));
        self.actions.retain(|_, action| action.owner != owner);
    }

    /// Forgets the buffers that are gone.
    pub fn retain_buffers(&mut self, kept: impl Fn(BufferId) -> bool) {
        self.by_buffer.retain(|&buffer, _| kept(buffer));
    }

    #[must_use]
    pub fn of(&self, buffer: BufferId) -> &[Decoration] {
        self.by_buffer.get(&buffer).map_or(&[], Vec::as_slice)
    }

    /// Says a status item can be clicked; an empty label says it cannot.
    pub fn set_action(&mut self, name: String, owner: String, label: String) -> Result<(), String> {
        if label.is_empty() {
            self.actions.remove(&name);
        } else if self.actions.len() >= MAX_ACTIONS && !self.actions.contains_key(&name) {
            return Err(format!("at most {MAX_ACTIONS} status items can be clicked"));
        } else {
            self.actions.insert(name, Action { owner, label });
        }
        Ok(())
    }

    /// The accessible name of a status item that can be clicked.
    #[must_use]
    pub fn action(&self, name: &str) -> Option<&str> {
        self.actions.get(name).map(|action| action.label.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gutter(owner: &str, key: &str, line: usize) -> Decoration {
        Decoration {
            owner: owner.into(),
            key: key.into(),
            line,
            kind: Kind::Gutter,
            text: "●".into(),
            face: "warning".into(),
            command: String::new(),
            anchor: 0,
        }
    }

    #[test]
    fn decorations_replace_by_key_and_go_with_their_owner() {
        let mut all = Decorations::default();
        let buffer = BufferId(1);
        all.add(buffer, gutter("git", "hunk", 3)).unwrap();
        all.add(buffer, gutter("git", "hunk", 3)).unwrap();
        all.add(buffer, gutter("user", "mark", 3)).unwrap();
        assert_eq!(all.of(buffer).len(), 2);
        all.remove(buffer, "git", Some("other"));
        assert_eq!(all.of(buffer).len(), 2);
        all.remove_owner("git");
        assert_eq!(all.of(buffer).len(), 1);
        all.set_action("clock".into(), "user".into(), "Clock".into())
            .unwrap();
        assert_eq!(all.action("clock"), Some("Clock"));
        all.remove_owner("user");
        assert_eq!(all.action("clock"), None);
    }

    #[test]
    fn decorations_follow_insertions_and_deletions() {
        let mut all = Decorations::default();
        let buffer = BufferId(1);
        let at = |line, anchor| Decoration {
            anchor,
            ..gutter("user", "m", line)
        };
        // "a\nb\nc\n": marks on b and c, and a face over b.
        all.add(buffer, at(1, 2)).unwrap();
        let mut other = at(2, 4);
        other.key = "n".into();
        all.add(buffer, other).unwrap();
        let range = Decoration {
            kind: Kind::Range { start: 2, end: 3 },
            ..gutter("user", "r", 0)
        };
        all.add(buffer, range).unwrap();
        // Added in this round, they are on the text after its edits: they stay.
        let unchanged = all.of(buffer).to_vec();
        all.follow(
            buffer,
            &ChangeSet::insert(0, "y\n"),
            &Text::from("y\na\nb\nc\n"),
            "debug",
        );
        assert_eq!(all.of(buffer), unchanged.as_slice());
        all.settled();
        let lines = |all: &Decorations| -> Vec<usize> {
            all.of(buffer).iter().map(|one| one.line).collect()
        };
        let insert = ChangeSet::insert(0, "x\n");
        all.follow(buffer, &insert, &Text::from("x\na\nb\nc\n"), "debug");
        assert_eq!(lines(&all), [2, 3, 0]);
        assert_eq!(all.of(buffer)[2].kind, Kind::Range { start: 4, end: 5 });
        // The line "b" goes: its marks land where the next line is, and its face is gone.
        let delete = ChangeSet::replace(4..6, "").unwrap();
        all.follow(buffer, &delete, &Text::from("x\na\nc\n"), "debug");
        assert_eq!(lines(&all), [2, 2]);
        assert_eq!(all.of(buffer).len(), 2);
        // Hover content grows and shrinks with its text, as a face does.
        let hover = Decoration {
            kind: Kind::Hover { start: 2, end: 3 },
            ..gutter("user", "h", 0)
        };
        all.add(buffer, hover).unwrap();
        all.settled();
        all.follow(buffer, &insert, &Text::from("x\nx\na\nc\n"), "debug");
        assert_eq!(
            all.of(buffer).last().map(|one| one.kind.clone()),
            Some(Kind::Hover { start: 4, end: 5 })
        );
        all.remove(buffer, "user", Some("h"));
        // Another owner's own are left to it.
        let mut mine = at(2, 4);
        mine.owner = "debug".into();
        all.add(buffer, mine).unwrap();
        all.follow(buffer, &insert, &Text::from("x\nx\na\nc\n"), "debug");
        assert_eq!(all.of(buffer).last().map(|one| one.line), Some(2));
    }
}
