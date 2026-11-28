//! Edits to a text, and how concurrent edits are combined.

use std::error::Error;
use std::fmt;
use std::ops::Range;

use crate::text::Text;

/// Replaces the bytes from `start` to `end` with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            start: range.start,
            end: range.end,
            text: text.into(),
        }
    }

    fn is_insertion(&self) -> bool {
        self.start == self.end
    }
}

/// Edits made together against one text. All offsets refer to that text.
///
/// The edits are in order, do not overlap, are separated by at least one unchanged
/// byte (edits that touch are merged) and each changes something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSet {
    edits: Vec<Edit>,
}

/// Why a change cannot be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeError {
    /// An edit ends before it starts.
    Reversed { start: usize, end: usize },
    /// Edits are out of order or overlap.
    Unordered { at: usize },
    /// An edit reaches past the end of the text.
    OutOfBounds { offset: usize, len: usize },
    /// An edit would split a character.
    SplitsCharacter { offset: usize },
}

impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reversed { start, end } => write!(f, "edit from {start} to {end} is reversed"),
            Self::Unordered { at } => write!(f, "edits are unordered or overlap at {at}"),
            Self::OutOfBounds { offset, len } => {
                write!(f, "offset {offset} is past the end of {len} bytes")
            }
            Self::SplitsCharacter { offset } => write!(f, "offset {offset} splits a character"),
        }
    }
}

impl Error for ChangeError {}

/// Two change sets touch the same bytes, so neither can be applied after the other
/// without discarding intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Start of the first edit that clashes, in the shared original text.
    pub at: usize,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "concurrent edits overlap at {}", self.at)
    }
}

impl Error for Conflict {}

/// Which side of text inserted exactly at a position that position ends up on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assoc {
    /// Stay before the inserted text.
    Before,
    /// Move after the inserted text.
    After,
}

impl ChangeSet {
    /// Builds a change set from edits given in order of position.
    pub fn new(edits: impl IntoIterator<Item = Edit>) -> Result<Self, ChangeError> {
        let mut merged: Vec<Edit> = Vec::new();
        for edit in edits {
            if edit.start > edit.end {
                return Err(ChangeError::Reversed {
                    start: edit.start,
                    end: edit.end,
                });
            }
            match merged.last_mut() {
                Some(last) if edit.start < last.end => {
                    return Err(ChangeError::Unordered { at: edit.start });
                }
                Some(last) if edit.start == last.end => {
                    last.end = edit.end;
                    last.text.push_str(&edit.text);
                }
                _ => merged.push(edit),
            }
        }
        merged.retain(|edit| !edit.is_insertion() || !edit.text.is_empty());
        Ok(Self { edits: merged })
    }

    /// Inserts `text` at `at`.
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        let text = text.into();
        let edits = if text.is_empty() {
            Vec::new()
        } else {
            vec![Edit::new(at..at, text)]
        };
        Self { edits }
    }

    /// Replaces `range` with `text`.
    pub fn replace(range: Range<usize>, text: impl Into<String>) -> Result<Self, ChangeError> {
        Self::new([Edit::new(range, text)])
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    /// Checks that every edit fits `text`.
    pub fn validate(&self, text: &Text) -> Result<(), ChangeError> {
        for edit in &self.edits {
            for offset in [edit.start, edit.end] {
                if offset > text.len() {
                    return Err(ChangeError::OutOfBounds {
                        offset,
                        len: text.len(),
                    });
                }
                if !text.is_char_boundary(offset) {
                    return Err(ChangeError::SplitsCharacter { offset });
                }
            }
        }
        Ok(())
    }

    /// Applies the change to `text` and returns the change that reverses it. On
    /// error, `text` is left as it was.
    pub fn apply(&self, text: &mut Text) -> Result<ChangeSet, ChangeError> {
        self.validate(text)?;
        let mut shift = Shift::default();
        let inverse = self
            .edits
            .iter()
            .map(|edit| {
                let start = shift.apply(edit.start);
                shift.add(edit);
                let removed = text
                    .slice(edit.start..edit.end)
                    .expect("the edit was validated");
                Edit::new(start..start + edit.text.len(), removed)
            })
            .collect();
        // From the end, so that earlier offsets stay valid.
        for edit in self.edits.iter().rev() {
            text.replace(edit.start..edit.end, &edit.text);
        }
        Ok(ChangeSet { edits: inverse })
    }

    /// Where a position in the original text is after the change. A position inside
    /// replaced text, or exactly at an insertion, goes to the side `assoc` names.
    pub fn map_offset(&self, offset: usize, assoc: Assoc) -> usize {
        let mut shift = Shift::default();
        for edit in &self.edits {
            if offset < edit.start {
                break;
            }
            if offset <= edit.end {
                let start = shift.apply(edit.start);
                let end = start + edit.text.len();
                return match assoc {
                    _ if !edit.is_insertion() && offset == edit.start => start,
                    _ if !edit.is_insertion() && offset == edit.end => end,
                    Assoc::Before => start,
                    Assoc::After => end,
                };
            }
            shift.add(edit);
        }
        shift.apply(offset)
    }

    /// This change, moved so that it applies after `other`. Both start from the
    /// same text. `other_first` orders two insertions at the same position.
    fn after(&self, other: &ChangeSet, other_first: bool) -> Result<ChangeSet, Conflict> {
        let mut earlier = other.edits.iter().peekable();
        let mut shift = Shift::default();
        let mut moved = Vec::with_capacity(self.edits.len());
        for edit in &self.edits {
            while let Some(theirs) = earlier.next_if(|theirs| {
                if edit.is_insertion() && theirs.is_insertion() && edit.start == theirs.start {
                    other_first
                } else {
                    theirs.end <= edit.start
                }
            }) {
                shift.add(theirs);
            }
            if let Some(theirs) = earlier.peek()
                && theirs.start < edit.end
                && edit.start < theirs.end
            {
                return Err(Conflict {
                    at: edit.start.max(theirs.start),
                });
            }
            let start = shift.apply(edit.start);
            let end = start + (edit.end - edit.start);
            moved.push(Edit::new(start..end, edit.text.clone()));
        }
        Ok(ChangeSet::new(moved).expect("moved edits stay in order"))
    }
}

/// How far the edits seen so far move the text that follows them.
#[derive(Default)]
struct Shift {
    removed: usize,
    added: usize,
}

impl Shift {
    fn add(&mut self, edit: &Edit) {
        self.removed += edit.end - edit.start;
        self.added += edit.text.len();
    }

    /// `offset` must be at or after every edit added.
    fn apply(&self, offset: usize) -> usize {
        offset + self.added - self.removed
    }
}

/// Combines two changes made to the same text. Returns `(a2, b2)` such that
/// applying `b` then `a2` gives the same result as applying `a` then `b2`.
///
/// `b` has priority: where both insert at one position, the text of `b` comes
/// first. Changes that replace or delete the same bytes, or insert inside bytes the
/// other replaces, conflict.
pub fn transform(a: &ChangeSet, b: &ChangeSet) -> Result<(ChangeSet, ChangeSet), Conflict> {
    Ok((a.after(b, true)?, b.after(a, false)?))
}
