//! Joining what one command did at each of several cursors, having been run once for
//! every cursor as if it were the only one, into one change to the text.

use vyne_core::Edit;

/// The edits of all the parts as one list that does not overlap, and where a place in
/// the text after one part's edits is in the text after them all.
pub(crate) struct Joined {
    pub(crate) edits: Vec<Edit>,
    /// The parts that made each edit, the first one first.
    makers: Vec<Vec<usize>>,
    /// How far the edits before each one move what is at it, and all of them the end.
    shifts: Vec<isize>,
    /// Each part's own edits in order, and which of the joined ones each became.
    own: Vec<Vec<(Edit, usize)>>,
}

fn grown(edit: &Edit) -> isize {
    edit.text.len().cast_signed() - (edit.end - edit.start).cast_signed()
}

impl Joined {
    /// What two parts both do is done once, and what they both delete is gone once.
    /// Where else two would change the same text, the first one does.
    pub(crate) fn new(parts: Vec<Vec<Edit>>) -> Self {
        let mut own: Vec<Vec<(Edit, usize)>> = Vec::with_capacity(parts.len());
        let mut all: Vec<(Edit, usize, usize)> = Vec::new();
        for (part, mut edits) in parts.into_iter().enumerate() {
            edits.sort_by_key(|edit| (edit.start, edit.end));
            let numbered = edits.iter().cloned().enumerate();
            all.extend(numbered.map(|(at, edit)| (edit, part, at)));
            own.push(edits.into_iter().map(|edit| (edit, 0)).collect());
        }
        all.sort_by_key(|(edit, part, at)| (edit.start, edit.end, *part, *at));
        let mut edits: Vec<Edit> = Vec::with_capacity(all.len());
        let mut makers: Vec<Vec<usize>> = Vec::with_capacity(all.len());
        for (edit, part, at) in all {
            let same = edits.iter().rposition(|other| *other == edit);
            let beside = |index: &usize| {
                let since = &edits[*index..];
                since
                    .iter()
                    .all(|other| (other.start, other.end) == (edit.start, edit.end))
                    && !makers[*index].contains(&part)
            };
            let index = match same.filter(beside) {
                Some(index) => index,
                None => {
                    match edits.last_mut() {
                        Some(last) if edit.start < last.end => {
                            if edit.text.is_empty() && last.text.is_empty() {
                                last.end = last.end.max(edit.end);
                            }
                        }
                        _ => {
                            edits.push(edit);
                            makers.push(Vec::new());
                        }
                    }
                    edits.len() - 1
                }
            };
            makers[index].push(part);
            own[part][at].1 = index;
        }
        let mut shifts = vec![0];
        for edit in &edits {
            shifts.push(shifts[shifts.len() - 1] + grown(edit));
        }
        Self {
            edits,
            makers,
            shifts,
            own,
        }
    }

    /// Where a place is after every edit, told in the text after one part's own.
    pub(crate) fn place(&self, part: usize, at: usize) -> usize {
        let mut shift = 0;
        for (edit, index) in &self.own[part] {
            let start = edit.start.saturating_add_signed(shift);
            if at < start {
                break;
            }
            if at <= start + edit.text.len() {
                let joined = &self.edits[*index];
                let from = joined.start.saturating_add_signed(self.shifts[*index]);
                return match joined.text == edit.text {
                    true => from + at - start,
                    false => from + joined.text.len(),
                };
            }
            shift += grown(edit);
        }
        self.after(part, at.saturating_add_signed(-shift))
    }

    /// Where a place in the text before any edit is after them all, for a part.
    pub(crate) fn after(&self, part: usize, at: usize) -> usize {
        // Those wholly before it, and what is put in right there by it or a part before.
        let before = self.edits.partition_point(|edit| edit.end < at);
        for (index, edit) in self.edits.iter().enumerate().skip(before) {
            let insertion = edit.start == edit.end;
            let passed = match insertion {
                true => edit.end == at && self.makers[index][0] <= part,
                false => edit.end <= at,
            };
            if !passed {
                let from = edit.start.saturating_add_signed(self.shifts[index]);
                return match edit.start < at {
                    true => from + edit.text.len(),
                    false => at.saturating_add_signed(self.shifts[index]),
                };
            }
        }
        at.saturating_add_signed(self.shifts[self.edits.len()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(start: usize, end: usize, text: &str) -> Edit {
        Edit::new(start..end, text)
    }

    #[test]
    fn places_follow_the_edits_of_the_other_parts() {
        // "ab" deletes at 0 and at 1, and "X" goes in at 5.
        let parts = vec![
            vec![edit(0, 1, "")],
            vec![edit(1, 2, "")],
            vec![edit(5, 5, "X")],
        ];
        let joined = Joined::new(parts);
        assert_eq!(joined.edits.len(), 3);
        // Each left its cursor where it deleted, the last one after what it put in.
        let places = [joined.place(0, 0), joined.place(1, 1), joined.place(2, 6)];
        assert_eq!(places, [0, 0, 4]);
        // A place none of its own edits are near moves with those of the others.
        assert_eq!(joined.place(0, 7), 7);
    }

    #[test]
    fn what_two_parts_both_do_is_done_once() {
        let line = vec![edit(0, 4, "")];
        let joined = Joined::new(vec![line.clone(), line, vec![edit(2, 6, "")]]);
        assert_eq!(joined.edits, [edit(0, 6, "")]);
        assert_eq!(
            [joined.place(0, 0), joined.place(1, 0), joined.place(2, 2)],
            [0; 3]
        );
        // An indentation put before one line by two cursors on it.
        let indent = vec![edit(0, 0, "  ")];
        let joined = Joined::new(vec![indent.clone(), indent]);
        assert_eq!(joined.edits, [edit(0, 0, "  ")]);
        assert_eq!([joined.place(0, 3), joined.place(1, 5)], [3, 5]);
    }

    #[test]
    fn the_first_part_changes_what_two_would_change_differently() {
        let joined = Joined::new(vec![vec![edit(0, 3, "new")], vec![edit(2, 4, "x")]]);
        assert_eq!(joined.edits, [edit(0, 3, "new")]);
        assert_eq!(joined.place(1, 2), 3);
        // Pieces put in at one place stay in order, each with its cursor after it.
        let joined = Joined::new(vec![vec![edit(2, 2, "one")], vec![edit(2, 2, "two")]]);
        assert_eq!(joined.edits, [edit(2, 2, "one"), edit(2, 2, "two")]);
        assert_eq!([joined.place(0, 5), joined.place(1, 5)], [5, 8]);
    }
}
