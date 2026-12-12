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
//!
//! An author's changes make a tree. A change made after undoing begins a new branch, and
//! what could have been redone is kept as an abandoned one, so that every state the text
//! has been in can be gone back to, while undo and redo keep to the branch last been on.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;
use std::time::{SystemTime, UNIX_EPOCH};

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
    /// Never empty. The first is the number of the state after the group.
    ops: Vec<OpId>,
    /// The number of the state before it: 0, or the group it was made after.
    parent: OpId,
    /// When the last change was made, in seconds of Unix time.
    time: u64,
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
    /// Groups of branches that undo and redo do not reach, the oldest first. What such a
    /// group was made after is another of the three, or `base`.
    abandoned: Vec<Group>,
    /// The number of the state before the first group of `undo`.
    base: OpId,
}

impl Group {
    fn id(&self) -> OpId {
        self.ops[0]
    }
}

impl Stacks {
    fn all(&self) -> impl Iterator<Item = &Group> {
        self.undo.iter().chain(&self.redo).chain(&self.abandoned)
    }

    /// The state the text is in.
    fn now(&self) -> OpId {
        self.undo.last().map_or(self.base, Group::id)
    }

    /// Drops the abandoned groups that nothing leads to any more, and the oldest of those
    /// beyond `limit` changes with what was made after them. The branch left last is kept.
    fn trim(&mut self, limit: usize) {
        loop {
            let mut known: HashSet<OpId> =
                self.undo.iter().chain(&self.redo).map(Group::id).collect();
            known.insert(self.base);
            // A group is newer than the one it was made after, so it comes after it.
            self.abandoned
                .retain(|group| known.contains(&group.parent) && known.insert(group.id()));
            let kept: usize = self.abandoned.iter().map(|group| group.ops.len()).sum();
            if kept <= limit {
                return;
            }
            let mut newest = HashSet::new();
            let mut at = self.abandoned.last().map(Group::id);
            while let Some(id) = at {
                newest.insert(id);
                let group = self.abandoned.iter().find(|group| group.id() == id);
                at = group.map(|group| group.parent);
            }
            let oldest = self
                .abandoned
                .iter()
                .position(|group| !newest.contains(&group.id()));
            let Some(oldest) = oldest else { return };
            self.abandoned.remove(oldest);
        }
    }
}

/// Which of an author's states to go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoTarget {
    /// The one of this number, as [`UndoState::id`] gives it.
    State(u64),
    /// As many states later in the order they were made, or earlier if negative,
    /// whichever branch they are on, as far as there are.
    Steps(i64),
    /// The state this many seconds after the present one was made, or before if negative.
    Seconds(i64),
}

/// How a state is reached from the present one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// By so many undos; none for the present state.
    Undo(usize),
    Redo(usize),
    /// By neither: it is on a branch left by typing after an undo.
    Branch,
}

/// A state the text has been in, as far as one author's changes go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoState {
    /// 0 for the text before any change, then higher for each state made later.
    pub id: u64,
    /// The state the change was made in.
    pub parent: u64,
    /// When it was made, in seconds of Unix time, or `None` for the text before any change.
    pub time: Option<u64>,
    pub reach: Reach,
    /// Whether the buffer would be unmodified in it.
    pub saved: bool,
    /// The beginning of what the change put in.
    pub inserted: String,
    /// The beginning of what it took out.
    pub removed: String,
}

/// How much of a change's text a state tells.
const TOLD: usize = 80;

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
        let left = !stacks.redo.is_empty();
        if left {
            stacks.abandoned.append(&mut stacks.redo);
            stacks.abandoned.sort_unstable_by_key(Group::id);
        }
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        let time = time.map_or(0, |time| time.as_secs());
        let parent = stacks.now();
        match stacks.undo.last_mut() {
            Some(group) if join => {
                group.ops.push(op);
                group.selection_after = record.selection_after;
                group.state_after = self.state;
                group.time = time;
            }
            _ => stacks.undo.push(Group {
                ops: vec![op],
                parent,
                time,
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
        if let Some(last) = stacks.undo.drain(..forgotten).next_back() {
            stacks.base = last.id();
        }
        if left || (forgotten > 0 && !stacks.abandoned.is_empty()) {
            stacks.trim(self.limit);
        }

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

    /// The state of `author`'s that `target` names, or `None` if there is none or the text
    /// is in it.
    pub fn state_at(&self, author: &Author, target: UndoTarget) -> Option<u64> {
        let stacks = self.stacks.get(author)?;
        let now = stacks.now();
        let mut states: Vec<(OpId, u64)> = stacks.all().map(|one| (one.id(), one.time)).collect();
        states.push((stacks.base, 0));
        states.sort_unstable();
        let at = states.iter().position(|&(id, _)| id == now)?;
        let found = match target {
            UndoTarget::State(id) => states.iter().position(|one| one.0 == id)?,
            UndoTarget::Steps(steps) => {
                let last = states.len() - 1;
                at.saturating_add_signed(isize::try_from(steps).ok()?)
                    .min(last)
            }
            UndoTarget::Seconds(seconds) => {
                // Before any change there is no time but that of the first one.
                let from = if at == 0 {
                    states.get(1)?.1
                } else {
                    states[at].1
                };
                let until = from.saturating_add_signed(seconds);
                states.iter().rposition(|one| one.1 <= until)?
            }
        };
        (found != at).then(|| states[found].0)
    }

    /// Takes the text to a state of `author`'s: undoes what does not lead to it and redoes
    /// what does, on whichever branch. Undoing goes on from there along that branch, and
    /// redoing along what was last made on it. `Ok(None)` means there is no such state or
    /// the text is in it. `Err` is as for [`History::revert`].
    pub fn travel(
        &mut self,
        author: &Author,
        target: u64,
        text: &Text,
    ) -> Result<Option<Reverted>, Author> {
        let Some(stacks) = self.stacks.get(author) else {
            return Ok(None);
        };
        if target == stacks.now() {
            return Ok(None);
        }
        // The groups that lead to the target, up to the first that is in effect.
        let groups: HashMap<OpId, &Group> = stacks.all().map(|one| (one.id(), one)).collect();
        let done = stacks.undo.iter().enumerate();
        let done: HashMap<OpId, usize> = done.map(|(index, one)| (one.id(), index)).collect();
        let mut on: Vec<OpId> = Vec::new();
        let mut at = target;
        let common = loop {
            if at == stacks.base {
                break 0;
            }
            if let Some(index) = done.get(&at) {
                break index + 1;
            }
            let Some(group) = groups.get(&at) else {
                return Ok(None);
            };
            on.push(at);
            at = group.parent;
        };
        on.reverse();
        let ops = |groups: &[&Group]| -> Vec<OpId> {
            groups
                .iter()
                .flat_map(|group| group.ops.iter().copied())
                .collect()
        };
        let off: Vec<&Group> = stacks.undo[common..].iter().collect();
        let on: Vec<&Group> = on.iter().map(|id| groups[id]).collect();
        let (state, kept) = match (on.last(), off.first()) {
            (Some(last), _) => (
                last.state_after,
                last.view.zip(last.selection_after.clone()),
            ),
            (None, first) => {
                let first = first.expect("another state than the present one");
                (
                    first.state_before,
                    first.view.zip(first.selection_before.clone()),
                )
            }
        };
        let (off, on) = (ops(&off), ops(&on));
        let changes = self.switch(&off, &on, author, text)?;

        let stacks = self.stacks.get_mut(author).expect("looked at above");
        let mut left = stacks.undo.split_off(common);
        left.iter_mut().for_each(|group| group.sealed = true);
        if on.is_empty() {
            // As undoing so often would leave it.
            stacks.redo.extend(left.into_iter().rev());
        } else {
            let mut rest = mem::take(&mut stacks.redo);
            let ahead = rest.iter().rposition(|group| group.id() == target);
            let keep = match ahead {
                Some(index) if left.is_empty() => rest.drain(..index).collect(),
                _ => Vec::new(),
            };
            stacks.abandoned.append(&mut left);
            stacks.abandoned.append(&mut rest);
            stacks.abandoned.sort_unstable_by_key(Group::id);
            let on: HashSet<OpId> = on.into_iter().collect();
            let (mut to, others) = mem::take(&mut stacks.abandoned)
                .into_iter()
                .partition(|group| on.contains(&group.id()));
            stacks.abandoned = others;
            stacks.undo.append(&mut to);
            stacks.redo = keep;
            if stacks.redo.is_empty() {
                // What was last made after it, and after that, and so on.
                let mut at = target;
                while let Some(next) = stacks.abandoned.iter().rposition(|one| one.parent == at) {
                    let group = stacks.abandoned.remove(next);
                    at = group.id();
                    stacks.redo.push(group);
                }
                stacks.redo.reverse();
            }
        }
        for group in &mut stacks.undo {
            group.sealed = true;
        }
        let restore = kept.filter(|_| self.state == state);
        Ok(Some(Reverted { changes, restore }))
    }

    /// The states of `author`'s, in the order they were made.
    pub fn states(&self, author: &Author, saved: u64, text: &Text) -> Vec<UndoState> {
        let nothing = Stacks::default();
        let stacks = self.stacks.get(author).unwrap_or(&nothing);
        // Which group each change is of, and what each did: kept text, or shown text.
        let mut states: Vec<UndoState> = Vec::new();
        let mut by_op: HashMap<OpId, usize> = HashMap::new();
        let depth = stacks.undo.len();
        let undo = stacks.undo.iter().enumerate();
        let undo = undo.map(|(at, group)| (group, Reach::Undo(depth - 1 - at)));
        let redo = stacks.redo.iter().rev().enumerate();
        let redo = redo.map(|(at, group)| (group, Reach::Redo(at + 1)));
        let abandoned = stacks.abandoned.iter().map(|group| (group, Reach::Branch));
        for (group, reach) in undo.chain(redo).chain(abandoned) {
            by_op.extend(group.ops.iter().map(|&op| (op, states.len())));
            states.push(UndoState {
                id: group.id(),
                parent: group.parent,
                time: Some(group.time),
                reach,
                saved: false,
                inserted: String::new(),
                removed: String::new(),
            });
        }
        let mut at = 0;
        // Where the piece last told of each ended: pieces with text between are told apart.
        let mut last: HashMap<(usize, bool), usize> = HashMap::new();
        for fragment in &self.fragments {
            let visible = self.is_visible(fragment);
            let within = at..at + fragment.len;
            if visible {
                at += fragment.len;
            }
            let group = |part: &Part| by_op.get(&part.0).copied();
            let inserted = fragment.inserted.as_ref().and_then(group);
            let deleted: BTreeSet<usize> = fragment.deleted.iter().filter_map(group).collect();
            let mut tell = |told: &mut String, group: usize, taken: bool| {
                let before = last.insert((group, taken), at);
                if before.is_some_and(|before| before < within.start) {
                    told.push(' ');
                }
                let room = TOLD.saturating_sub(told.len());
                if room == 0 {
                    return;
                }
                match &fragment.hidden {
                    Some(hidden) => told.extend(hidden.chars().take(room)),
                    None => {
                        let end = text.floor_char_boundary(within.end.min(within.start + room));
                        told.push_str(&text.slice(within.start..end).unwrap_or_default());
                    }
                }
            };
            // What a group both put in and took out again is no part of what it did.
            if let Some(group) = inserted.filter(|group| !deleted.contains(group)) {
                tell(&mut states[group].inserted, group, false);
            }
            for group in deleted {
                if inserted != Some(group) {
                    tell(&mut states[group].removed, group, true);
                }
            }
        }
        // The changes in effect in a state are those on the way to it, and others'.
        let all: HashMap<OpId, &Group> = stacks.all().map(|one| (one.id(), one)).collect();
        let sign = |group: &Group| group.ops.iter().fold(0, |sign, &op| sign ^ mix(op));
        let base = (stacks.undo.iter()).fold(self.state, |state, group| state ^ sign(group));
        states.push(UndoState {
            id: stacks.base,
            parent: stacks.base,
            time: None,
            reach: Reach::Undo(depth),
            saved: false,
            inserted: String::new(),
            removed: String::new(),
        });
        states.sort_unstable_by_key(|state| state.id);
        let mut signs = HashMap::from([(stacks.base, base)]);
        for state in &mut states {
            if let Some(group) = all.get(&state.id) {
                let sign = signs[&group.parent] ^ sign(group);
                signs.insert(state.id, sign);
            }
            state.saved = signs[&state.id] == saved;
        }
        states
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
        match direction {
            Direction::Undo => self.switch(ops, &[], author, text),
            Direction::Redo => self.switch(&[], ops, author, text),
        }
    }

    /// Switches changes `off` and others `on`, all of them or, if another author's change
    /// is in the way of one, none.
    fn switch(
        &mut self,
        off: &[OpId],
        on: &[OpId],
        author: &Author,
        text: &Text,
    ) -> Result<ChangeSet, Author> {
        let author = self.intern(author);
        let blocker = self.blocker(Direction::Undo, off, author);
        let blocker = blocker.or_else(|| self.blocker(Direction::Redo, on, author));
        if let Some(blocker) = blocker {
            return Err(self.authors[blocker].clone());
        }
        let was_visible: Vec<bool> = self
            .fragments
            .iter()
            .map(|fragment| self.is_visible(fragment))
            .collect();
        for (ops, active) in [(off, false), (on, true)] {
            for op in ops {
                let kept = self.ops.get_mut(op).expect("a grouped change is kept");
                kept.active = active;
                self.state ^= mix(*op);
            }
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
            .flat_map(Stacks::all)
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
        let insert = |history: &mut History, text: &mut Text, at, what, author, key| {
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

    #[test]
    fn abandoned_branches_are_forgotten_oldest_first() {
        let me = Author::User(1);
        let (mut history, mut text) = (History::new(0, 20), Text::new());
        for step in 0..2000_u64 {
            if step % 5 == 4 {
                for _ in 0..step % 4 {
                    let undone = history.revert(Direction::Undo, &me, &text).unwrap();
                    undone.map(|undone| undone.changes.apply(&mut text).unwrap());
                }
            }
            if step % 37 == 0 {
                let states = history.states(&me, 0, &text);
                let to = states[usize::try_from(step).unwrap() % states.len()].id;
                let gone = history.travel(&me, to, &text).unwrap();
                gone.map(|gone| gone.changes.apply(&mut text).unwrap());
            }
            let changes = ChangeSet::insert(text.len() / 2, "x");
            let record = Record {
                author: me.clone(),
                view: None,
                key: None,
                command: None,
                selection_before: None,
                selection_after: None,
            };
            history.record(&changes, &text, record);
            changes.apply(&mut text).unwrap();
            let stacks = &history.stacks[&me];
            assert!(stacks.abandoned.len() <= 40, "step {step}");
            assert!(history.ops.len() < 200, "step {step}");
            // Each state listed can be gone to.
            for state in history.states(&me, 0, &text) {
                let mut copy = history.clone();
                let gone = copy.travel(&me, state.id, &text).unwrap();
                assert_eq!(gone.is_some(), state.reach != Reach::Undo(0), "step {step}");
            }
        }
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
