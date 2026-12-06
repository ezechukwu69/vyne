//! Markdown drawn as it reads while it is edited: what of its marks to hide or draw as
//! other text, worked out from both of its trees by the kinds of their nodes, once for
//! each version of a text. See `docs/decisions/0033-markdown-live.md`.

use std::ops::Range;

use vyne_syntax::Part;

use crate::text::Text;
use crate::wrap::columns_with;

/// The setting that turns it on or off, by buffer or mode.
pub const LIVE_SETTING: &str = "markdown-live";

/// Texts longer than this are drawn as they are written.
///
/// shortcut: a fixed limit, as the work is done over the whole text; lift it with a
/// walk of the lines on show if people meet it.
pub const LIVE_BYTES: usize = 2 << 20;

const BULLET: &str = "•";
const UNCHECKED: &str = "☐";
const CHECKED: &str = "☒";
const QUOTE: &str = "▎";

const BULLET_FACE: &str = "markdown-live-bullet";
const TASK_FACE: &str = "markdown-live-task";
const QUOTE_FACE: &str = "markdown-live-quote";
const FENCE_FACE: &str = "markdown-live-fence";
const TABLE_FACE: &str = "markdown-live-table";
/// The face whose background fills the whole of a row.
pub const CODE_BLOCK_FACE: &str = "markdown-live-code-block";
const LINK_FACE: &str = "link";
const HEADINGS: [&str; 6] = [
    "markdown-live-h1",
    "markdown-live-h2",
    "markdown-live-h3",
    "markdown-live-h4",
    "markdown-live-h5",
    "markdown-live-h6",
];

/// A stretch of a line drawn as other text, which may be none or be put in where
/// nothing was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conceal {
    /// In bytes of the text, within one line.
    pub range: Range<usize>,
    pub text: String,
    pub face: Option<&'static str>,
}

/// What Markdown's structure says to draw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    /// In order of where they start, and apart.
    pub conceals: Vec<Conceal>,
    /// Faces over stretches, in the order they are drawn, by where they start.
    pub faces: Vec<(Range<usize>, &'static str)>,
    /// Stretches shown as written when a cursor is in any of them: tables and code.
    groups: Vec<Range<usize>>,
}

/// A node of a table row: the places it holds, in bytes of the text.
struct TableRow {
    start: usize,
    end: usize,
    delimiter: bool,
    pipes: Vec<Range<usize>>,
    cells: Vec<Range<usize>>,
}

impl Live {
    /// What the parts of a Markdown text say, if it is short enough.
    pub fn of(text: &Text, parts: &[Part], tab: usize) -> Self {
        if text.len() > LIVE_BYTES {
            return Self::default();
        }
        let source = text.slice(0..text.len()).unwrap_or_default();
        // A tree not yet parsed again may part a character.
        let parts: Vec<Part> = parts
            .iter()
            .filter(|part| apt(&source, &part.range))
            .cloned()
            .collect();
        let parts = parts.as_slice();
        let mut live = Self::default();
        let mut index = 0;
        while index < parts.len() {
            let part = &parts[index];
            let range = part.range.clone();
            index += 1;
            match (part.inline, part.kind.as_str()) {
                (
                    false,
                    kind @ ("atx_h1_marker" | "atx_h2_marker" | "atx_h3_marker" | "atx_h4_marker"
                    | "atx_h5_marker" | "atx_h6_marker"),
                ) => {
                    let level = usize::from(kind.as_bytes()[5] - b'1');
                    live.heading(&source, range, level);
                }
                (false, "list_marker_minus" | "list_marker_plus" | "list_marker_star") => {
                    let task = parts.get(index).is_some_and(|next| {
                        !next.inline
                            && next.range.start == range.end
                            && next.kind.starts_with("task_list_marker")
                    });
                    // The box says it is an item, as in Obsidian.
                    match task {
                        true => live.put(range, "", None),
                        false => live.put(range.start..range.start + 1, BULLET, Some(BULLET_FACE)),
                    }
                }
                (false, "task_list_marker_unchecked") => {
                    live.put(range, UNCHECKED, Some(TASK_FACE));
                }
                (false, "task_list_marker_checked") => live.put(range, CHECKED, Some(TASK_FACE)),
                (false, "block_quote_marker") => {
                    live.put(range.start..range.start + 1, QUOTE, Some(QUOTE_FACE));
                }
                // The marks of the lines of a quote after its first.
                (false, "block_continuation") => {
                    let held = &source[range.clone()];
                    for (at, _) in held.match_indices('>') {
                        live.put(
                            range.start + at..range.start + at + 1,
                            QUOTE,
                            Some(QUOTE_FACE),
                        );
                    }
                }
                (false, "fenced_code_block") => live.fence(text, &source, range),
                (false, "pipe_table") => {
                    // Its rows are read below, and the conceals of its cells' text,
                    // which come later among the parts, are known by then.
                    live.groups.push(trimmed(&source, range));
                }
                (true, "emphasis_delimiter" | "code_span_delimiter") => live.put(range, "", None),
                (true, "emphasis") => live.faces.push((range, "markdown-live-emphasis")),
                (true, "strong_emphasis") => live.faces.push((range, "markdown-live-strong")),
                // `~~a~~` is a strikethrough within a strikethrough.
                (true, "strikethrough") => {
                    let within = live.faces.last().is_some_and(|(outer, face)| {
                        *face == "markdown-live-strike" && outer.end >= range.end
                    });
                    if !within {
                        live.faces.push((range, "markdown-live-strike"));
                    }
                }
                (true, "inline_link") => {
                    let held = parts[index..]
                        .iter()
                        .take_while(|inner| inner.inline && inner.range.end <= range.end);
                    let held: Vec<&Part> = held.collect();
                    let label = held.iter().find(|inner| inner.kind == "link_text");
                    if let Some(label) = label {
                        let label = label.range.clone();
                        live.put(range.start..label.start, "", None);
                        live.put(label.end..range.end, "", None);
                        live.faces.push((label, LINK_FACE));
                    }
                }
                _ => {}
            }
        }
        live.conceals.retain(|one| apt(&source, &one.range));
        live.tables(&source, parts, tab);
        live.settle(text);
        live
    }

    fn put(&mut self, range: Range<usize>, text: &str, face: Option<&'static str>) {
        self.conceals.push(Conceal {
            range,
            text: text.to_owned(),
            face,
        });
    }

    /// A heading's marks hidden, and its line in the face of its level.
    fn heading(&mut self, source: &str, marker: Range<usize>, level: usize) {
        let after = &source[marker.end..];
        let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
        self.put(marker.start..marker.end + spaces, "", None);
        let end = source[marker.start..]
            .find('\n')
            .map_or(source.len(), |at| marker.start + at);
        self.faces.push((marker.start..end, HEADINGS[level.min(5)]));
    }

    /// Every line of a fenced block on the code background, and its fences muted.
    fn fence(&mut self, text: &Text, source: &str, range: Range<usize>) {
        let block = trimmed(source, range.clone());
        let (first, last) = (text.line_of(block.start), text.line_of(block.end));
        for line in first..=last.min(text.line_count() - 1) {
            let own = text.line_range(line);
            let end = (own.end + 1).min(source.len());
            self.faces.push((own.start..end, CODE_BLOCK_FACE));
        }
        for line in [first, last] {
            let own = text.line_range(line.min(text.line_count() - 1));
            let row = &source[own.clone()];
            if row.trim_start().starts_with("```") || row.trim_start().starts_with("~~~") {
                self.faces.push((own, FENCE_FACE));
            }
        }
        self.groups.push(block);
    }

    /// Pads every cell of every table to its column and draws its borders.
    fn tables(&mut self, source: &str, parts: &[Part], tab: usize) {
        let tables: Vec<usize> = (0..parts.len())
            .filter(|&at| !parts[at].inline && parts[at].kind == "pipe_table")
            .collect();
        for at in tables {
            let table = parts[at].range.clone();
            let mut rows: Vec<TableRow> = Vec::new();
            for part in &parts[at + 1..] {
                if part.inline || part.range.start >= table.end {
                    break;
                }
                match part.kind.as_str() {
                    "pipe_table_header" | "pipe_table_row" | "pipe_table_delimiter_row" => {
                        rows.push(TableRow {
                            start: part.range.start,
                            end: part.range.end,
                            delimiter: part.kind == "pipe_table_delimiter_row",
                            pipes: Vec::new(),
                            cells: Vec::new(),
                        });
                    }
                    "|" => {
                        if let Some(row) = rows.last_mut() {
                            row.pipes.push(part.range.clone());
                        }
                    }
                    "pipe_table_cell" | "pipe_table_delimiter_cell" => {
                        if let Some(row) = rows.last_mut() {
                            row.cells.push(part.range.clone());
                        }
                    }
                    _ => {}
                }
            }
            self.table(source, &rows, tab);
        }
    }

    fn table(&mut self, source: &str, rows: &[TableRow], tab: usize) {
        // The text of a cell as it is drawn, without the blanks about it.
        let own = |range: &Range<usize>| -> Range<usize> {
            let held = &source[range.clone()];
            let start = range.start + (held.len() - held.trim_start().len());
            let end = range.start + held.trim_end().len();
            (start.min(end))..end
        };
        let drawn = |range: &Range<usize>, conceals: &[Conceal]| -> usize {
            let mut said = String::new();
            let mut at = range.start;
            let from = conceals.partition_point(|one| one.range.end <= range.start);
            for one in conceals[from..]
                .iter()
                .take_while(|one| one.range.start < range.end)
            {
                if one.range.start < at || one.range.end > range.end {
                    continue;
                }
                said.push_str(&source[at..one.range.start]);
                said.push_str(&one.text);
                at = one.range.end;
            }
            said.push_str(&source[at..range.end]);
            columns_with(&said, tab)
        };
        // Those so far are the cells' inline marks, which the widths are after.
        self.conceals
            .sort_by_key(|one| (one.range.start, one.range.end));
        let mut widths: Vec<usize> = Vec::new();
        for row in rows.iter().filter(|row| !row.delimiter) {
            for (index, cell) in row.cells.iter().enumerate() {
                let width = drawn(&own(cell), &self.conceals);
                match widths.get_mut(index) {
                    Some(most) => *most = (*most).max(width),
                    None => widths.push(width),
                }
            }
        }
        let mut fresh: Vec<Conceal> = Vec::new();
        for row in rows {
            let edge = |index: usize| -> &'static str {
                match (row.delimiter, index) {
                    (false, _) => "│",
                    (true, 0) => "├",
                    (true, last) if last + 1 == row.pipes.len() => "┤",
                    (true, _) => "┼",
                }
            };
            // What is drawn before and after each pipe: where a cell has no blank
            // beside its pipe, the space it is padded by goes there instead.
            let mut around: Vec<(String, String)> = vec![Default::default(); row.pipes.len()];
            for (index, cell) in row.cells.iter().enumerate() {
                let width = widths.get(index).copied().unwrap_or(0);
                // Between the pipe before it and the one after, or the row's ends.
                let before = row.pipes.iter().rposition(|pipe| pipe.end <= cell.start);
                let after = row.pipes.iter().position(|pipe| pipe.start >= cell.end);
                let from = before.map_or(row.start, |at| row.pipes[at].end);
                let to = after.map_or(row.end, |at| row.pipes[at].start);
                if row.delimiter {
                    fresh.push(Conceal {
                        range: from..to,
                        text: "─".repeat(width + 2),
                        face: Some(TABLE_FACE),
                    });
                    continue;
                }
                let content = own(cell);
                let pad = width.saturating_sub(drawn(&content, &self.conceals));
                match (from < content.start, before) {
                    (true, _) => fresh.push(Conceal {
                        range: from..content.start,
                        text: " ".to_owned(),
                        face: None,
                    }),
                    (false, Some(at)) => around[at].1.push(' '),
                    _ => {}
                }
                match (content.end < to, after) {
                    (true, _) => fresh.push(Conceal {
                        range: content.end..to,
                        text: " ".repeat(pad + 1),
                        face: None,
                    }),
                    (false, Some(at)) => around[at].0 = " ".repeat(pad + 1),
                    _ => {}
                }
            }
            for (index, pipe) in row.pipes.iter().enumerate() {
                let (before, after) = &around[index];
                fresh.push(Conceal {
                    range: pipe.clone(),
                    text: format!("{before}{}{after}", edge(index)),
                    face: Some(TABLE_FACE),
                });
            }
        }
        // A line break is never within what is drawn in its place.
        fresh.retain(|one| {
            one.range.start < one.range.end && !source[one.range.clone()].contains('\n')
        });
        self.conceals.extend(fresh);
    }

    /// Puts what was found in order and apart, and within lines.
    fn settle(&mut self, text: &Text) {
        self.conceals
            .sort_by_key(|one| (one.range.start, one.range.end));
        let mut kept: Vec<Conceal> = Vec::with_capacity(self.conceals.len());
        for one in std::mem::take(&mut self.conceals) {
            let last = one.range.end.saturating_sub(1).max(one.range.start);
            let within =
                one.range.end <= text.len() && text.line_of(one.range.start) == text.line_of(last);
            let apart = kept
                .last()
                .is_none_or(|before| before.range.end <= one.range.start);
            if within && apart {
                kept.push(one);
            }
        }
        self.conceals = kept;
        self.faces.sort_by_key(|(range, _)| range.start);
        self.faces.retain(|(range, _)| range.end <= text.len());
        self.groups.sort_by_key(|range| range.start);
    }

    /// The conceals in lines of a text, as a window with these selections draws them:
    /// not those of a line a selection touches, nor of a whole table or fenced block
    /// it touches. The selections are by where they start and end.
    pub fn visible<'a>(
        &'a self,
        text: &Text,
        selections: impl IntoIterator<Item = (usize, usize)>,
        lines: Range<usize>,
    ) -> Vec<&'a Conceal> {
        if self.conceals.is_empty() || lines.is_empty() || text.line_count() == 0 {
            return Vec::new();
        }
        let last = (lines.end - 1).min(text.line_count() - 1);
        let span = text.line_range(lines.start.min(last)).start..text.line_range(last).end;
        // Where a cursor is, grown to the lines and the groups it touches.
        let mut shown: Vec<Range<usize>> = Vec::new();
        for (from, to) in selections {
            let (from, to) = (from.min(to), from.max(to));
            let mut reach =
                text.line_range(text.line_of(from)).start..text.line_range(text.line_of(to)).end;
            let near = self
                .groups
                .iter()
                .filter(|group| group.start <= reach.end && group.end >= reach.start);
            let (low, high) = near.fold((reach.start, reach.end), |(low, high), group| {
                (low.min(group.start), high.max(group.end))
            });
            reach = low..high;
            if reach.end >= span.start && reach.start <= span.end {
                shown.push(reach);
            }
        }
        shown.sort_by_key(|range| range.start);
        let mut apart: Vec<Range<usize>> = Vec::new();
        for reach in shown {
            match apart.last_mut() {
                Some(last) if reach.start <= last.end => last.end = last.end.max(reach.end),
                _ => apart.push(reach),
            }
        }
        let from = self
            .conceals
            .partition_point(|one| one.range.end < span.start);
        self.conceals[from..]
            .iter()
            .take_while(|one| one.range.start <= span.end)
            .filter(|one| {
                let at = apart.partition_point(|reach| reach.end < one.range.start);
                !apart
                    .get(at)
                    .is_some_and(|reach| reach.start <= one.range.end)
            })
            .collect()
    }
}

/// Whether a range of the text is whole characters of it.
fn apt(source: &str, range: &Range<usize>) -> bool {
    range.start <= range.end
        && range.end <= source.len()
        && source.is_char_boundary(range.start)
        && source.is_char_boundary(range.end)
}

/// The range of a block without the line break that ends it.
fn trimmed(source: &str, range: Range<usize>) -> Range<usize> {
    let end = range.end.min(source.len());
    let held = &source[range.start.min(end)..end];
    range.start..range.start + held.trim_end_matches(['\n', '\r']).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(source: &str) -> (Text, Live) {
        let language = vyne_syntax::language("markdown").unwrap();
        let read = |byte: usize| source.as_bytes().get(byte..).unwrap_or_default();
        let tree = vyne_syntax::Tree::parse(language, read, None, || false).unwrap();
        let text = Text::from(source);
        let found = Live::of(&text, &tree.parts(), 8);
        (text, found)
    }

    /// What a text reads as with every conceal applied.
    fn drawn(source: &str) -> String {
        let (_, live) = live(source);
        apply(source, live.conceals.iter())
    }

    fn apply<'a>(source: &str, conceals: impl Iterator<Item = &'a Conceal>) -> String {
        let mut out = String::new();
        let mut at = 0;
        for one in conceals {
            out.push_str(&source[at..one.range.start]);
            out.push_str(&one.text);
            at = one.range.end;
        }
        out.push_str(&source[at..]);
        out
    }

    #[test]
    fn headings_lose_their_marks_and_take_the_face_of_their_level() {
        let (_, found) = live("## Two\n\ntext\n");
        assert_eq!(drawn("## Two\n\ntext\n"), "Two\n\ntext\n");
        assert_eq!(found.faces, vec![(0..6, "markdown-live-h2")]);
    }

    #[test]
    fn list_marks_are_bullets_and_task_boxes_are_boxes() {
        assert_eq!(drawn("- a\n* b\n+ c\n1. d\n"), "• a\n• b\n• c\n1. d\n");
        assert_eq!(drawn("- [ ] a\n- [x] b\n"), "☐ a\n☒ b\n");
    }

    #[test]
    fn emphasis_code_and_links_show_only_their_text() {
        assert_eq!(drawn("a **b** *c* `d` ~~e~~\n"), "a b c d e\n");
        assert_eq!(drawn("see [text](http://x.y) now\n"), "see text now\n");
        let (_, found) = live("[text](http://x.y)\n");
        assert_eq!(found.faces, vec![(1..5, "link")]);
        let (_, found) = live("**b** *c* ~~e~~\n");
        let faces: Vec<&str> = found.faces.iter().map(|(_, face)| *face).collect();
        assert_eq!(
            faces,
            [
                "markdown-live-strong",
                "markdown-live-emphasis",
                "markdown-live-strike"
            ]
        );
    }

    #[test]
    fn quotes_get_a_bar_and_fences_a_background() {
        assert_eq!(drawn("> q\n"), "▎ q\n");
        assert_eq!(drawn("> a\n> b\n"), "▎ a\n▎ b\n");
        let (_, found) = live("a\n\n```rs\nx\n\ny\n```\n\nb\n");
        let fills = found
            .faces
            .iter()
            .filter(|(_, face)| *face == CODE_BLOCK_FACE);
        assert_eq!(fills.count(), 5);
        assert!(found.faces.contains(&(3..8, "markdown-live-fence")));
    }

    #[test]
    fn a_table_is_padded_to_the_drawn_widths_of_its_columns() {
        let source = "| a | **bb** |\n|---|:-:|\n| ccc | d |\n";
        assert_eq!(drawn(source), "│ a   │ bb │\n├─────┼────┤\n│ ccc │ d  │\n");
    }

    #[test]
    fn a_table_without_blanks_beside_its_pipes_is_padded_too() {
        assert_eq!(
            drawn("|a|bb|\n|-|-|\n|ccc|d|\n"),
            "│ a   │ bb │\n├─────┼────┤\n│ ccc │ d  │\n"
        );
    }

    #[test]
    fn a_line_with_a_cursor_and_a_whole_table_or_block_are_shown_as_written() {
        let source = "# a\n\n- b\n\n| x | y |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```\n";
        let (text, found) = live(source);
        let all = found.conceals.len();
        let on = |at: usize| found.visible(&text, [(at, at)], 0..text.line_count());
        // On the heading, its marks show and the others stay hidden.
        assert!(on(1).iter().all(|one| one.range.start > 3));
        assert_eq!(on(1).len() + 1, all);
        // In a table, none of its conceals are left, but those elsewhere are.
        let in_table = on(source.find("| 1").unwrap() + 2);
        assert!(
            in_table
                .iter()
                .all(|one| one.range.end <= 12 || one.range.start > 56)
        );
        assert!(!in_table.is_empty());
        // A selection reaching into the table shows it whole too.
        let across = found.visible(&text, [(0, source.find("| 1").unwrap())], 0..11);
        assert!(across.is_empty());
        // In the block, it is the code only, which has no conceals: the rest stays.
        assert_eq!(on(source.find("code").unwrap()).len(), all);
    }
}
