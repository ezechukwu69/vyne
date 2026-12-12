//! A buffer: text with a version, selections for each view, and an undo history
//! for each author.

use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::fmt;

use crate::change::{Assoc, ChangeError, ChangeSet, transform};
use crate::format::FileFormat;
use crate::history::{Author, Direction, History, Record, Reverted, UndoState, UndoTarget};
use crate::selection::Selection;
use crate::text::Text;

/// How much of the past a buffer keeps.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How many versions old a transaction's base may be.
    pub versions: usize,
    /// How many changes each author can undo, and how many are kept beside those on
    /// branches left by typing after an undo. The latest group is always kept, and so is
    /// the branch left last.
    pub undo: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            versions: 1000,
            undo: 10_000,
        }
    }
}

/// Counts the changes made to a buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64);

impl Version {
    /// How many changes came before it.
    pub fn number(self) -> u64 {
        self.0
    }
}

/// A window or other place that has its own selection in a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ViewId(pub u64);

/// Who made a change, and by what means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// Whose undo history the change belongs to.
    pub author: Author,
    /// The command that made it, if one did.
    pub command: Option<String>,
}

impl Origin {
    /// A change a person made directly.
    pub fn user(id: u64) -> Self {
        Self::from(Author::User(id))
    }

    /// The same author, acting through a command.
    pub fn via(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }
}

impl From<Author> for Origin {
    fn from(author: Author) -> Self {
        Self {
            author,
            command: None,
        }
    }
}

/// The buffer at one moment, to be read on any thread.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub version: Version,
    pub text: Text,
    /// Identifies the contents, so that returning to them can be recognised.
    state: u64,
}

/// A request to change a buffer.
#[derive(Clone, Debug)]
pub struct Transaction {
    /// The version the changes and selection were computed against.
    pub base: Version,
    pub changes: ChangeSet,
    pub origin: Origin,
    /// The view the change comes from, if any.
    pub view: Option<ViewId>,
    /// The view's selection afterwards, in the text that results from applying
    /// `changes` to `base`. Requires `view`.
    pub selection: Option<Selection>,
    /// Another view of the author's, such as the one that marks a place, and its
    /// selection afterwards, given as `selection` is. Undoing does not restore it.
    pub mark: Option<(ViewId, Selection)>,
    /// An author's successive transactions with the same group, view and command
    /// are undone together, even if others make changes in between.
    pub group: Option<u64>,
}

impl Transaction {
    pub fn new(base: Version, changes: ChangeSet, origin: Origin) -> Self {
        Self {
            base,
            changes,
            origin,
            view: None,
            selection: None,
            mark: None,
            group: None,
        }
    }
}

/// A change as it was made, for views that keep a copy of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The version after the change.
    pub version: Version,
    /// The changes against the version before.
    pub changes: ChangeSet,
}

/// Why a buffer rejected a request. A rejected request changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    /// The base version has not happened yet.
    FutureVersion,
    /// The base version is no longer kept; compute the change again.
    Expired,
    /// A change made since the base version touches the same text.
    Conflict { with: Version },
    /// The changes do not fit the base text.
    Invalid(ChangeError),
    /// The selection does not fit the resulting text, or names no view.
    InvalidSelection,
    /// The view is not attached to the buffer.
    UnknownView,
    /// This other author's changes to the same text are in the way of an undo or
    /// redo.
    Blocked { by: Author },
    /// The buffer's text is not for its readers to change.
    ReadOnly,
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FutureVersion => f.write_str("the base version does not exist yet"),
            Self::Expired => f.write_str("the base version is too old"),
            Self::Conflict { with } => {
                write!(f, "conflicts with the change that made version {}", with.0)
            }
            Self::Invalid(error) => write!(f, "invalid change: {error}"),
            Self::InvalidSelection => f.write_str("the selection does not fit"),
            Self::UnknownView => f.write_str("the view is not attached to the buffer"),
            Self::Blocked { by } => write!(f, "changes by {by:?} to the same text are in the way"),
            Self::ReadOnly => f.write_str("the buffer is read-only"),
        }
    }
}

impl Error for ApplyError {}

impl From<ChangeError> for ApplyError {
    fn from(error: ChangeError) -> Self {
        Self::Invalid(error)
    }
}

/// A past change: the text it was made to, and the change.
#[derive(Clone)]
struct Past {
    before: Text,
    changes: ChangeSet,
}

/// Text that changes only through transactions, undo and redo.
#[derive(Clone)]
pub struct Buffer {
    text: Text,
    format: FileFormat,
    version: Version,
    /// The latest changes, oldest first; the last one made `version`.
    log: VecDeque<Past>,
    log_limit: usize,
    views: BTreeMap<ViewId, Selection>,
    history: History,
    saved_state: u64,
}

impl Buffer {
    /// A buffer that counts as saved.
    pub fn new(text: Text, format: FileFormat) -> Self {
        Self::with_limits(text, format, Limits::default())
    }

    pub fn with_limits(text: Text, format: FileFormat, limits: Limits) -> Self {
        let history = History::new(text.len(), limits.undo);
        Self {
            text,
            format,
            version: Version::default(),
            log: VecDeque::new(),
            log_limit: limits.versions,
            views: BTreeMap::new(),
            saved_state: history.state(),
            history,
        }
    }

    /// Keeps next to nothing of what is done to the buffer from now on, as one that
    /// is only added to has no use for it.
    pub(crate) fn keep_little(&mut self) {
        self.log_limit = 4;
        self.history = History::new(self.text.len(), 1);
        self.saved_state = self.history.state();
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    pub fn format(&self) -> FileFormat {
        self.format
    }

    pub fn version(&self) -> Version {
        self.version
    }

    /// Takes the format the file now has, which saving writes it in.
    pub(crate) fn set_format(&mut self, format: FileFormat) {
        self.format = format;
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            version: self.version,
            text: self.text.clone(),
            state: self.history.state(),
        }
    }

    /// Whether the changes in effect differ from those last saved.
    /// The changes made since a version, in order, each with the text it was made
    /// to; nothing if they are no longer all kept.
    pub(crate) fn since(
        &self,
        version: Version,
    ) -> Option<impl Iterator<Item = (&Text, &ChangeSet)>> {
        let behind = usize::try_from(self.version.0.checked_sub(version.0)?).ok()?;
        let first = self.log.len().checked_sub(behind)?;
        let past = self.log.range(first..);
        Some(past.map(|past| (&past.before, &past.changes)))
    }

    pub fn is_modified(&self) -> bool {
        self.history.state() != self.saved_state
    }

    /// Records that `snapshot`, of this buffer, has been written to storage. Later
    /// changes leave the buffer modified.
    pub fn mark_saved(&mut self, snapshot: &Snapshot) {
        self.saved_state = snapshot.state;
    }

    /// Gives `view` a cursor at the start, unless it already has a selection.
    pub fn attach_view(&mut self, view: ViewId) {
        self.views
            .entry(view)
            .or_insert_with(|| Selection::cursor(0));
    }

    pub fn detach_view(&mut self, view: ViewId) {
        self.views.remove(&view);
    }

    pub fn selection(&self, view: ViewId) -> Option<&Selection> {
        self.views.get(&view)
    }

    /// Sets a view's selection, computed against version `base`.
    pub fn set_selection(
        &mut self,
        view: ViewId,
        base: Version,
        selection: Selection,
    ) -> Result<(), ApplyError> {
        let mut transaction = Transaction::new(base, ChangeSet::default(), Origin::user(0));
        transaction.view = Some(view);
        transaction.selection = Some(selection);
        self.apply(transaction).map(|_| ())
    }

    /// Applies a transaction, first moving it past any changes made since its base
    /// version. A transaction without changes only sets the selection.
    pub fn apply(&mut self, transaction: Transaction) -> Result<Applied, ApplyError> {
        let Transaction {
            base,
            mut changes,
            origin,
            view,
            mut selection,
            mut mark,
            group,
        } = transaction;

        let mut views = view.into_iter().chain(mark.as_ref().map(|mark| mark.0));
        if views.any(|view| !self.views.contains_key(&view)) {
            return Err(ApplyError::UnknownView);
        }
        if base > self.version {
            return Err(ApplyError::FutureVersion);
        }
        let behind = usize::try_from(self.version.0 - base.0).map_err(|_| ApplyError::Expired)?;
        let first = self
            .log
            .len()
            .checked_sub(behind)
            .ok_or(ApplyError::Expired)?;
        let base_text = self.log.get(first).map_or(&self.text, |past| &past.before);
        changes.validate(base_text)?;
        if selection.is_some() || mark.is_some() {
            let mut result = base_text.clone();
            changes.apply(&mut result)?;
            let unfit = |selection: &Selection| !selection.fits(&result);
            if selection
                .as_ref()
                .is_some_and(|s| view.is_none() || unfit(s))
                || mark.as_ref().is_some_and(|mark| unfit(&mark.1))
            {
                return Err(ApplyError::InvalidSelection);
            }
        }

        for (past, made) in self.log.range(first..).zip(base.0 + 1..) {
            let (ours, theirs) =
                transform(&changes, &past.changes).map_err(|_| ApplyError::Conflict {
                    with: Version(made),
                })?;
            selection = selection.map(|selection| selection.map(&theirs, Assoc::Before));
            mark = mark.map(|(view, mark)| (view, mark.map(&theirs, Assoc::Before)));
            changes = ours;
        }

        if changes.is_empty() {
            if let (Some(view), Some(selection)) = (view, selection) {
                self.views.insert(view, selection);
            }
            self.views.extend(mark);
            return Ok(Applied {
                version: self.version,
                changes,
            });
        }

        let selection_before = view.and_then(|view| self.views.get(&view).cloned());
        let (applied, before) = self.commit(changes, view);
        if let (Some(view), Some(selection)) = (view, selection) {
            self.views.insert(view, selection);
        }
        self.views.extend(mark);
        let record = Record {
            author: origin.author,
            command: origin.command,
            view: view.map(|view| view.0),
            key: group,
            selection_before,
            selection_after: view.and_then(|view| self.views.get(&view).cloned()),
        };
        self.history.record(&applied.changes, &before, record);
        Ok(applied)
    }

    /// Reverses `author`'s latest change or group, leaving everyone else's changes
    /// as they are. `Ok(None)` means the author has nothing to undo.
    ///
    /// Fails with [`ApplyError::Blocked`] while another author's change that was
    /// built on it is in effect: one that deleted, or typed inside, the text
    /// concerned. If `view` made the change and the contents return to what they
    /// were, its earlier selection is restored.
    pub fn undo(
        &mut self,
        author: &Author,
        view: Option<ViewId>,
    ) -> Result<Option<Applied>, ApplyError> {
        self.revert(Direction::Undo, author, view)
    }

    /// Makes `author`'s latest undone change again, under the same conditions as
    /// [`Buffer::undo`]. Only the author's own new changes discard what can be
    /// redone.
    pub fn redo(
        &mut self,
        author: &Author,
        view: Option<ViewId>,
    ) -> Result<Option<Applied>, ApplyError> {
        self.revert(Direction::Redo, author, view)
    }

    /// The states `author`'s changes have brought the text through, in the order they were
    /// made, those on branches left by typing after an undo among them.
    pub fn undo_states(&self, author: &Author) -> Vec<UndoState> {
        self.history.states(author, self.saved_state, &self.text)
    }

    /// Takes the text to one of `author`'s states, under the conditions of
    /// [`Buffer::undo`] for every change on the way: it goes there whole or not at all.
    /// `Ok(None)` means there is no such state, or the text is in it.
    pub fn undo_to(
        &mut self,
        author: &Author,
        view: Option<ViewId>,
        target: UndoTarget,
    ) -> Result<Option<Applied>, ApplyError> {
        let Some(id) = self.history.state_at(author, target) else {
            return Ok(None);
        };
        self.check_view(view)?;
        let reverted = self.history.travel(author, id, &self.text);
        self.reverted(reverted, view)
    }

    /// The text as it is in one of `author`'s states and in the one before that, with other
    /// authors' changes as they are now. The buffer stays as it is.
    pub fn undo_texts(&self, author: &Author, id: u64) -> Result<Option<[Text; 2]>, ApplyError> {
        let states = self.undo_states(author);
        let Some(state) = states.iter().find(|state| state.id == id) else {
            return Ok(None);
        };
        let (mut history, mut text) = (self.history.clone(), self.text.clone());
        let mut at = |id| {
            let reverted = history
                .travel(author, id, &text)
                .map_err(|by| ApplyError::Blocked { by })?;
            if let Some(reverted) = reverted {
                reverted
                    .changes
                    .apply(&mut text)
                    .expect("made for this text");
            }
            Ok::<_, ApplyError>(text.clone())
        };
        Ok(Some([at(state.parent)?, at(id)?]))
    }

    /// How many calls of [`Buffer::undo`] take back all of `author`'s changes of the
    /// group `key` (see `Transaction::group`), or who is in the way of that.
    pub fn undoable(&self, author: &Author, key: u64) -> Result<usize, Author> {
        self.history.undoable(author, key, &self.text)
    }

    /// The command that made what [`Buffer::undo`] would reverse for `author`.
    pub fn undo_command(&self, author: &Author) -> Option<&str> {
        self.history.undo_command(author)
    }

    fn revert(
        &mut self,
        direction: Direction,
        author: &Author,
        view: Option<ViewId>,
    ) -> Result<Option<Applied>, ApplyError> {
        self.check_view(view)?;
        let reverted = self.history.revert(direction, author, &self.text);
        self.reverted(reverted, view)
    }

    fn check_view(&self, view: Option<ViewId>) -> Result<(), ApplyError> {
        match view.is_none_or(|view| self.views.contains_key(&view)) {
            true => Ok(()),
            false => Err(ApplyError::UnknownView),
        }
    }

    /// Makes the change that the history has carried out.
    fn reverted(
        &mut self,
        reverted: Result<Option<Reverted>, Author>,
        view: Option<ViewId>,
    ) -> Result<Option<Applied>, ApplyError> {
        let Some(reverted) = reverted.map_err(|by| ApplyError::Blocked { by })? else {
            return Ok(None);
        };
        let applied = if reverted.changes.is_empty() {
            Applied {
                version: self.version,
                changes: reverted.changes,
            }
        } else {
            self.commit(reverted.changes, view).0
        };
        if let Some((made_by, selection)) = reverted.restore
            && let Some(view) = view
            && view.0 == made_by
        {
            self.views.insert(view, selection);
        }
        Ok(Some(applied))
    }

    /// Changes the text, which `changes` must fit, records the change for rebasing
    /// and moves selections. The cursor of `author` follows inserted text; other
    /// cursors stay before it. Also returns the text as it was.
    fn commit(&mut self, changes: ChangeSet, author: Option<ViewId>) -> (Applied, Text) {
        let before = self.text.clone();
        changes
            .apply(&mut self.text)
            .expect("the changes were checked against this text");
        for (view, selection) in &mut self.views {
            let assoc = if Some(*view) == author {
                Assoc::After
            } else {
                Assoc::Before
            };
            *selection = selection.map(&changes, assoc);
        }
        self.version.0 += 1;
        self.log.push_back(Past {
            before: before.clone(),
            changes: changes.clone(),
        });
        while self.log.len() > self.log_limit {
            self.log.pop_front();
        }
        let applied = Applied {
            version: self.version,
            changes,
        };
        (applied, before)
    }
}
