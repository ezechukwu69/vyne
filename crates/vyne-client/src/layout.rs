//! A text window turned into rows to draw: what each shows, which stretches are in
//! a face, and where the cursors are. Positions here are bytes of the text shown,
//! which differs from the buffer's where a character cannot be shown as it is.

use std::ops::Range;

use vyne_protocol::{Line, Position, TextWindow};

/// How far apart tab stops are, in characters.
const TAB_WIDTH: usize = 8;

/// Shows where part of a very long line was left out.
const MORE: char = '…';

/// The face of selected text.
pub const SELECTION: &str = "selection";
/// The face of the character under a cursor.
pub const CURSOR: &str = "cursor";

/// A line to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The line's number, counting from zero.
    pub number: u64,
    /// Whether this is a further row of a line that is wrapped.
    pub continues: bool,
    pub text: String,
    /// Stretches in a face, later ones over earlier ones.
    pub marks: Vec<Mark>,
    pub cursors: Vec<Cursor>,
    /// Whether the cursor of the primary selection is on this line.
    pub current: bool,
    /// Where in the text the line's own spaces and tabs are shown, in order, and
    /// whether each is a tab.
    pub blanks: Vec<(usize, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<usize>,
    pub face: String,
    /// Whether the line break after the text is in the face too.
    pub line_break: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// The bytes of the character under it, none at the end of a line.
    pub range: Range<usize>,
    pub primary: bool,
}

/// A stretch of a row's text and the faces it is in, the last on top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    pub len: usize,
    pub faces: Vec<&'a str>,
}

/// A line as it is shown, and where in that each place of the buffer's line is.
struct Shown {
    text: String,
    /// For each character of the part sent: its byte in that part and in `text`.
    places: Vec<(usize, usize)>,
    /// The bytes of the part sent.
    sent: usize,
    /// Where the part's text ends in `text`.
    end: usize,
    blanks: Vec<(usize, bool)>,
    /// How many bytes of the line come before the part sent.
    start: u64,
    /// Whether a further row of the line follows, which has the places after this
    /// part and the line break.
    goes_on: bool,
}

impl Shown {
    fn new(line: &Line, goes_on: bool) -> Self {
        let mut text = String::new();
        // What came before a further row is on the rows above, not left out.
        if line.start > 0 && !line.continues {
            text.push(MORE);
        }
        let mut places = Vec::new();
        let mut blanks = Vec::new();
        let mut column = 0;
        for (byte, c) in line.text.char_indices() {
            places.push((byte, text.len()));
            if matches!(c, ' ' | '\t') {
                blanks.push((text.len(), c == '\t'));
            }
            match c {
                '\t' => {
                    let width = TAB_WIDTH - column % TAB_WIDTH;
                    text.extend(std::iter::repeat_n(' ', width));
                    column += width;
                    continue;
                }
                // Control characters, as Emacs shows them.
                '\0'..='\u{1f}' | '\u{7f}' => {
                    text.push('^');
                    text.push(char::from((c as u8) ^ 0x40));
                    column += 2;
                    continue;
                }
                // These would be taken for line breaks, or can be shown no better.
                '\u{2028}' | '\u{2029}' => text.push(char::REPLACEMENT_CHARACTER),
                c if c.is_control() => text.push(char::REPLACEMENT_CHARACTER),
                c => text.push(c),
            }
            column += 1;
        }
        let end = text.len();
        if line.cut {
            text.push(MORE);
        }
        Self {
            text,
            blanks,
            places,
            sent: line.text.len(),
            end,
            start: line.start,
            goes_on,
        }
    }

    /// Where a column of the line is shown. A column outside the part sent is at its
    /// nearer end.
    fn at(&self, column: u64) -> usize {
        let byte = column.saturating_sub(self.start);
        if byte >= self.sent as u64 {
            return self.end;
        }
        // The character that holds the byte.
        let after = self
            .places
            .partition_point(|&(source, _)| source as u64 <= byte);
        let first = self.places.first().map_or(self.end, |&(_, shown)| shown);
        after
            .checked_sub(1)
            .map_or(first, |index| self.places[index].1)
    }

    /// What a cursor at a column covers, if the column is in the part sent.
    fn cursor(&self, column: u64) -> Option<Range<usize>> {
        let byte = column.checked_sub(self.start)?;
        let past = u64::from(!self.goes_on);
        if byte >= self.sent as u64 + past {
            return None;
        }
        let start = self.at(column);
        // Of a tab, the first of its spaces; of anything else, all that shows it.
        let after = self
            .places
            .iter()
            .map(|&(_, shown)| shown)
            .find(|&shown| shown > start)
            .unwrap_or(self.end);
        let end = if self.text[start..after].starts_with(' ') {
            start + 1
        } else {
            after
        };
        Some(start..end.max(start))
    }

    /// The mark of what a stretch of the buffer covers of line `number`, if any.
    fn mark(&self, number: u64, from: Position, to: Position, face: &str) -> Option<Mark> {
        if number < from.line || number > to.line {
            return None;
        }
        let start = if number == from.line {
            self.at(from.column)
        } else {
            0
        };
        let end = if number == to.line {
            self.at(to.column)
        } else {
            self.text.len()
        };
        let line_break = number < to.line && !self.goes_on;
        (start < end || line_break).then(|| Mark {
            range: start..end.max(start),
            face: face.to_owned(),
            line_break,
        })
    }
}

/// The rows of a text window, in order.
pub fn rows(window: &TextWindow) -> Vec<Row> {
    let mut next = window.first_line;
    let lines = window.lines.iter().enumerate();
    lines
        .map(|(index, line)| {
            // Further rows of a line have its number.
            let number = next - u64::from(index > 0 && line.continues);
            next = number + 1;
            let goes_on = window.lines.get(index + 1);
            let goes_on = goes_on.is_some_and(|line| line.continues);
            let shown = Shown::new(line, goes_on);
            let selected = window.selections.iter().filter_map(|selection| {
                let (anchor, head) = (selection.anchor, selection.head);
                let (from, to) = (anchor.min(head), anchor.max(head));
                shown.mark(number, from, to, SELECTION)
            });
            let highlighted = window.highlights.iter().filter_map(|highlight| {
                shown.mark(number, highlight.start, highlight.end, &highlight.face)
            });
            // Beneath the selections and what a search found.
            let locked = window
                .font_lock
                .iter()
                .filter_map(|locked| shown.mark(number, locked.start, locked.end, &locked.face));
            let marks = locked.chain(selected).chain(highlighted).collect();
            let current = window.cursor.line == number;
            // The primary cursor is the window's, which is sent even when the
            // selections past a limit are not.
            let primary = current.then_some((window.cursor.column, true));
            let others = window
                .selections
                .iter()
                .filter(|selection| !selection.primary && selection.head.line == number)
                .map(|selection| (selection.head.column, false));
            let cursors = primary
                .into_iter()
                .chain(others)
                .filter_map(|(column, primary)| {
                    let range = shown.cursor(column)?;
                    Some(Cursor { range, primary })
                })
                .collect();
            Row {
                number,
                continues: line.continues,
                text: shown.text,
                blanks: shown.blanks,
                marks,
                cursors,
                current,
            }
        })
        .collect()
}

/// A row's text cut wherever its faces change, in order.
pub fn segments(row: &Row) -> Vec<Segment<'_>> {
    let length = row.text.len();
    let mut cuts = vec![0, length];
    let stretches = row
        .marks
        .iter()
        .map(|mark| &mark.range)
        .chain(row.cursors.iter().map(|cursor| &cursor.range));
    for range in stretches {
        cuts.extend([range.start.min(length), range.end.min(length)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|pair| {
            let covers = |range: &Range<usize>| range.start <= pair[0] && range.end >= pair[1];
            let marks = row
                .marks
                .iter()
                .filter(|mark| covers(&mark.range))
                .map(|mark| mark.face.as_str());
            let cursor = row
                .cursors
                .iter()
                .any(|cursor| covers(&cursor.range))
                .then_some(CURSOR);
            Segment {
                len: pair[1] - pair[0],
                faces: marks.chain(cursor).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vyne_protocol::{Highlight, Selected};

    use super::*;

    fn line(text: &str) -> Line {
        Line {
            start: 0,
            text: text.to_owned(),
            cut: false,
            continues: false,
        }
    }

    fn at(line: u64, column: u64) -> Position {
        Position { line, column }
    }

    fn window(first_line: u64, lines: &[&str], cursor: Position) -> TextWindow {
        TextWindow {
            id: 0,
            rows: 0,
            buffer: 0,
            name: "a".to_owned(),
            modified: false,
            revision: 0,
            first_line,
            line_count: first_line + lines.len() as u64,
            lines: lines.iter().map(|text| line(text)).collect(),
            cursor,
            selections: Vec::new(),
            focused: true,
            offset: 0,
            highlights: Vec::new(),
            font_lock: Vec::new(),
            settings: Default::default(),
            modes: Vec::new(),
        }
    }

    fn cursor(range: Range<usize>) -> Cursor {
        Cursor {
            range,
            primary: true,
        }
    }

    #[test]
    fn the_lines_own_blanks_are_told_apart_from_what_shows_them() {
        let line = Line {
            text: "a\tb c".to_owned(),
            start: 0,
            cut: false,
            continues: false,
        };
        // The tab is shown as seven spaces, and is one blank.
        assert_eq!(Shown::new(&line, false).blanks, [(1, true), (9, false)]);
    }

    #[test]
    fn further_rows_of_a_line_have_its_number_and_its_later_places() {
        // The first line begins above the window, and is on two of its rows.
        let mut shown = window(4, &["cd ", "ef", "g"], at(4, 5));
        shown.lines[0].start = 2;
        shown.lines[1].start = 5;
        shown.lines[0].continues = true;
        shown.lines[1].continues = true;
        shown.selections = vec![Selected {
            anchor: at(4, 3),
            head: at(5, 1),
            primary: false,
        }];
        let found = rows(&shown);
        let numbers: Vec<_> = found
            .iter()
            .map(|row| (row.number, row.continues))
            .collect();
        assert_eq!(numbers, [(4, true), (4, true), (5, false)]);
        assert_eq!(found[0].text, "cd ");
        // The cursor between the two rows is at the start of the second.
        assert!(found[0].cursors.is_empty());
        assert_eq!(found[1].cursors, [cursor(0..1)]);
        // The line break is selected after the last row alone.
        let marked = |row: &Row| {
            row.marks
                .iter()
                .map(|mark| (mark.range.clone(), mark.line_break))
                .next()
        };
        assert_eq!(marked(&found[0]), Some((1..3, false)));
        assert_eq!(marked(&found[1]), Some((0..2, true)));
    }

    #[test]
    fn font_lock_marks_the_right_part_of_a_line_sent_in_part() {
        let mut shown = window(0, &["a needle"], at(0, 100));
        shown.lines[0].start = 100;
        shown.font_lock = vec![Highlight {
            start: at(0, 102),
            end: at(0, 108),
            face: "key".to_owned(),
        }];
        let rows = rows(&shown);
        let marked = &rows[0].marks[0];
        assert_eq!(&rows[0].text[marked.range.clone()], "needle");
    }

    #[test]
    fn font_lock_lies_under_selections_and_what_a_search_found() {
        let mut shown = window(0, &["one two"], at(0, 0));
        let stretch = |from, to, face: &str| Highlight {
            start: at(0, from),
            end: at(0, to),
            face: face.to_owned(),
        };
        shown.font_lock = vec![stretch(0, 7, "first"), stretch(4, 7, "second")];
        shown.highlights = vec![stretch(4, 7, "isearch")];
        shown.selections = vec![Selected {
            anchor: at(0, 5),
            head: at(0, 6),
            primary: true,
        }];
        let rows = rows(&shown);
        let faces: Vec<Vec<&str>> = segments(&rows[0])
            .into_iter()
            .map(|segment| segment.faces)
            .collect();
        // Each segment's faces are laid over one another in this order. The first is
        // under the cursor.
        assert_eq!(faces[1], ["first"]);
        assert_eq!(faces[2], ["first", "second", "isearch"]);
        assert_eq!(faces[3], ["first", "second", "selection", "isearch"]);
    }

    #[test]
    fn the_cursor_covers_its_character_and_nothing_at_the_end_of_a_line() {
        let shown = rows(&window(4, &["aé b", ""], at(4, 1)));
        assert_eq!(shown[0].number, 4);
        assert!(shown[0].current && !shown[1].current);
        // Two bytes of UTF-8.
        assert_eq!(shown[0].cursors, [cursor(1..3)]);
        assert!(shown[1].cursors.is_empty());
        let end = rows(&window(0, &["ab"], at(0, 2)));
        assert_eq!(end[0].cursors, [cursor(2..2)]);
        // A cursor that is not among the lines shown is drawn nowhere.
        let away = rows(&window(3, &["ab"], at(9, 0)));
        assert!(away[0].cursors.is_empty() && !away[0].current);
    }

    #[test]
    fn tabs_reach_the_next_stop_and_control_characters_are_spelled() {
        let shown = rows(&window(0, &["a\tb\u{1}\u{7f}\u{85}\u{2028}"], at(0, 2)));
        assert_eq!(shown[0].text, "a       b^A^?\u{fffd}\u{fffd}");
        // After the tab, where the `b` is shown.
        assert_eq!(shown[0].cursors, [cursor(8..9)]);
        let on_tab = rows(&window(0, &["a\tb"], at(0, 1)));
        assert_eq!(on_tab[0].cursors, [cursor(1..2)]);
        let on_control = rows(&window(0, &["\u{1}x"], at(0, 0)));
        assert_eq!(on_control[0].cursors, [cursor(0..2)]);
    }

    #[test]
    fn a_selection_covers_lines_and_their_breaks() {
        let mut window = window(1, &["one", "two", "three"], at(3, 2));
        window.selections = vec![Selected {
            // Made backwards.
            anchor: at(3, 2),
            head: at(1, 1),
            primary: true,
        }];
        let shown = rows(&window);
        let mark = |range, line_break| Mark {
            range,
            face: SELECTION.to_owned(),
            line_break,
        };
        assert_eq!(shown[0].marks, [mark(1..3, true)]);
        assert_eq!(shown[1].marks, [mark(0..3, true)]);
        assert_eq!(shown[2].marks, [mark(0..2, false)]);
    }

    #[test]
    fn a_selection_that_starts_before_the_lines_shown_still_covers_them() {
        let mut window = window(5, &["five"], at(5, 4));
        window.selections = vec![Selected {
            anchor: at(0, 3),
            head: at(5, 4),
            primary: true,
        }];
        assert_eq!(rows(&window)[0].marks[0].range, 0..4);
    }

    #[test]
    fn nothing_selected_makes_no_mark_and_other_selections_have_cursors() {
        let mut window = window(0, &["abc"], at(0, 0));
        let empty = |column, primary| Selected {
            anchor: at(0, column),
            head: at(0, column),
            primary,
        };
        window.selections = vec![empty(0, true), empty(2, false)];
        let shown = rows(&window);
        assert!(shown[0].marks.is_empty());
        let second = Cursor {
            range: 2..3,
            primary: false,
        };
        assert_eq!(shown[0].cursors, [cursor(0..1), second]);
    }

    #[test]
    fn part_of_a_long_line_is_marked_as_part_and_positions_count_from_its_start() {
        let mut window = window(0, &["x"], at(0, 101));
        window.lines = vec![Line {
            start: 100,
            text: "abc".to_owned(),
            cut: true,
            continues: false,
        }];
        window.highlights = vec![Highlight {
            start: at(0, 50),
            end: at(0, 102),
            face: "isearch".to_owned(),
        }];
        let shown = rows(&window);
        assert_eq!(shown[0].text, "…abc…");
        let b = "…a".len();
        assert_eq!(shown[0].cursors, [cursor(b..b + 1)]);
        // From the start of the part sent to the `c`.
        assert_eq!(shown[0].marks[0].range, "…".len()..b + 1);
        // A cursor in what was left out is drawn nowhere.
        window.cursor = at(0, 7);
        assert!(rows(&window)[0].cursors.is_empty());
        window.cursor = at(0, 900);
        assert!(rows(&window)[0].cursors.is_empty());
    }

    #[test]
    fn faces_are_cut_into_segments_with_the_cursor_on_top() {
        let row = Row {
            continues: false,
            blanks: Vec::new(),
            number: 0,
            text: "abcdef".to_owned(),
            marks: vec![
                Mark {
                    range: 1..5,
                    face: SELECTION.to_owned(),
                    line_break: false,
                },
                Mark {
                    range: 2..4,
                    face: "isearch".to_owned(),
                    line_break: false,
                },
            ],
            cursors: vec![cursor(3..4)],
            current: true,
        };
        let cut: Vec<_> = segments(&row)
            .into_iter()
            .map(|segment| (segment.len, segment.faces))
            .collect();
        assert_eq!(
            cut,
            [
                (1, vec![]),
                (1, vec![SELECTION]),
                (1, vec![SELECTION, "isearch"]),
                (1, vec![SELECTION, "isearch", CURSOR]),
                (1, vec![SELECTION]),
                (1, vec![]),
            ]
        );
    }

    #[test]
    fn an_empty_row_has_no_segments_and_positions_never_split_a_character() {
        let empty = rows(&window(0, &[""], at(0, 0)));
        assert!(segments(&empty[0]).is_empty());
        assert_eq!(empty[0].cursors, [cursor(0..0)]);
        // A column inside a character counts as that character.
        let inside = rows(&window(0, &["é!"], at(0, 1)));
        assert_eq!(inside[0].cursors, [cursor(0..2)]);
    }
}
