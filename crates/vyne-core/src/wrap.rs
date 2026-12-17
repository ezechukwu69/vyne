//! Where a line too long for its window goes on to another row. See
//! `docs/decisions/0017-wrapping.md`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;

use crate::text::Text;

/// Whether long lines go on to further rows.
pub const WRAP_SETTING: &str = "wrap";

/// Whether the rows after a wrapped line's first start at its indentation.
pub const WRAP_KEEPS_INDENT_SETTING: &str = "wrap-keeps-indent";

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
    parted(line, columns.max(1), tab, 0, 1, |_, _, cells| cells)
}

/// [`breaks`] of a line parts of which are drawn larger than the others, in rows of
/// so many columns of the base size.
pub fn breaks_spanned(line: &str, columns: usize, tab: usize, spans: &[Span]) -> Vec<usize> {
    breaks_indented(line, columns, tab, spans, 0)
}

/// [`breaks_spanned`] with every row after the first starting `lead` columns in, where
/// clients draw blanks.
pub fn breaks_indented(
    line: &str,
    columns: usize,
    tab: usize,
    spans: &[Span],
    lead: usize,
) -> Vec<usize> {
    if spans.is_empty() {
        return parted(line, columns.max(1), tab, lead, 1, |_, _, cells| cells);
    }
    let budget = columns.max(1).saturating_mul(100);
    parted(line, budget, tab, lead, 100, |at, first, cells| {
        advance(spans, at, first, cells)
    })
}

/// How many columns the rows after a line's first start in, to keep its indentation: its
/// blanks, then a comment leader (`comment` is the buffer's `comment-string`) and a list
/// marker with the blanks after them. At most half of `columns`; none if the line is
/// nothing but that.
pub fn prefix(line: &str, tab: usize, comment: &str, columns: usize) -> usize {
    let mut rest = line.trim_start_matches([' ', '\t']);
    let leader = comment.trim();
    if !leader.is_empty() {
        if let Some(after) = rest.strip_prefix(leader) {
            rest = after.trim_start_matches(' ');
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let marker = match rest.as_bytes() {
        [b'-' | b'*' | b'+', b' ', ..] => 1,
        _ if (1..=9).contains(&digits)
            && matches!(rest.as_bytes().get(digits), Some(b'.' | b')'))
            && rest.as_bytes().get(digits + 1) == Some(&b' ') =>
        {
            digits + 1
        }
        _ => 0,
    };
    rest = rest[marker..].trim_start_matches(' ');
    if rest.is_empty() {
        return 0;
    }
    let kept = columns_with(&line[..line.len() - rest.len()], tab);
    kept.min(columns / 2)
}

/// [`breaks`] by what each cluster costs of a row's budget, told its byte, its first
/// character and the columns it counts as, which is what tab stops go by.
fn parted(
    line: &str,
    budget: usize,
    tab: usize,
    lead: usize,
    unit: usize,
    cost: impl Fn(usize, char, usize) -> usize,
) -> Vec<usize> {
    let mut found = Vec::new();
    // Of the row: where it begins, its columns and what they cost.
    let (mut start, mut column, mut used) = (0, 0, 0);
    // The byte after the row's last blank, and the columns and cost there.
    let mut after_blank: Option<(usize, usize, usize)> = None;
    for (at, cluster) in line.grapheme_indices(true) {
        let first = cluster.chars().next().expect("a cluster has a character");
        let blank = matches!(first, ' ' | '\t');
        let over = |column, used| used + cost(at, first, width(first, column, tab)) > budget;
        let hangs = first == ' ' && used <= budget;
        if over(column, used) && !hangs && at > start {
            if let Some((byte, before, cost)) =
                after_blank.take().filter(|&(byte, ..)| byte > start)
            {
                start = byte;
                column = column - before + lead;
                used = used - cost + lead * unit;
                found.push(start);
            }
            // The word alone may be wider than a row.
            if over(column, used) && at > start {
                start = at;
                (column, used) = (lead, lead * unit);
                found.push(start);
            }
        }
        let cells = width(first, column, tab);
        column += cells;
        used += cost(at, first, cells);
        if blank {
            after_blank = Some((at + cluster.len(), column, used));
        }
    }
    found
}

/// A face's family with how its text is weighted and slanted: what one table of
/// widths is of.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct FaceFont {
    pub family: String,
    pub bold: bool,
    pub weight: Option<u16>,
    pub italic: bool,
}

/// How wide a client draws the characters of a font other than the editor's.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Widths {
    /// For space to `~`, in hundredths of a base cell at the base size; 0 for one
    /// not measured.
    pub advances: Vec<u16>,
    /// The widest measured of the family, taken for what is not measured, so that a
    /// row is parted early and does not run over.
    pub widest: u16,
}

/// A part of a line drawn at a size other than the base one, or in another family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// In bytes of the line.
    pub bytes: Range<usize>,
    /// The size, in hundredths of the base one.
    pub scale: u16,
    /// How wide its characters are, if its family is not the editor's.
    pub widths: Option<Arc<Widths>>,
    /// For a stretch drawn as other text (see [`Conceal`](crate::markdown_live::Conceal)):
    /// how many columns that takes, all of them counted at its first byte.
    pub shown: Option<usize>,
}

/// The parts of lines drawn larger, by line number: in order and apart. A line not
/// named is all of the base size.
pub type Spans = BTreeMap<usize, Vec<Span>>;

/// How wide a cluster is in hundredths of a base cell: its first character, at a byte
/// of the line, counting as so many columns.
// shortcut: characters are measured one by one, so kerning and ligatures of a
// proportional family are not counted, and any not in ASCII counts as the widest.
pub fn advance(spans: &[Span], at: usize, first: char, cells: usize) -> usize {
    let after = spans.partition_point(|span| span.bytes.end <= at);
    let Some(span) = spans.get(after).filter(|span| span.bytes.start <= at) else {
        return cells * 100;
    };
    let scale = usize::from(span.scale);
    if let Some(columns) = span.shown {
        return if span.bytes.start == at {
            columns * scale
        } else {
            0
        };
    }
    let Some(widths) = &span.widths else {
        return cells * scale;
    };
    let measured = (first as usize).checked_sub(32);
    let measured = measured.and_then(|index| widths.advances.get(index));
    match measured.filter(|&&width| width > 0) {
        Some(&width) => usize::from(width) * scale / 100,
        None => (cells * scale).max(usize::from(widths.widest) * scale / 100),
    }
}

/// Spans of a line in order and apart, with stretches drawn as other text carved out of
/// them: each takes the size of the span it starts in.
pub fn concealed(spans: Vec<Span>, hidden: &[Span]) -> Vec<Span> {
    let sized: Vec<Span> = hidden
        .iter()
        .map(|one| {
            let within = |span: &&Span| {
                span.bytes.start <= one.bytes.start && one.bytes.start < span.bytes.end
            };
            let scale = spans.iter().find(within).map_or(100, |span| span.scale);
            Span {
                scale,
                ..one.clone()
            }
        })
        .collect();
    let mut found: Vec<Span> = Vec::new();
    for span in spans {
        let mut from = span.bytes.start;
        for one in hidden
            .iter()
            .filter(|one| one.bytes.start < span.bytes.end && one.bytes.end > span.bytes.start)
        {
            if one.bytes.start > from {
                found.push(Span {
                    bytes: from..one.bytes.start,
                    ..span.clone()
                });
            }
            from = from.max(one.bytes.end);
        }
        if from < span.bytes.end || span.bytes.is_empty() {
            found.push(Span {
                bytes: from..span.bytes.end,
                ..span
            });
        }
    }
    found.extend(sized);
    found.sort_by_key(|span| (span.bytes.start, span.bytes.end));
    found
}

/// How tall a line is, in hundredths of a base line: see
/// [`line_weight`](crate::line_weight).
pub fn weight_of(spans: &Spans, line: usize) -> u16 {
    let found = spans.get(&line).into_iter().flatten();
    crate::line_weight(found.map(|span| Some(span.scale)))
}

/// How far along its line an offset is, in hundredths of a base cell, each character
/// counting as one column of the size it is drawn at.
pub fn along(text: &Text, spans: &[Span], at: usize) -> usize {
    let start = text.line_range(text.line_of(at)).start;
    let held = text.slice(start..at.max(start)).unwrap_or_default();
    let held = held.to_string();
    let clusters = held.grapheme_indices(true);
    clusters.fold(0, |x, (byte, cluster)| {
        let first = cluster.chars().next().expect("a cluster has a character");
        x + advance(spans, byte, first, 1)
    })
}

/// The last offset of a line no further along it than `x`, as [`along`] measures.
pub fn at_along(text: &Text, spans: &[Span], line: usize, x: usize) -> usize {
    let range = text.line_range(line);
    let held = text.slice(range.clone()).unwrap_or_default().to_string();
    let mut gone = 0;
    for (byte, cluster) in held.grapheme_indices(true) {
        let first = cluster.chars().next().expect("a cluster has a character");
        gone += advance(spans, byte, first, 1);
        if gone > x {
            return range.start + byte;
        }
    }
    range.end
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
    /// What is drawn larger, for a window of a client that draws scaled faces.
    // shortcut: a line not worked out is taken to be all of the base size, which only
    // movements of many windows' height at once reach.
    pub spans: Option<&'a Spans>,
    /// For wrapped rows that keep the indentation of their line: the buffer's
    /// `comment-string`.
    pub keep: Option<&'a str>,
}

impl Rows<'_> {
    /// How many columns the rows of a line after its first start in.
    fn lead_of(&self, text: &str) -> usize {
        let Some(comment) = self.keep.filter(|_| self.columns < usize::MAX) else {
            return 0;
        };
        prefix(text, self.tab, comment, self.columns)
    }

    /// How many columns the rows of a line after its first start in.
    pub fn lead(&self, line: usize) -> usize {
        let range = self.text.line_range(line);
        if range.len() > WRAPPED_BYTES {
            return 0;
        }
        let text = self.text.slice(range).expect("a line of the text");
        self.lead_of(&text)
    }

    /// Where each row of a line begins.
    pub fn of(&self, line: usize) -> Vec<usize> {
        let range = self.text.line_range(line);
        let mut rows = vec![range.start];
        if range.len() <= WRAPPED_BYTES && self.columns < usize::MAX {
            let text = self.text.slice(range.clone()).expect("a line of the text");
            let spans = self.spans.and_then(|spans| spans.get(&line));
            let spans = spans.map_or(&[][..], Vec::as_slice);
            let lead = self.lead_of(&text);
            let found = breaks_indented(&text, self.columns, self.tab, spans, lead);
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

    fn rows_of(line: &str, columns: usize) -> Vec<&str> {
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
        assert_eq!(rows_of("", 4), [""]);
        assert_eq!(rows_of("abcd", 4), ["abcd"]);
        assert_eq!(rows_of("one two three", 8), ["one two ", "three"]);
        assert_eq!(rows_of("abcd efgh", 4), ["abcd ", "efgh"]);
        assert_eq!(rows_of("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows_of("a bcdefg", 4), ["a ", "bcde", "fg"]);
        assert_eq!(rows_of("日本語", 4), ["日本", "語"]);
        assert_eq!(
            rows_of("e\u{301}e\u{301}e\u{301}", 2),
            ["e\u{301}e\u{301}", "e\u{301}"]
        );
        assert_eq!(rows_of("ab\tc", 8), ["ab\t", "c"]);
        // Narrower than a character still gets on.
        assert_eq!(rows_of("日本", 1), ["日", "本"]);
    }

    #[test]
    fn text_drawn_as_other_text_takes_the_room_it_is_drawn_in() {
        let conceal = |bytes, shown| Span {
            bytes,
            scale: 100,
            widths: None,
            shown: Some(shown),
        };
        let line = "aa **bb** cc dd";
        assert_eq!(breaks(line, 8, 8), [3, 10]);
        // With the marks hidden, "aa bb cc " fits and only "dd" goes on.
        let hidden = [conceal(3..5, 0), conceal(7..9, 0)];
        assert_eq!(breaks_spanned(line, 8, 8, &hidden), [13]);
    }

    #[test]
    fn larger_text_takes_more_of_a_row() {
        let spans = [Span {
            bytes: 0..4,
            scale: 200,
            widths: None,
            shown: None,
        }];
        // "ab c" counts two columns a character, so the word goes to the next row.
        assert_eq!(breaks_spanned("ab cdefghij", 10, 8, &spans), [3]);
        assert_eq!(breaks_spanned("ab cd", 10, 8, &spans), Vec::<usize>::new());
        assert_eq!(breaks_spanned("abcdefgh", 4, 8, &spans), [2, 4]);
        assert_eq!(
            breaks_spanned("one two three", 8, 8, &[]),
            breaks("one two three", 8, 8)
        );
        let text = Text::from("abcdef\nabcdef");
        assert_eq!(along(&text, &spans, 3), 600);
        assert_eq!(along(&text, &[], 10), 300);
        assert_eq!(at_along(&text, &[], 1, 300), 10);
        assert_eq!(at_along(&text, &spans, 0, 300), 1);
        assert_eq!(at_along(&text, &spans, 0, 9000), 6);
    }

    #[test]
    fn a_family_goes_by_its_measured_widths() {
        // "i" half a cell, "m" a cell and a half; nothing else measured.
        let mut advances = vec![0; 95];
        advances['i' as usize - 32] = 50;
        advances['m' as usize - 32] = 150;
        let widths = Arc::new(Widths {
            advances,
            widest: 150,
        });
        let spans = [Span {
            bytes: 0..8,
            scale: 200,
            widths: Some(widths),
            shown: None,
        }];
        assert_eq!(advance(&spans, 0, 'i', 1), 100);
        assert_eq!(advance(&spans, 0, 'm', 1), 300);
        assert_eq!(advance(&spans, 0, 'x', 1), 300);
        assert_eq!(advance(&spans, 0, '日', 2), 400);
        assert_eq!(advance(&spans, 8, 'm', 1), 100);
        assert_eq!(breaks_spanned("iiiiiiii", 4, 8, &spans), [4]);
        assert_eq!(breaks_spanned("mmmm", 6, 8, &spans), [2]);
    }

    #[test]
    fn rows_after_the_first_keep_the_indentation_and_the_marker() {
        assert_eq!(prefix("    code", 8, "// ", 40), 4);
        assert_eq!(prefix("  - item", 8, "// ", 40), 4);
        assert_eq!(prefix("12. item", 8, "// ", 40), 4);
        assert_eq!(prefix("  // - item", 8, "// ", 40), 7);
        assert_eq!(prefix("*bold*", 8, "", 40), 0);
        assert_eq!(prefix("    ", 8, "", 40), 0);
        assert_eq!(prefix("- ", 8, "", 40), 0);
        // Half the width at most.
        assert_eq!(prefix("            deep", 8, "", 10), 5);
        let line = "  - one two three four";
        let kept = breaks_indented(line, 10, 8, &[], 4);
        let mut starts = vec![0];
        starts.extend(&kept);
        let rows: Vec<&str> = starts
            .iter()
            .zip(kept.iter().copied().chain([line.len()]))
            .map(|(&from, to)| &line[from..to])
            .collect();
        assert_eq!(rows, ["  - one ", "two ", "three ", "four"]);
        // The rows after the first have room for six columns past the four.
        assert!(rows[1..].iter().all(|row| 4 + row.len() <= 11));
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
            spans: None,
            keep: None,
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
            spans: None,
            keep: None,
        };
        assert_eq!(rows.of(0), [0, 3, 6]);
        assert_eq!(rows.start(5), 3);
        assert_eq!(rows.back(11, 2), 6);
        assert_eq!(rows.back(11, 99), 0);
        assert_eq!(rows.forward(1, 3), (9, 3));
        assert_eq!(rows.forward(1, 99), (10, 4));
    }
}
