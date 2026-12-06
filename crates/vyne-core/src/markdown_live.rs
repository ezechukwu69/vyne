//! Markdown drawn as it reads while it is edited: what of its marks to hide or draw as
//! other text, worked out from both of its trees by the kinds of their nodes, once for
//! each version of a text. See `docs/decisions/0033-markdown-live.md` and, for tables
//! and `[[links]]`, `docs/decisions/0034-markdown-notes.md`.

use std::ops::Range;

use vyne_syntax::Part;

use crate::notes::{self, scan_links};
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
const TABLE_HEADER_FACE: &str = "markdown-live-table-header";
/// The face whose background fills the whole of a row.
pub const CODE_BLOCK_FACE: &str = "markdown-live-code-block";
const LINK_FACE: &str = "link";
/// The face of a `[[link]]` to no note.
pub const LINK_MISSING_FACE: &str = "markdown-live-link-missing";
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
    /// The table whose columns and borders it draws, by its number, if it is part of
    /// one: those are drawn again as the cells being edited change.
    pub table: Option<usize>,
}

/// A row above or below a table, drawn as its border.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Border {
    /// The line it goes beside.
    pub line: usize,
    pub above: bool,
    pub text: String,
}

/// What Markdown's structure says to draw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    /// In order of where they start, and apart.
    pub conceals: Vec<Conceal>,
    /// Faces over stretches, in the order they are drawn, by where they start.
    pub faces: Vec<(Range<usize>, &'static str)>,
    /// Stretches shown as written when a cursor is in any of them: fenced code.
    groups: Vec<Range<usize>>,
    tables: Vec<Table>,
    /// Where each `[[link]]` is, whole, and the note it names.
    links: Vec<(Range<usize>, String)>,
    tab: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Right,
    Center,
}

/// A node of a table row: the places it holds, in bytes of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TableRow {
    start: usize,
    end: usize,
    header: bool,
    delimiter: bool,
    pipes: Vec<Range<usize>>,
    cells: Vec<Range<usize>>,
}

/// A table drawn again: its number, its conceals and the widths of its columns.
type Again = (usize, Vec<Conceal>, Vec<usize>);

/// A table as it was read, to draw its columns again as its cells are edited.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Table {
    /// Without the line break that ends it.
    range: Range<usize>,
    delimiter: Range<usize>,
    rows: Vec<TableRow>,
    aligns: Vec<Align>,
    /// The widths of its columns as drawn with no cursor in it.
    widths: Vec<usize>,
    /// The text from `base`, which the rows' places are in.
    base: usize,
    held: String,
}

impl Table {
    fn get(&self, range: &Range<usize>) -> &str {
        &self.held[range.start - self.base..range.end - self.base]
    }

    /// The text of a cell as it is drawn, without the blanks about it.
    fn own(&self, range: &Range<usize>) -> Range<usize> {
        let held = self.get(range);
        let start = range.start + (held.len() - held.trim_start().len());
        let end = range.start + held.trim_end().len();
        (start.min(end))..end
    }

    /// The rows above and below, for columns of these widths.
    fn borders(&self, widths: &[usize], first: usize, last: usize) -> [Border; 2] {
        let line = |left: &str, mid: &str, right: &str| {
            let columns: Vec<String> = widths.iter().map(|width| "─".repeat(width + 2)).collect();
            format!("{left}{}{right}", columns.join(mid))
        };
        [
            Border {
                line: first,
                above: true,
                text: line("┌", "┬", "┐"),
            },
            Border {
                line: last,
                above: false,
                text: line("└", "┴", "┘"),
            },
        ]
    }

    /// The conceals that pad the cells to the columns and draw the pipes and the
    /// delimiter row, and the columns' widths. Rows holding a revealed place are
    /// measured as written, with their cells' own marks, which `inline` has the others'
    /// of, in order of their places.
    fn lay_out(
        &self,
        number: usize,
        inline: &[Conceal],
        revealed: &[Range<usize>],
        tab: usize,
    ) -> (Vec<Conceal>, Vec<usize>) {
        let shown = |at: usize| {
            revealed
                .iter()
                .any(|reach| reach.start <= at && at <= reach.end)
        };
        let drawn = |range: &Range<usize>| -> usize {
            let mut said = String::new();
            let mut at = range.start;
            let from = inline.partition_point(|one| one.range.end <= range.start);
            let marks = inline[from..]
                .iter()
                .take_while(|one| one.range.start < range.end)
                .filter(|one| one.table.is_none() && !shown(one.range.start));
            for one in marks {
                if one.range.start < at || one.range.end > range.end {
                    continue;
                }
                said.push_str(self.get(&(at..one.range.start)));
                said.push_str(&one.text);
                at = one.range.end;
            }
            said.push_str(self.get(&(at..range.end)));
            columns_with(&said, tab)
        };
        let mut widths: Vec<usize> = Vec::new();
        for row in self.rows.iter().filter(|row| !row.delimiter) {
            for (index, cell) in row.cells.iter().enumerate() {
                let width = drawn(&self.own(cell));
                match widths.get_mut(index) {
                    Some(most) => *most = (*most).max(width),
                    None => widths.push(width),
                }
            }
        }
        let mut fresh: Vec<Conceal> = Vec::new();
        let mut put = |range: Range<usize>, text: String, face: Option<&'static str>| {
            fresh.push(Conceal {
                range,
                text,
                face,
                table: Some(number),
            });
        };
        for row in &self.rows {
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
                    put(from..to, "─".repeat(width + 2), Some(TABLE_FACE));
                    continue;
                }
                let content = self.own(cell);
                let pad = width.saturating_sub(drawn(&content));
                let (left, right) = match self.aligns.get(index) {
                    Some(Align::Right) => (pad, 0),
                    Some(Align::Center) => (pad / 2, pad - pad / 2),
                    _ => (0, pad),
                };
                let (blank, space) = (" ".repeat(1 + left), " ".repeat(right + 1));
                match (from < content.start, before) {
                    (true, _) => put(from..content.start, blank, None),
                    (false, Some(at)) => around[at].1 = blank,
                    _ => {}
                }
                match (content.end < to, after) {
                    (true, _) => put(content.end..to, space, None),
                    (false, Some(at)) => around[at].0 = space,
                    _ => {}
                }
            }
            for (index, pipe) in row.pipes.iter().enumerate() {
                let (before, after) = &around[index];
                let text = format!("{before}{}{after}", edge(index));
                put(pipe.clone(), text, Some(TABLE_FACE));
            }
        }
        // A line break is never within what is drawn in its place.
        fresh.retain(|one| one.range.start < one.range.end && !self.get(&one.range).contains('\n'));
        (fresh, widths)
    }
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
        let mut live = Self {
            tab,
            ..Self::default()
        };
        let mut code: Vec<Range<usize>> = Vec::new();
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
                (false, "fenced_code_block") => {
                    code.push(range.clone());
                    live.fence(text, &source, range);
                }
                (false, "indented_code_block") => code.push(range),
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
        live.wiki_links(&source, &code);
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
            table: None,
        });
    }

    /// Every `[[link]]` outside code drawn as the words it shows.
    fn wiki_links(&mut self, source: &str, code: &[Range<usize>]) {
        if !source.contains("[[") {
            return;
        }
        let mut start = 0;
        for line in source.split('\n') {
            let range = start..start + line.len();
            start = range.end + 1;
            if !line.contains("[[") || code.iter().any(|block| block.contains(&range.start)) {
                continue;
            }
            for found in scan_links(line) {
                let whole = range.start + found.range.start..range.start + found.range.end;
                self.links.push((whole.clone(), found.target.clone()));
                self.put(whole, &found.drawn(), Some(LINK_FACE));
            }
        }
    }

    /// Whether a conceal is a `[[link]]` to a note that an index does not have.
    pub fn is_missing_link(&self, conceal: &Conceal, index: &notes::Index) -> bool {
        let at = self
            .links
            .binary_search_by_key(&conceal.range.start, |(range, _)| range.start);
        let Some((range, target)) = at.ok().map(|at| &self.links[at]) else {
            return false;
        };
        *range == conceal.range && !target.is_empty() && index.resolve(target).is_none()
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

    /// Reads each table, pads its cells to its columns and draws its pipes.
    fn tables(&mut self, source: &str, parts: &[Part], tab: usize) {
        let found: Vec<usize> = (0..parts.len())
            .filter(|&at| !parts[at].inline && parts[at].kind == "pipe_table")
            .collect();
        // Those so far are the cells' inline marks, which the widths are after.
        self.conceals
            .sort_by_key(|one| (one.range.start, one.range.end));
        let mut fresh: Vec<Conceal> = Vec::new();
        for at in found {
            let whole = parts[at].range.clone();
            let mut rows: Vec<TableRow> = Vec::new();
            for part in &parts[at + 1..] {
                if part.inline || part.range.start >= whole.end {
                    break;
                }
                match part.kind.as_str() {
                    "pipe_table_header" | "pipe_table_row" | "pipe_table_delimiter_row" => {
                        rows.push(TableRow {
                            start: part.range.start,
                            end: part.range.end,
                            header: part.kind == "pipe_table_header",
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
            // A row's end is its line's, without the line break.
            for row in &mut rows {
                row.end = trimmed(source, row.start..row.end).end;
            }
            let Some(delimiter) = rows.iter().find(|row| row.delimiter) else {
                continue;
            };
            let delimiter = delimiter.start..delimiter.end;
            let range = trimmed(source, whole.clone());
            let mut table = Table {
                range,
                delimiter,
                aligns: Vec::new(),
                widths: Vec::new(),
                base: whole.start,
                held: source[whole.clone()].to_owned(),
                rows,
            };
            table.aligns = aligns_of(&table);
            let number = self.tables.len();
            let (chrome, widths) = table.lay_out(number, &self.conceals, &[], tab);
            table.widths = widths;
            // The cells' text only: a border drawn in bold would stand out of line.
            for row in table.rows.iter().filter(|row| row.header) {
                for cell in &row.cells {
                    let held = &source[cell.clone()];
                    let start = cell.start + (held.len() - held.trim_start().len());
                    let text = start..cell.start + held.trim_end().len();
                    if start < text.end {
                        self.faces.push((text, TABLE_HEADER_FACE));
                    }
                }
            }
            fresh.extend(chrome);
            self.tables.push(table);
        }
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
        self.links.sort_by_key(|(range, _)| range.start);
    }

    /// Where selections are, grown to the lines and the groups they touch, apart and in
    /// order: a fenced block, and a table whose delimiter row is touched, whole. Those
    /// of the tables that a place is within but not all of are drawn again, with the
    /// places' rows as written, by their numbers, with their conceals and the widths of
    /// their columns.
    fn reach(
        &self,
        text: &Text,
        selections: impl IntoIterator<Item = (usize, usize)>,
        span: &Range<usize>,
    ) -> (Vec<Range<usize>>, Vec<Again>) {
        let mut shown: Vec<Range<usize>> = Vec::new();
        for (from, to) in selections {
            let (from, to) = (from.min(to), from.max(to));
            let mut reach =
                text.line_range(text.line_of(from)).start..text.line_range(text.line_of(to)).end;
            let raw = self
                .tables
                .iter()
                .filter(|table| {
                    table.delimiter.start <= reach.end && table.delimiter.end >= reach.start
                })
                .map(|table| &table.range);
            let near = self
                .groups
                .iter()
                .chain(raw)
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
        let mut again = Vec::new();
        for (number, table) in self.tables.iter().enumerate() {
            let touching: Vec<Range<usize>> = apart
                .iter()
                .filter(|reach| reach.start <= table.range.end && reach.end >= table.range.start)
                .cloned()
                .collect();
            let whole = touching
                .iter()
                .any(|reach| reach.start <= table.range.start && reach.end >= table.range.end);
            if !touching.is_empty() && !whole {
                let (chrome, widths) = table.lay_out(number, &self.conceals, &touching, self.tab);
                again.push((number, chrome, widths));
            }
        }
        (apart, again)
    }

    /// The conceals in lines of a text, as a window with these selections draws them:
    /// not those of a line a selection touches, nor of a whole fenced block it touches,
    /// nor of a table whose delimiter row it touches. A table a selection is in is
    /// still drawn, its columns as wide as its cells are as written. The selections are
    /// by where they start and end.
    pub fn visible(
        &self,
        text: &Text,
        selections: impl IntoIterator<Item = (usize, usize)>,
        lines: Range<usize>,
    ) -> Vec<Conceal> {
        if self.conceals.is_empty() || lines.is_empty() || text.line_count() == 0 {
            return Vec::new();
        }
        let last = (lines.end - 1).min(text.line_count() - 1);
        let span = text.line_range(lines.start.min(last)).start..text.line_range(last).end;
        let (apart, again) = self.reach(text, selections, &span);
        let from = self
            .conceals
            .partition_point(|one| one.range.end < span.start);
        let mut found: Vec<Conceal> = self.conceals[from..]
            .iter()
            .take_while(|one| one.range.start <= span.end)
            .filter(|one| {
                let at = apart.partition_point(|reach| reach.end < one.range.start);
                let hidden = apart
                    .get(at)
                    .is_some_and(|reach| reach.start <= one.range.end);
                let drawn_again = one
                    .table
                    .is_some_and(|table| again.iter().any(|(number, ..)| *number == table));
                !hidden && !drawn_again
            })
            .cloned()
            .collect();
        for (_, chrome, _) in again {
            let within =
                |one: &&Conceal| one.range.end >= span.start && one.range.start <= span.end;
            found.extend(chrome.iter().filter(within).cloned());
        }
        found.sort_by_key(|one| (one.range.start, one.range.end));
        found
    }

    /// The rows to draw above and below the tables with a line among these, as these
    /// selections leave them: none for a table shown as written.
    pub fn borders(
        &self,
        text: &Text,
        selections: impl IntoIterator<Item = (usize, usize)>,
        lines: Range<usize>,
    ) -> Vec<Border> {
        if self.tables.is_empty() || lines.is_empty() || text.line_count() == 0 {
            return Vec::new();
        }
        let last = (lines.end - 1).min(text.line_count() - 1);
        let span = text.line_range(lines.start.min(last)).start..text.line_range(last).end;
        let (apart, again) = self.reach(text, selections, &span);
        let mut found = Vec::new();
        for (number, table) in self.tables.iter().enumerate() {
            let whole = apart
                .iter()
                .any(|reach| reach.start <= table.range.start && reach.end >= table.range.end);
            if whole || table.range.end < span.start || table.range.start > span.end {
                continue;
            }
            let widths = match again.iter().find(|(at, ..)| *at == number) {
                Some((_, _, widths)) => widths,
                None => &table.widths,
            };
            let (first, end) = (
                text.line_of(table.range.start),
                text.line_of(table.range.end),
            );
            found.extend(table.borders(widths, first, end));
        }
        found
    }
}

/// What the colons of a table's delimiter row say of each column.
fn aligns_of(table: &Table) -> Vec<Align> {
    let delimiter = table.rows.iter().find(|row| row.delimiter);
    let cells = delimiter
        .map(|row| row.cells.as_slice())
        .unwrap_or_default();
    cells
        .iter()
        .map(|cell| {
            let held = table.get(cell).trim();
            match (held.starts_with(':'), held.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            }
        })
        .collect()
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

    /// What a text reads as with these conceals applied, one row to a line.
    fn shown(source: &str, at: usize) -> String {
        let (text, found) = live(source);
        let seen = found.visible(&text, [(at, at)], 0..text.line_count());
        apply(source, seen.iter())
    }

    #[test]
    fn a_line_with_a_cursor_and_a_whole_block_are_shown_as_written() {
        let source = "# a\n\n- b\n\n```\ncode\n```\n";
        let (text, found) = live(source);
        let all = found.conceals.len();
        let on = |at: usize| found.visible(&text, [(at, at)], 0..text.line_count());
        // On the heading, its marks show and the others stay hidden.
        assert!(on(1).iter().all(|one| one.range.start > 3));
        assert_eq!(on(1).len() + 1, all);
        // In the block, it is the code only, which has no conceals: the rest stays.
        assert_eq!(on(source.find("code").unwrap()).len(), all);
    }

    #[test]
    fn a_table_stays_drawn_while_a_cell_is_edited_and_is_raw_only_on_its_delimiter_row() {
        let source = "x\n\n| a | **b** |\n|---|---|\n| 1 | 2 |\n";
        let drawn = "x\n\n│ a │ b │\n├───┼───┤\n│ 1 │ 2 │\n";
        assert_eq!(shown(source, 0), drawn);
        // The cell being edited shows its marks, and the borders and columns fit them.
        let editing = shown(source, source.find("**").unwrap());
        assert_eq!(
            editing,
            "x\n\n│ a │ **b** │\n├───┼───────┤\n│ 1 │ 2     │\n"
        );
        let on_delimiter = shown(source, source.find("---").unwrap() + 1);
        assert_eq!(on_delimiter, source);
        let on_last = shown(source, source.find("| 1").unwrap() + 2);
        assert_eq!(on_last, "x\n\n│ a │ b │\n├───┼───┤\n│ 1 │ 2 │\n");
        // A selection reaching the delimiter row shows it as written.
        let (text, found) = live(source);
        assert!(
            found
                .visible(&text, [(3, source.len() - 2)], 2..5)
                .is_empty()
        );
    }

    #[test]
    fn colons_align_cells_and_the_header_is_in_its_face() {
        let source = "| left | right | mid |\n|:--|--:|:-:|\n| a | b | c |\n";
        assert_eq!(
            drawn(source),
            "│ left │ right │ mid │\n├──────┼───────┼─────┤\n│ a    │     b │  c  │\n"
        );
        let (_, found) = live(source);
        assert!(found.faces.contains(&(2..6, TABLE_HEADER_FACE)));
        assert!(found.faces.contains(&(9..14, TABLE_HEADER_FACE)));
    }

    #[test]
    fn a_table_is_boxed_by_rows_above_and_below_that_follow_the_cell_being_edited() {
        let source = "x\n\n| a | b |\n|---|---|\n| cc | d |\n";
        let (text, found) = live(source);
        let borders = |at: usize| found.borders(&text, [(at, at)], 0..text.line_count());
        let want = |top: &str, bottom: &str| {
            vec![
                Border {
                    line: 2,
                    above: true,
                    text: top.to_owned(),
                },
                Border {
                    line: 4,
                    above: false,
                    text: bottom.to_owned(),
                },
            ]
        };
        assert_eq!(borders(0), want("┌────┬───┐", "└────┴───┘"));
        let raw = source.find("---").unwrap();
        assert!(borders(raw).is_empty());
        let (text, found) = live("| a | **b** |\n|---|---|\n| 1 | 2 |\n");
        let editing = found.borders(&text, [(8, 8)], 0..3);
        assert_eq!(editing[0].text, "┌───┬───────┐");
    }

    #[test]
    fn wiki_links_are_drawn_as_the_words_they_show_but_not_in_code() {
        assert_eq!(drawn("a [[Note]] b\n"), "a Note b\n");
        assert_eq!(
            drawn("[[Note|alias]] [[Note#Part]]\n"),
            "alias Note › Part\n"
        );
        assert_eq!(
            drawn("`[[Note]]`\n\n```\n[[Note]]\n```\n\n    [[Note]]\n"),
            "[[Note]]\n\n```\n[[Note]]\n```\n\n    [[Note]]\n"
        );
        let (_, found) = live("[[Note]]\n");
        assert_eq!(found.conceals[0].face, Some("link"));
        // In a table cell, its drawn width counts.
        assert_eq!(
            drawn("| [[A\\|bb]] |\n|---|\n| x |\n"),
            "│ bb │\n├────┤\n│ x  │\n"
        );
    }
}
