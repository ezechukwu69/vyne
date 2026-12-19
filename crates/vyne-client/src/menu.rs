//! How the lists at the bottom of the window are arranged: where a prompt's input
//! shows in its candidates, and the columns of what can follow a prefix.
//!
//! These are stand-ins: the plan has Scheme lay such lists out (section 1.9), and the
//! server say where a candidate matches once matching can be changed (M2).

use std::ops::Range;

use vyne_protocol::KeyHint;

/// The fewest and the most columns of text kept for a candidate's name and key,
/// before the descriptions.
const NAMES: (usize, usize) = (28, 56);

/// Where the text at the start of `text` is `word`, ignoring case if `fold`: how
/// many bytes of `text` it takes.
fn begins(text: &str, word: &str, fold: bool) -> Option<usize> {
    let mut rest = text.chars();
    let mut taken = 0;
    for wanted in word.chars() {
        let found = rest.next()?;
        let same = found == wanted || (fold && found.to_lowercase().eq(wanted.to_lowercase()));
        if !same {
            return None;
        }
        taken += found.len_utf8();
    }
    Some(taken)
}

/// Where the words of a prompt's input are first found in a candidate, in order and
/// apart, to show why it is offered. In a file prompt what follows the last `/` is
/// looked for. This follows how candidates are matched: a word without capitals
/// matches either case.
pub fn matched(input: &str, candidate: &str, files: bool) -> Vec<Range<usize>> {
    let query = match input.rfind('/') {
        Some(slash) if files => &input[slash + 1..],
        _ => input,
    };
    let mut found: Vec<Range<usize>> = query
        .split_whitespace()
        .filter_map(|word| {
            let fold = !word.chars().any(char::is_uppercase);
            candidate.char_indices().find_map(|(at, _)| {
                begins(&candidate[at..], word, fold).map(|taken| at..at + taken)
            })
        })
        .collect();
    found.sort_by_key(|range| (range.start, range.end));
    found.dedup_by(|next, kept| {
        let joins = next.start <= kept.end;
        if joins {
            kept.end = kept.end.max(next.end);
        }
        joins
    });
    found
}

/// The part of a prompt's input to show in `room` columns of text so that the cursor,
/// at the byte `cursor`, is in sight: the input with its start left out if need be,
/// and where the cursor then is.
pub fn tail(input: &str, cursor: usize, room: usize) -> (String, usize) {
    let before = input[..cursor].chars().count();
    // A column for the cursor itself, and one for the mark of what is left out.
    let keep = room.saturating_sub(2);
    if before <= keep {
        return (input.to_owned(), cursor);
    }
    let from = input
        .char_indices()
        .nth(before - keep)
        .map_or(cursor, |(at, _)| at);
    let shown = format!("…{}", &input[from..]);
    (shown, cursor - from + '…'.len_utf8())
}

/// The first of a menu's lines to draw where only `room` of them fit: the line `at`, of the
/// chosen entry, is in the middle where it can be.
pub fn first_line(lines: usize, room: usize, at: usize) -> usize {
    at.saturating_sub(room / 2).min(lines.saturating_sub(room))
}

/// What says that lines of a menu are out of view, and the keys that go to them.
pub fn out_of_view(before: usize, after: usize) -> Option<String> {
    let parts: Vec<String> = [("▴", before), ("▾", after)]
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(mark, count)| format!("{mark} {count} more"))
        .collect();
    (!parts.is_empty()).then(|| format!("{}: C-n C-p", parts.join(" ")))
}

/// How many columns of text the names and keys of these candidates need, so that
/// what follows them lines up.
pub fn name_columns<'a>(candidates: impl Iterator<Item = (&'a str, &'a str)>) -> usize {
    let widest = candidates
        .map(|(name, key)| {
            let key = match key {
                "" => 0,
                key => key.chars().count() + 3,
            };
            name.chars().count() + key
        })
        .max()
        .unwrap_or(0);
    (widest + 2).clamp(NAMES.0, NAMES.1)
}

/// What can follow a prefix, set out in columns read downwards.
#[derive(Debug, PartialEq, Eq)]
pub struct Grid<'a> {
    pub columns: Vec<&'a [KeyHint]>,
    /// How wide the longest key is, in columns of text.
    pub keys: usize,
    /// How many are left out for want of room.
    pub hidden: usize,
    /// How wide each column is, in columns of text; a label longer than what is left of
    /// it is cut.
    pub wide: usize,
}

/// The columns the design sets which-key in, when there is room for them.
const FOUR: usize = 4;
/// The least a label is given in a column of the design's four.
const LEAST_LABEL: usize = 12;
/// The longest label that widens the columns: a longer one is cut, so that one long
/// name does not leave a small screen with a single column.
const WIDEST_LABEL: usize = 24;

/// Whether more keys follow a hint's key.
pub fn prefix(hint: &KeyHint) -> bool {
    hint.command
        .as_deref()
        .is_none_or(|command| command.starts_with('+'))
}

/// What a hint says its key does: the command's name read as words, the prefix's
/// name after a `+`, or for a prefix with no name, that more keys follow.
pub fn label(hint: &KeyHint) -> String {
    match hint.command.as_deref() {
        None => "more keys…".to_owned(),
        Some(name) if prefix(hint) => name.to_owned(),
        Some(command) => command.replace('-', " "),
    }
}

/// Sets out `hints` in a width of `width` columns of text and at most `rows` rows.
pub fn grid(hints: &[KeyHint], width: usize, rows: usize) -> Grid<'_> {
    let longest = |of: &dyn Fn(&KeyHint) -> usize| hints.iter().map(of).max().unwrap_or(0);
    let keys = longest(&|hint| hint.key.chars().count());
    let names = longest(&|hint| label(hint).chars().count()).min(WIDEST_LABEL);
    // A key in its cap, a space, a label, and space before the next column.
    let natural = keys + 3 + names + 3;
    let (across, wide) = if width >= FOUR * (keys + 3 + LEAST_LABEL + 3) {
        // Four columns of an equal share of the width, as the design draws them.
        (FOUR, width / FOUR)
    } else {
        ((width / natural).max(1), natural)
    };
    let down = hints.len().div_ceil(across).min(rows.max(1)).max(1);
    let shown = hints.len().min(across * down);
    Grid {
        columns: hints[..shown].chunks(down).collect(),
        keys,
        hidden: hints.len() - shown,
        wide,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_taller_than_its_room_shows_the_lines_about_the_chosen_one() {
        assert_eq!(first_line(10, 12, 9), 0);
        assert_eq!(first_line(30, 10, 2), 0);
        assert_eq!(first_line(30, 10, 15), 10);
        assert_eq!(first_line(30, 10, 29), 20);
        assert_eq!(first_line(3, 0, 1), 1);
        assert_eq!(out_of_view(0, 0), None);
        assert_eq!(out_of_view(0, 4).as_deref(), Some("▾ 4 more: C-n C-p"));
        assert_eq!(
            out_of_view(2, 4).as_deref(),
            Some("▴ 2 more ▾ 4 more: C-n C-p")
        );
    }

    #[test]
    // Each expected list is of ranges, however many.
    #[allow(clippy::single_range_in_vec_init)]
    fn words_are_shown_where_they_are_found() {
        assert_eq!(matched("buf sw", "switch-to-buffer", false), [0..2, 10..13]);
        assert!(matched("Red", "redo", false).is_empty());
        assert_eq!(matched("red", "ReDraw", false), [0..3]);
        assert_eq!(matched("sw wi", "switch", false), [0..3]);
        assert_eq!(matched("/a/b/ma", "main.rs", true), [0..2]);
        assert_eq!(matched("é", "café", false), [3..5]);
        assert!(matched("", "a", false).is_empty());
    }

    #[test]
    fn a_long_input_loses_its_start_to_keep_the_cursor_in_sight() {
        assert_eq!(tail("/a/b", 4, 10), ("/a/b".to_owned(), 4));
        assert_eq!(tail("abcdefgh", 8, 6), ("…efgh".to_owned(), 7));
        assert_eq!(tail("abcdefgh", 1, 6), ("abcdefgh".to_owned(), 1));
        assert_eq!(tail("éééé", 8, 3), ("…é".to_owned(), 5));
        assert_eq!(tail("ab", 2, 0), ("…".to_owned(), 3));
    }

    #[test]
    fn hints_fill_columns_downwards_and_say_what_is_left_out() {
        let hints: Vec<KeyHint> = (0..7)
            .map(|n| KeyHint {
                key: n.to_string(),
                command: Some("undo".to_owned()),
            })
            .collect();
        let lengths = |grid: Grid<'_>| {
            let columns: Vec<usize> = grid.columns.iter().map(|c| c.len()).collect();
            (columns, grid.hidden)
        };
        // Each entry takes 11 columns of text.
        assert_eq!(lengths(grid(&hints, 35, 8)), (vec![3, 3, 1], 0));
        assert_eq!(lengths(grid(&hints, 35, 2)), (vec![2, 2, 2], 1));
        assert_eq!(lengths(grid(&hints, 1, 3)), (vec![3], 4));
        assert_eq!(lengths(grid(&[], 80, 8)), (vec![], 0));
        // With room for them, they are four columns of a quarter of the width each.
        let many: Vec<KeyHint> = hints.iter().cloned().cycle().take(20).collect();
        let four = grid(&many, 100, 8);
        assert_eq!((four.columns.len(), four.wide, four.hidden), (4, 25, 0));
        assert_eq!(label(&hints[0]), "undo");
        let prefix = KeyHint {
            key: "p".to_owned(),
            command: None,
        };
        assert_eq!(label(&prefix), "more keys…");
        let named = KeyHint {
            key: "p".to_owned(),
            command: Some("+mouse-and-keys".to_owned()),
        };
        assert_eq!(label(&named), "+mouse-and-keys");
        assert!(super::prefix(&named) && super::prefix(&prefix) && !super::prefix(&hints[0]));
        // One long name does not cost the others their columns.
        let mut long = vec![hints[0].clone(); 4];
        long[0].command = Some("x".repeat(60));
        assert_eq!(grid(&long, 70, 8).columns.len(), 2);
        let find = KeyHint {
            key: "f".to_owned(),
            command: Some("find-file".to_owned()),
        };
        assert_eq!(label(&find), "find file");
    }
}
