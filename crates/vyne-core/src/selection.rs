//! One or more selected ranges, which follow edits.

use crate::change::{Assoc, ChangeSet};
use crate::text::Text;

/// A selection from `anchor` to `head`, where `head` is the end that moves. Equal
/// ends make a cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionRange {
    pub anchor: usize,
    pub head: usize,
}

impl SelectionRange {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn cursor(at: usize) -> Self {
        Self::new(at, at)
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_cursor(&self) -> bool {
        self.anchor == self.head
    }

    /// A range over `start..end` that points the same way as `self`.
    fn spanning(&self, start: usize, end: usize) -> Self {
        if self.anchor <= self.head {
            Self::new(start, end)
        } else {
            Self::new(end, start)
        }
    }

    fn map(&self, changes: &ChangeSet, assoc: Assoc) -> Self {
        if self.is_cursor() {
            return Self::cursor(changes.map_offset(self.head, assoc));
        }
        // Text inserted at either edge stays outside the selection.
        let start = changes.map_offset(self.start(), Assoc::After);
        let end = changes.map_offset(self.end(), Assoc::Before);
        self.spanning(start.min(end), end)
    }
}

/// At least one range, one of them primary. Ranges are in order and do not overlap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    ranges: Vec<SelectionRange>,
    primary: usize,
}

impl Selection {
    pub fn cursor(at: usize) -> Self {
        Self {
            ranges: vec![SelectionRange::cursor(at)],
            primary: 0,
        }
    }

    /// Orders the ranges and merges those that overlap, including a cursor at the
    /// edge of a range. Returns `None` if `primary` does not name a range.
    pub fn new(ranges: Vec<SelectionRange>, primary: usize) -> Option<Self> {
        if primary >= ranges.len() {
            return None;
        }
        let mut order: Vec<usize> = (0..ranges.len()).collect();
        order.sort_by_key(|&index| (ranges[index].start(), ranges[index].end()));

        let mut merged: Vec<SelectionRange> = Vec::with_capacity(ranges.len());
        let mut merged_primary = 0;
        for index in order {
            let next = ranges[index];
            match merged.last_mut() {
                Some(last)
                    if next.start() < last.end()
                        || next.start() == last.start()
                        || (next.start() == last.end()
                            && (next.is_cursor() || last.is_cursor())) =>
                {
                    // The primary range decides which way the result points.
                    let pointing = if index == primary { next } else { *last };
                    *last = pointing.spanning(last.start(), last.end().max(next.end()));
                }
                _ => merged.push(next),
            }
            if index == primary {
                merged_primary = merged.len() - 1;
            }
        }
        Some(Self {
            ranges: merged,
            primary: merged_primary,
        })
    }

    pub fn ranges(&self) -> &[SelectionRange] {
        &self.ranges
    }

    pub fn primary(&self) -> SelectionRange {
        self.ranges[self.primary]
    }

    pub fn primary_index(&self) -> usize {
        self.primary
    }

    /// With one more cursor, the primary one, at `at`, or without the range that holds
    /// that place if it is not the only one.
    pub(crate) fn toggled(&self, at: usize) -> Self {
        let mut ranges = self.ranges.clone();
        let held = ranges.iter().position(|r| r.start() <= at && at <= r.end());
        match held {
            Some(held) if ranges.len() > 1 => {
                ranges.remove(held);
                let primary = self.primary - usize::from(self.primary > held);
                let primary = primary.min(ranges.len() - 1);
                Self { ranges, primary }
            }
            Some(_) => self.clone(),
            None => {
                ranges.push(SelectionRange::cursor(at));
                let last = ranges.len() - 1;
                Self::new(ranges, last).expect("the last is one of them")
            }
        }
    }

    /// Whether every end is within `text` and between characters.
    pub fn fits(&self, text: &Text) -> bool {
        self.ranges
            .iter()
            .all(|r| text.is_char_boundary(r.anchor) && text.is_char_boundary(r.head))
    }

    /// The selection after `changes`. `assoc` places cursors that sit where text
    /// is inserted or replaced.
    pub fn map(&self, changes: &ChangeSet, assoc: Assoc) -> Self {
        let ranges = self.ranges.iter().map(|r| r.map(changes, assoc)).collect();
        Self::new(ranges, self.primary).expect("mapping keeps every range")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_given_a_cursor_or_loses_the_one_on_it() {
        let one = Selection::cursor(5);
        let two = one.toggled(2);
        assert_eq!((two.ranges().len(), two.primary().head), (2, 2));
        // The only one stays, and the primary one is never lost track of.
        assert_eq!(two.toggled(2).primary().head, 5);
        assert_eq!(two.toggled(5).primary().head, 2);
        assert_eq!(two.toggled(5).toggled(2).ranges().len(), 1);
    }
}
