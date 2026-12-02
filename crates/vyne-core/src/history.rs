//! Who changed what, and undoing one author's changes without disturbing others'.
//!
//! The history keeps every piece of text that a change which can still be undone
//! refers to, including deleted text, in document order. A change is undone by
//! switching it off: its insertions are hidden and what it deleted shows again.
//! Positions are never recomputed from offsets, so text always comes back where
//! it was, whatever others have done since.
//!
//! When a change is made, the history notes which changes by other authors touch
//! the same text. Those in effect at that moment are what the new change was built
//! on, and cannot be undone before it. Those not in effect clash with it, and
//! cannot be redone while it is in effect.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;

use crate::change::{ChangeSet, Edit};
use crate::selection::Selection;
use crate::text::Text;

/// Whose undo history a change belongs to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Author {
    /// A person, by a number that stays theirs across clients and reconnects.
    User(u64),
    /// An external agent, by name.
    Agent(String),
    /// Work that nobody asked for directly, such as a background task, by name.
    Task(String),
}

/// One change as applied. Numbers are not reused.
type OpId = u64;

/// One edit of one change.
type Part = (OpId, usize);

#[derive(Clone)]
struct Op {
    /// Index into `History::authors`.
    author: usize,
    /// Whether the change is in effect, that is, not undone.
    active: bool,
    /// Changes by others that this one was built on.
    needs: Vec<OpId>,
    /// Changes by others that were built on this one.
    dependents: Vec<OpId>,
    /// Changes by others to the same text that cannot be in effect with this one.
    clashes: Vec<OpId>,
    /// An author who prevents undoing this for good, by a forgotten change.
    kept_by: Option<usize>,
    /// An author who prevents redoing this for good, by a forgotten change.
    lost_to: Option<usize>,
}

/// A run of text that shares one history.
#[derive(Clone)]
struct Fragment {
    len: usize,
    /// The text while it is not visible; the buffer holds visible text.
    hidden: Option<String>,
    /// The edit that inserted it, while that can matter.
    inserted: Option<Part>,
    /// The edits that deleted it.
    deleted: Vec<Part>,
}

/// What one undo reverses.
#[derive(Clone)]
pub(crate) struct Group {
    ops: Vec<OpId>,
    /// Further changes with this key and view join the group.
    key: Option<u64>,
    /// An undo has passed it, so no further change joins it.
    sealed: bool,
    view: Option<u64>,
    /// The command that made the changes, if one did.
    command: Option<String>,
    selection_before: Option<Selection>,
    selection_after: Option<Selection>,
    state_before: u64,
    state_after: u64,
}

#[derive(Clone, Default)]
struct Stacks {
    undo: Vec<Group>,
    redo: Vec<Group>,
}

/// What a change belongs to, for `History::record`.
pub(crate) struct Record {
    pub author: Author,
    pub view: Option<u64>,
    pub key: Option<u64>,
    pub command: Option<String>,
    pub selection_before: Option<Selection>,
    pub selection_after: Option<Selection>,
}

/// An undo or redo that has been carried out.
pub(crate) struct Reverted {
    /// The change to make to the visible text.
    pub changes: ChangeSet,
    /// A selection to restore in `view`, given only if the contents are now
    /// exactly those it was made for.
    pub restore: Option<(u64, Selection)>,
}

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Undo,
    Redo,
}

/// A key with this bit set joins the changes of different commands.
pub(crate) const HELD: u64 = 1 << 63;

#[derive(Clone)]
pub(crate) struct History {
    fragments: Vec<Fragment>,
    ops: HashMap<OpId, Op>,
    authors: Vec<Author>,
    stacks: BTreeMap<Author, Stacks>,
    /// Identifies the set of changes in effect, and so the contents.
    state: u64,
    last_op: OpId,
    /// How many changes each author can undo.
    limit: usize,
    since_compaction: usize,
}

impl History {
    pub fn new(len: usize, limit: usize) -> Self {
        let original = (len > 0).then(|| Fragment {
            len,
            hidden: None,
            inserted: None,
            deleted: Vec::new(),
        });
        Self {
            fragments: original.into_iter().collect(),
            ops: HashMap::new(),
            authors: Vec::new(),
            stacks: BTreeMap::new(),
            state: 0,
            last_op: 0,
            limit,
            since_compaction: 0,
        }
    }

    pub fn state(&self) -> u64 {
        self.state
    }

    /// Records a change made to `before`.
    pub fn record(&mut self, changes: &ChangeSet, before: &Text, record: Record) {
        let author = self.intern(&record.author);
        self.last_op += 1;
        let op = self.last_op;
        // A group that others have built on takes no more changes: otherwise two
        // authors could each be waiting for the other.
        let join = self
            .stacks
            .get(&record.author)
            .and_then(|stacks| stacks.undo.last())
            .is_some_and(|group| {
                !group.sealed
                    && record.key.is_some()
                    && group.key == record.key
                    && group.view == record.view
                    && (group.command == record.command
                        || record.key.is_some_and(|key| key & HELD != 0))
                    && self.blocker(Direction::Undo, &group.ops, author).is_none()
            });
        self.ops.insert(
            op,
            Op {
                author,
                active: true,
                needs: Vec::new(),
                dependents: Vec::new(),
                clashes: Vec::new(),
                kept_by: None,
                lost_to: None,
            },
        );
        self.splice(changes, before, op);
        if self.authors.len() > 1 {
            self.connect(op, author);
        }

        let state_before = self.state;
        self.state ^= mix(op);
        let stacks = self.stacks.entry(record.author).or_default();
        stacks.redo.clear();
        match stacks.undo.last_mut() {
            Some(group) if join => {
                group.ops.push(op);
                group.selection_after = record.selection_after;
                group.state_after = self.state;
            }
            _ => stacks.undo.push(Group {
                ops: vec![op],
                key: record.key,
                sealed: false,
                view: record.view,
                command: record.command,
                selection_before: record.selection_before,
                selection_after: record.selection_after,
                state_before,
                state_after: self.state,
            }),
        }
        // Forget the oldest groups beyond the limit, but never the newest.
        let mut kept: usize = stacks.undo.iter().map(|group| group.ops.len()).sum();
        let mut forgotten = 0;
        while kept > self.limit && forgotten + 1 < stacks.undo.len() {
            kept -= stacks.undo[forgotten].ops.len();
            forgotten += 1;
        }
        stacks.undo.drain(..forgotten);

        self.since_compaction += 1;
        if self.since_compaction > self.limit.min(256) {
            self.compact();
        }
    }

    /// Switches `author`'s latest group off (undo) or the latest undone group on
    /// again (redo). `Ok(None)` means there is no such group. `Err` names another
    /// author whose changes to the same text are in the way; nothing changes.
    pub fn revert(
        &mut self,
        direction: Direction,
        author: &Author,
        text: &Text,
    ) -> Result<Option<Reverted>, Author> {
        let Some(stacks) = self.stacks.get_mut(author) else {
            return Ok(None);
        };
        let from = match direction {
            Direction::Undo => &mut stacks.undo,
            Direction::Redo => &mut stacks.redo,
        };
        let Some(mut group) = from.pop() else {
            return Ok(None);
        };
        let changes = match self.toggle(direction, &group.ops, author, text) {
            Ok(changes) => changes,
            Err(blocker) => {
                self.group_stack(direction, author).push(group);
                return Err(blocker);
            }
        };
        // Contents are the same exactly when the same changes are in effect.
        let (target, selection) = match direction {
            Direction::Undo => (group.state_before, &group.selection_before),
            Direction::Redo => (group.state_after, &group.selection_after),
        };
        let restore = match (group.view, selection) {
            (Some(view), Some(selection)) if self.state == target => {
                Some((view, selection.clone()))
            }
            _ => None,
        };
        // A later change must not join a group across an undo.
        group.sealed = true;
        let stacks = self.stacks.entry(author.clone()).or_default();
        match direction {
            Direction::Undo => {
                if let Some(previous) = stacks.undo.last_mut() {
                    previous.sealed = true;
                }
                stacks.redo.push(group);
            }
            Direction::Redo => stacks.undo.push(group),
        }
        Ok(Some(Reverted { changes, restore }))
    }

    /// The command that made what `author` would undo next.
    pub fn undo_command(&self, author: &Author) -> Option<&str> {
        self.stacks.get(author)?.undo.last()?.command.as_deref()
    }

    /// How many of `author`'s latest groups have this key, if every one of them can be
    /// undone now. `Err` names who is in the way: another author, or `author`'s own later
    /// work where the key's groups are not the latest.
    pub fn undoable(&self, author: &Author, key: u64, text: &Text) -> Result<usize, Author> {
        let Some(stacks) = self.stacks.get(author) else {
            return Ok(0);
        };
        let latest = stacks.undo.iter().rev();
        let count = latest.take_while(|group| group.key == Some(key)).count();
        if count == 0 {
            return match stacks.undo.iter().any(|group| group.key == Some(key)) {
                true => Err(author.clone()),
                false => Ok(0),
            };
        }
        // Tried on a copy, so that nothing is half undone.
        let (mut history, mut text) = (self.clone(), text.clone());
        for _ in 0..count {
            if let Some(reverted) = history.revert(Direction::Undo, author, &text)? {
                reverted
                    .changes
                    .apply(&mut text)
                    .expect("made for this text");
            }
        }
        Ok(count)
    }

    fn group_stack(&mut self, direction: Direction, author: &Author) -> &mut Vec<Group> {
        let stacks = self.stacks.entry(author.clone()).or_default();
        match direction {
            Direction::Undo => &mut stacks.undo,
            Direction::Redo => &mut stacks.redo,
        }
    }

    fn intern(&mut self, author: &Author) -> usize {
        match self.authors.iter().position(|known| known == author) {
            Some(index) => index,
            None => {
                self.authors.push(author.clone());
                self.authors.len() - 1
            }
        }
    }

    fn is_active(&self, (op, _): Part) -> bool {
        self.ops[&op].active
    }

    fn is_visible(&self, fragment: &Fragment) -> bool {
        fragment.inserted.is_none_or(|part| self.is_active(part))
            && !fragment.deleted.iter().any(|&part| self.is_active(part))
    }

    /// Updates the fragments for a new change, whose offsets refer to the visible
    /// text `before`. New text goes after any hidden text at the same position.
    fn splice(&mut self, changes: &ChangeSet, before: &Text, op: OpId) {
        let old = mem::take(&mut self.fragments);
        let mut new = Vec::with_capacity(old.len() + 2 * changes.edits().len());
        let mut edits = changes.edits().iter().enumerate().peekable();
        // Whether the current edit's text has been placed.
        let mut placed = false;
        // The offset in `before` of the next visible byte.
        let mut at = 0;
        let insertion = |index: usize, edit: &Edit| {
            (!edit.text.is_empty()).then(|| Fragment {
                len: edit.text.len(),
                hidden: None,
                inserted: Some((op, index)),
                deleted: Vec::new(),
            })
        };
        for mut fragment in old {
            if !self.is_visible(&fragment) {
                new.push(fragment);
                continue;
            }
            while let Some(&(index, edit)) = edits.peek() {
                if fragment.len == 0 || edit.start >= at + fragment.len {
                    break;
                }
                if edit.start > at {
                    new.push(fragment.split_off_front(edit.start - at));
                    at = edit.start;
                }
                if !placed {
                    new.extend(insertion(index, edit));
                    placed = true;
                }
                let covered = edit.end.min(at + fragment.len) - at;
                if covered > 0 {
                    let mut removed = fragment.split_off_front(covered);
                    removed.hidden = before.slice(at..at + covered);
                    removed.deleted.push((op, index));
                    new.push(removed);
                    at += covered;
                }
                if at < edit.end {
                    // The edit continues into the next fragment.
                    break;
                }
                edits.next();
                placed = false;
            }
            if fragment.len > 0 {
                at += fragment.len;
                new.push(fragment);
            }
        }
        // Insertions at the very end.
        for (index, edit) in edits {
            if !placed {
                new.extend(insertion(index, edit));
            }
            placed = false;
        }
        self.fragments = new;
    }

    /// Notes how a new change relates to changes by other authors: it touches
    /// text they inserted, it lies within text they inserted or deleted, or their
    /// changes lie within text it deleted.
    fn connect(&mut self, op: OpId, author: usize) {
        let own = |fragment: &Fragment| {
            let mut parts = fragment.inserted.iter().chain(&fragment.deleted);
            parts.any(|&(other, _)| other == op)
        };
        let mut positions = Vec::new();
        // For each edit of the new change, what its deletion reaches across.
        let mut reach: HashMap<Part, (usize, usize)> = HashMap::new();
        for (position, fragment) in self.fragments.iter().enumerate() {
            if own(fragment) {
                positions.push(position);
            }
            for &part in &fragment.deleted {
                if part.0 == op {
                    reach.entry(part).or_insert((position, position)).1 = position;
                }
            }
        }
        let mut reach: Vec<(usize, usize)> = reach.into_values().collect();
        reach.sort_unstable();

        let mut related = BTreeSet::new();
        // What others' insertions and deletions reach across.
        let mut inserted: HashMap<Part, (usize, usize)> = HashMap::new();
        let mut deleted: HashMap<Part, (usize, usize)> = HashMap::new();
        for (position, fragment) in self.fragments.iter().enumerate() {
            let next = reach.partition_point(|&(first, _)| first < position);
            let within = next > 0 && position < reach[next - 1].1;
            if within || own(fragment) {
                let parts = fragment.inserted.iter().chain(&fragment.deleted);
                related.extend(parts.map(|&(other, _)| other));
            }
            if let Some(part) = fragment.inserted {
                inserted.entry(part).or_insert((position, position)).1 = position;
            }
            for &part in &fragment.deleted {
                deleted.entry(part).or_insert((position, position)).1 = position;
            }
        }
        for ((other, _), (first, last)) in inserted.into_iter().chain(deleted) {
            let next = positions.partition_point(|&position| position <= first);
            if positions.get(next).is_some_and(|&position| position < last) {
                related.insert(other);
            }
        }

        for other in related {
            let Some(theirs) = self.ops.get_mut(&other) else {
                continue;
            };
            if theirs.author == author {
                continue;
            }
            if theirs.active {
                theirs.dependents.push(op);
                self.ops.get_mut(&op).expect("just added").needs.push(other);
            } else {
                theirs.clashes.push(op);
                self.ops
                    .get_mut(&op)
                    .expect("just added")
                    .clashes
                    .push(other);
            }
        }
    }

    /// Another author whose changes prevent undoing or redoing `ops`.
    fn blocker(&self, direction: Direction, ops: &[OpId], author: usize) -> Option<usize> {
        // Whether another author's change `id` is in effect, or not, as `active` says.
        let other = |id: &OpId, active: bool| {
            let op = self.ops.get(id)?;
            (op.author != author && op.active == active).then_some(op.author)
        };
        ops.iter().find_map(|op| {
            let op = &self.ops[op];
            match direction {
                Direction::Undo => op
                    .kept_by
                    .or_else(|| op.dependents.iter().find_map(|id| other(id, true))),
                Direction::Redo => op
                    .lost_to
                    .or_else(|| op.needs.iter().find_map(|id| other(id, false)))
                    .or_else(|| op.clashes.iter().find_map(|id| other(id, true))),
            }
        })
    }

    /// Switches changes on or off and returns what that does to the visible text.
    fn toggle(
        &mut self,
        direction: Direction,
        ops: &[OpId],
        author: &Author,
        text: &Text,
    ) -> Result<ChangeSet, Author> {
        let author = self.intern(author);
        if let Some(blocker) = self.blocker(direction, ops, author) {
            return Err(self.authors[blocker].clone());
        }
        let active = matches!(direction, Direction::Redo);
        let was_visible: Vec<bool> = self
            .fragments
            .iter()
            .map(|fragment| self.is_visible(fragment))
            .collect();
        for op in ops {
            self.ops
                .get_mut(op)
                .expect("a grouped change is kept")
                .active = active;
            self.state ^= mix(*op);
        }
        let mut fragments = mem::take(&mut self.fragments);
        let mut edits = Vec::new();
        let mut at = 0;
        for (fragment, was_visible) in fragments.iter_mut().zip(was_visible) {
            match (was_visible, self.is_visible(fragment)) {
                (true, false) => {
                    let range = at..at + fragment.len;
                    fragment.hidden = text.slice(range.clone());
                    edits.push(Edit::new(range, ""));
                }
                (false, true) => {
                    let shown = fragment.hidden.take().expect("hidden text is kept");
                    edits.push(Edit::new(at..at, shown));
                }
                _ => {}
            }
            if was_visible {
                at += fragment.len;
            }
        }
        self.fragments = fragments;
        Ok(ChangeSet::new(edits).expect("fragments are in order"))
    }

    /// Drops what no undo or redo can need any more.
    fn compact(&mut self) {
        self.since_compaction = 0;
        let live: HashSet<OpId> = self
            .stacks
            .values()
            .flat_map(|stacks| stacks.undo.iter().chain(&stacks.redo))
            .flat_map(|group| group.ops.iter().copied())
            .collect();

        // A forgotten change stays as it is for ever. Where that rules something
        // out for a change that can still be undone or redone, note who did.
        for id in &live {
            let mut op = self.ops.remove(id).expect("a grouped change is kept");
            let forgotten = |other: &OpId, active: bool| {
                let theirs = self.ops.get(other)?;
                (!live.contains(other) && theirs.active == active).then_some(theirs.author)
            };
            let kept_by = op.dependents.iter().find_map(|id| forgotten(id, true));
            let lost_to = (op.needs.iter().find_map(|id| forgotten(id, false)))
                .or_else(|| op.clashes.iter().find_map(|id| forgotten(id, true)));
            op.kept_by = op.kept_by.or(kept_by);
            op.lost_to = op.lost_to.or(lost_to);
            for list in [&mut op.needs, &mut op.dependents, &mut op.clashes] {
                // `op` itself is out of the map, and no list names it.
                list.retain(|other| live.contains(other));
            }
            self.ops.insert(*id, op);
        }

        let old = mem::take(&mut self.fragments);
        let mut new: Vec<Fragment> = Vec::with_capacity(old.len());
        for mut fragment in old {
            let needed = fragment
                .inserted
                .iter()
                .chain(&fragment.deleted)
                .any(|(op, _)| live.contains(op));
            if !needed {
                if !self.is_visible(&fragment) {
                    continue;
                }
                fragment.inserted = None;
                fragment.deleted.clear();
                if let Some(last) = new.last_mut()
                    && last.inserted.is_none()
                    && last.deleted.is_empty()
                {
                    last.len += fragment.len;
                    continue;
                }
            }
            new.push(fragment);
        }
        self.fragments = new;
        let referenced: HashSet<OpId> = self
            .fragments
            .iter()
            .flat_map(|fragment| fragment.inserted.iter().chain(&fragment.deleted))
            .map(|&(op, _)| op)
            .chain(live)
            .collect();
        self.ops.retain(|op, _| referenced.contains(op));
    }

    #[cfg(test)]
    fn fragment_count(&self) -> usize {
        self.fragments.len()
    }
}

impl Fragment {
    /// Takes the first `len` bytes of a visible fragment as a fragment of their own.
    fn split_off_front(&mut self, len: usize) -> Fragment {
        self.len -= len;
        Fragment {
            len,
            hidden: None,
            inserted: self.inserted,
            deleted: self.deleted.clone(),
        }
    }
}

/// Spreads change numbers over all bits, so that combining them with exclusive or
/// identifies a set of changes (SplitMix64).
fn mix(op: OpId) -> u64 {
    let mut x = op.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_key_is_undone_at_a_time_and_not_under_another_authors_edit() {
        let agent = Author::Agent("a".to_owned());
        let (mut history, mut text) = (History::new(0, 100), Text::new());
        let mut insert = |history: &mut History, text: &mut Text, at, what, author, key| {
            let changes = ChangeSet::insert(at, what);
            let record = Record {
                author,
                view: None,
                key,
                command: None,
                selection_before: None,
                selection_after: None,
            };
            history.record(&changes, text, record);
            changes.apply(text).unwrap();
        };
        insert(&mut history, &mut text, 0, "one", agent.clone(), Some(1));
        insert(&mut history, &mut text, 3, "two", agent.clone(), Some(2));
        // The older turn is not the latest, so it is refused rather than skipped.
        assert_eq!(history.undoable(&agent, 1, &text), Err(agent.clone()));
        assert_eq!(history.undoable(&agent, 2, &text), Ok(1));
        let undone = history.revert(Direction::Undo, &agent, &text);
        undone.unwrap().unwrap().changes.apply(&mut text).unwrap();
        // After one turn is undone, the one before it still can be.
        assert_eq!(history.undoable(&agent, 1, &text), Ok(1));
        insert(&mut history, &mut text, 1, "!", Author::User(1), None);
        assert_eq!(history.undoable(&agent, 1, &text), Err(Author::User(1)));
    }

    /// Typing and deleting for a long time must not make the history grow.
    #[test]
    fn the_history_stays_small() {
        let mut history = History::new(0, 20);
        let mut text = Text::new();
        for step in 0..5000 {
            let changes = if step % 3 == 2 {
                ChangeSet::replace(0..1, "").unwrap()
            } else {
                ChangeSet::insert(text.len() / 2, "x")
            };
            let record = Record {
                author: Author::User(step % 2),
                view: None,
                key: None,
                command: None,
                selection_before: None,
                selection_after: None,
            };
            history.record(&changes, &text, record);
            changes.apply(&mut text).unwrap();
            assert!(
                history.fragment_count() < 400,
                "{} fragments at step {step}",
                history.fragment_count()
            );
            assert!(history.ops.len() < 400, "step {step}");
        }
    }
}
