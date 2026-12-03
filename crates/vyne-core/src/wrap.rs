//! Where a line too long for its window goes on to another row. See
//! `docs/decisions/0017-wrapping.md`.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::text::Text;

/// Whether long lines go on to further rows.
pub const WRAP_SETTING: &str = "wrap";

/// Lines of more bytes than this take one row, as working out where to part them
/// would be felt in every key.
pub const WRAPPED_BYTES: usize = 100_000;

/// How many columns apart tab stops are in a buffer.
pub const TAB_WIDTH_SETTING: &str = "tab-width";

/// How far apart they are where nothing says.
pub const TAB_WIDTH: usize = 8;

/// How many columns a character takes, starting at a column of its row: a tab to the
/// next stop and a control character two, as clients show them.
///
/// shortcut: East Asian wide characters and emoji are known by their blocks; use a
/// Unicode width table if rows are seen to be cut.
fn width(first: char, column: usize, tab: usize) -> usize {
    match first {
        '\t' => tab - column % tab,
        '\0'..='\u{1f}' | '\u{7f}' => 2,
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{ffe0}'..='\u{ffe6}'
        | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

/// How many columns a short piece of text takes from the start of a row.
// shortcut: tabs count as eight apart, which only lays out what is not a buffer's
// own text; pass the buffer's tab width where that is.
pub fn columns(text: &str) -> usize {
    columns_with(text, TAB_WIDTH)
}

/// The same, with tab stops so many columns apart.
pub(crate) fn columns_with(text: &str, tab: usize) -> usize {
    text.graphemes(true).fold(0, |column, cluster| {
        let first = cluster.chars().next().expect("a cluster has a character");
        column + width(first, column, tab)
    })
}

/// The bytes of a line at which each row after the first begins, in rows of so many
/// columns. A row ends after its last space or tab, or where it is full if it has
/// none. One space may hang past the end.
pub fn breaks(line: &str, columns: usize, tab: usize) -> Vec<usize> {
    let columns = columns.max(1);
    let mut found = Vec::new();
    let (mut start, mut column) = (0, 0);
    // The byte after the row's last blank, and the column there.
    let mut after_blank = None;
    for (at, cluster) in line.grapheme_indices(true) {
        let first = cluster.chars().next().expect("a cluster has a character");
        let blank = matches!(first, ' ' | '\t');
        let hangs = first == ' ' && column == columns;
        if column + width(first, column, tab) > columns && !hangs && at > start {
            if let Some((byte, before)) = after_blank.take().filter(|&(byte, _)| byte > start) {
                start = byte;
                column -= before;
                found.push(start);
            }
            // The word alone may be wider than a row.
            if column + width(first, column, tab) > columns && at > start {
                start = at;
                column = 0;
                found.push(start);
            }
        }
        column += width(first, column, tab);
        if blank {
            after_blank = Some((at + cluster.len(), column));
        }
    }
    found
}

/// Lines folded away: stretches of them, in order and apart. A stretch has a line
/// shown before it, so the first line is never in one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden(Vec<Range<usize>>);

impl Hidden {
    /// From stretches in the order they start.
    pub(crate) fn new(stretches: impl IntoIterator<Item = Range<usize>>) -> Self {
        let mut apart: Vec<Range<usize>> = Vec::new();
        for stretch in stretches {
            match apart.last_mut() {
                Some(last) if stretch.start <= last.end => last.end = last.end.max(stretch.end),
                _ => apart.push(stretch),
            }
        }
        Self(apart)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The stretch that holds a line, if it is folded away.
    pub fn holding(&self, line: usize) -> Option<Range<usize>> {
        let after = self.0.partition_point(|stretch| stretch.end <= line);
        let found = self.0.get(after).filter(|stretch| stretch.start <= line);
        found.cloned()
    }

    /// A line itself if it shows, and otherwise the one it is folded under.
    pub fn shown(&self, line: usize) -> usize {
        self.holding(line).map_or(line, |stretch| stretch.start - 1)
    }

    /// The line shown after one that shows, if there is one among `count` lines.
    pub fn next(&self, line: usize, count: usize) -> Option<usize> {
        let next = line + 1;
        let next = self.holding(next).map_or(next, |stretch| stretch.end);
        (next < count).then_some(next)
    }

    /// The line shown `by` lines after one, or the last of `count` there is.
    pub(crate) fn forward(&self, mut line: usize, by: usize, count: usize) -> usize {
        if self.is_empty() {
            return line.saturating_add(by).min(count - 1);
        }
        for _ in 0..by {
            let Some(next) = self.next(line, count) else {
                break;
            };
            line = next;
        }
        line
    }

    /// The line shown `by` lines before one, or the first.
    pub(crate) fn back(&self, mut line: usize, by: usize) -> usize {
        if self.is_empty() {
            return line.saturating_sub(by);
        }
        for _ in 0..by {
            if line == 0 {
                break;
            }
            line = self.shown(line - 1);
        }
        line
    }
}

/// The rows a text takes in a window so many columns wide. A row is known by the
/// offset in the text where it begins. A window that folds lines and wraps none is
/// as one of unbounded width.
#[derive(Clone, Copy)]
pub struct Rows<'a> {
    pub text: &'a Text,
    pub columns: usize,
    /// The lines that take no rows.
    pub hidden: &'a Hidden,
    /// How many columns apart tab stops are.
    pub tab: usize,
    /// A line's weight in hundredths, for a window drawn with scaled faces: a line of
    /// weight w takes rows of columns / w cells.
    pub weight: Option<&'a dyn Fn(usize) -> u16>,
}

impl Rows<'_> {
    /// Where each row of a line begins.
    pub fn of(&self, line: usize) -> Vec<usize> {
        let range = self.text.line_range(line);
        let mut rows = vec![range.start];
        if range.len() <= WRAPPED_BYTES && self.columns < usize::MAX {
            let text = self.text.slice(range.clone()).expect("a line of the text");
            let columns = match self.weight {
                Some(weight) => self.columns * 100 / usize::from(weight(line).max(100)),
                None => self.columns,
            };
            let found = breaks(&text, columns, self.tab);
            rows.extend(found.into_iter().map(|byte| range.start + byte));
        }
        rows
    }

    /// The rows of the line holding an offset, and which of them holds it.
    fn around(&self, at: usize) -> (usize, Vec<usize>, usize) {
        let mut line = self.text.line_of(at);
        let mut at = at;
        // One folded away counts as the end of the line it is under.
        if self.hidden.holding(line).is_some() {
            line = self.hidden.shown(line);
            at = self.text.line_range(line).end;
        }
        let rows = self.of(line);
        let index = rows.partition_point(|&row| row <= at) - 1;
        (line, rows, index)
    }

    /// The row holding an offset.
    pub fn start(&self, at: usize) -> usize {
        let (_, rows, index) = self.around(at);
        rows[index]
    }

    /// The row so many before the one holding an offset, or the first there is.
    pub fn back(&self, at: usize, mut by: usize) -> usize {
        let (mut line, mut rows, mut index) = self.around(at);
        while by > index {
            if line == 0 {
                return rows[0];
            }
            by -= index + 1;
            line = self.hidden.shown(line - 1);
            rows = self.of(line);
            index = rows.len() - 1;
        }
        rows[index - by]
    }

    /// The row so many after the one holding an offset, or the last there is, and
    /// how many rows further that is.
    pub fn forward(&self, at: usize, by: usize) -> (usize, usize) {
        let (mut line, mut rows, mut index) = self.around(at);
        let mut gone = 0;
        loop {
            let here = rows.len() - 1 - index;
            if by - gone <= here {
                return (rows[index + by - gone], by);
            }
            let Some(next) = self.hidden.next(line, self.text.line_count()) else {
                return (rows[rows.len() - 1], gone + here);
            };
            gone += here + 1;
            line = next;
            rows = self.of(line);
            index = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parted(line: &str, columns: usize) -> Vec<&str> {
        let mut starts = vec![0];
        starts.extend(breaks(line, columns, TAB_WIDTH));
        let ends = starts.iter().skip(1).copied().chain([line.len()]);
        starts
            .iter()
            .zip(ends)
            .map(|(&start, end)| &line[start..end])
            .collect()
    }

    #[test]
    fn rows_end_after_a_blank_or_where_they_are_full() {
        assert_eq!(parted("", 4), [""]);
        assert_eq!(parted("abcd", 4), ["abcd"]);
        assert_eq!(parted("one two three", 8), ["one two ", "three"]);
        assert_eq!(parted("abcd efgh", 4), ["abcd ", "efgh"]);
        assert_eq!(parted("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(parted("a bcdefg", 4), ["a ", "bcde", "fg"]);
        assert_eq!(parted("日本語", 4), ["日本", "語"]);
        assert_eq!(
            parted("e\u{301}e\u{301}e\u{301}", 2),
            ["e\u{301}e\u{301}", "e\u{301}"]
        );
        assert_eq!(parted("ab\tc", 8), ["ab\t", "c"]);
        // Narrower than a character still gets on.
        assert_eq!(parted("日本", 1), ["日", "本"]);
    }

    #[test]
    fn folded_lines_take_no_rows() {
        let text = Text::from("a\nb\nc\nd\ne");
        let hidden = Hidden::new([1..3, 4..5]);
        assert_eq!(
            [0, 1, 2, 3, 4].map(|line| hidden.shown(line)),
            [0, 0, 0, 3, 3]
        );
        assert_eq!(hidden.forward(0, 1, 5), 3);
        assert_eq!(hidden.forward(0, 9, 5), 3);
        assert_eq!(hidden.back(3, 1), 0);
        let rows = Rows {
            text: &text,
            columns: usize::MAX,
            hidden: &hidden,
            tab: TAB_WIDTH,
            weight: None,
        };
        assert_eq!(rows.forward(0, 9), (6, 1));
        assert_eq!(rows.back(6, 9), 0);
        // From within what is folded.
        assert_eq!(rows.start(4), 0);
        assert_eq!(rows.back(8, 1), 0);
    }

    #[test]
    fn rows_are_counted_across_lines() {
        let text = Text::from("abcdefgh\n\nij");
        let rows = Rows {
            text: &text,
            columns: 3,
            hidden: &Hidden::default(),
            tab: TAB_WIDTH,
            weight: None,
        };
        assert_eq!(rows.of(0), [0, 3, 6]);
        assert_eq!(rows.start(5), 3);
        assert_eq!(rows.back(11, 2), 6);
        assert_eq!(rows.back(11, 99), 0);
        assert_eq!(rows.forward(1, 3), (9, 3));
        assert_eq!(rows.forward(1, 99), (10, 4));
    }
}
