//! A text window turned into rows to draw: what each shows, which stretches are in
//! a face, and where the cursors are. Positions here are bytes of the text shown,
//! which differs from the buffer's where a character cannot be shown as it is.

use std::ops::Range;

use vyne_protocol::{Conceal, Line, Note, Position, TextWindow, Value};

/// How far apart tab stops are in a window that does not say.
const TAB_WIDTH: usize = 8;

/// Shows where part of a very long line was left out.
const MORE: char = '…';

/// What follows a line that others are folded away under: how many.
fn folded_note(lines: u64) -> String {
    match lines {
        1 => " … 1 line".to_owned(),
        _ => format!(" … {lines} lines"),
    }
}
const FOLDED_FACE: &str = "comment";

/// The face of the mark in the margin of a line that starts a fold, which a click toggles.
pub const FOLD_MARKER: &str = "fold-marker";
/// The face of selected text.
pub const SELECTION: &str = "selection";
/// The face of what is offered beside a line, which a click runs.
pub const LENS: &str = "code-lens";
/// The face of a diff's headings, which a click folds and unfolds.
pub const HEADING: &str = "diff-heading";
/// The face of a place that compiling names, which a click goes to.
pub const PLACE: &str = "compile-place";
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
    /// Where text that is no part of the buffer begins, if the row has any: a note
    /// about its line.
    pub note: Option<usize>,
    /// Where in the text a click runs a command: a note the server said can be
    /// clicked.
    pub clicks: Vec<std::ops::Range<usize>>,
    /// Where the row's characters come from in the buffer's line, none for a row of
    /// a note.
    pub origin: Option<Origin>,
}

/// Where the characters of a row come from, to turn a place in the row into one in
/// the buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// For each character of the part of the line sent: its byte in that part and
    /// in the row's text.
    places: Vec<(usize, usize)>,
    /// How many bytes of the line come before the part sent.
    start: u64,
    /// The bytes of the part sent.
    sent: usize,
    /// Where the part's text ends in the row's text.
    end: usize,
}

impl Row {
    /// Where the text a note wrote after the line's own begins in the row's text, if the row
    /// has any: what a client cuts at its edge with a mark, so that it is not taken for the end.
    pub fn trailing(&self) -> Option<usize> {
        let origin = self.origin.as_ref()?;
        (origin.end < self.text.len()).then_some(origin.end)
    }

    /// The column in the buffer's line, in bytes, of the character shown at a byte of
    /// the row's text. A place past the end of the text is the end of what was sent.
    /// None for a row of a note.
    pub fn column_at(&self, shown: usize) -> Option<u64> {
        let origin = self.origin.as_ref()?;
        if shown >= origin.end {
            return Some(origin.start + origin.sent as u64);
        }
        let after = origin.places.partition_point(|&(_, at)| at <= shown);
        let byte = after
            .checked_sub(1)
            .map_or(0, |index| origin.places[index].0);
        Some(origin.start + byte as u64)
    }
}

/// The text of a row of its own below a line, and the stretches of it that have a face of their
/// own: a stretch is written `\u{1}face\u{2}words`, and the words go on to the next one or
/// the end. Other control characters are blanks.
fn spans_of(written: &str) -> (String, Vec<(Range<usize>, String)>) {
    let blanked = |text: &str| -> String {
        text.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut rest = written;
    while !rest.is_empty() {
        let (plain, after) = rest.split_once('\u{1}').unwrap_or((rest, ""));
        text.push_str(&blanked(plain));
        let Some((face, tail)) = after.split_once('\u{2}') else {
            break;
        };
        let words = tail.find('\u{1}').map_or(tail, |end| &tail[..end]);
        let start = text.len();
        text.push_str(&blanked(words));
        spans.push((start..text.len(), face.to_owned()));
        rest = &tail[words.len()..];
    }
    (text, spans)
}

/// The faces whose background goes on across the window where they cover a line.
const LINE_FACES: [&str; 4] = [
    "diff-added",
    "diff-removed",
    "diff-heading",
    "markdown-live-code-block",
];

/// Whether a face is the fill of a card: rows of such faces next to each other are one card,
/// which a client with room draws as a box of its own.
pub fn is_card(face: &str) -> bool {
    face.starts_with("vc-card")
}

impl Row {
    /// The face to have behind all of the row, past its text too, if it has one.
    pub fn filled(&self) -> Option<&str> {
        let whole = |mark: &&Mark| {
            mark.range.start == 0
                && mark.range.end >= self.text.len()
                && (LINE_FACES.contains(&mark.face.as_str()) || is_card(&mark.face))
        };
        let found = self.marks.iter().rev().find(whole);
        found.map(|mark| mark.face.as_str())
    }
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
    /// Whether the mark of folded lines follows the text, and how long it is.
    folded: bool,
    folded_len: usize,
    /// The columns of blanks a further row of a wrapped line starts with.
    lead: usize,
    /// The stretches of `text` written within the line that are no part of it, in
    /// order, each with its face.
    within: Vec<(Range<usize>, String)>,
    /// What is drawn in place of stretches of the line, where it has a face of its own.
    drawn: Vec<(Range<usize>, String)>,
}

impl Shown {
    /// A line with its tab stops `tab` columns apart, and the notes written within
    /// it, those of a column in the order given, and what is drawn in place of
    /// stretches of it, by where they start.
    fn new(line: &Line, goes_on: bool, tab: usize, notes: &[&Note], conceals: &[&Conceal]) -> Self {
        let mut text = String::new();
        // What came before a further row is on the rows above, not left out.
        if line.start > 0 && !line.continues {
            text.push(MORE);
        }
        let mut places = Vec::new();
        let mut blanks = Vec::new();
        // A further row of a wrapped line starts under its line's indentation.
        let lead = if line.continues {
            line.indent as usize
        } else {
            0
        };
        text.extend(std::iter::repeat_n(' ', lead));
        let mut column = lead;
        let mut within = Vec::new();
        let mut notes: Vec<(u64, &str, &str)> = notes
            .iter()
            .filter_map(|note| {
                let at = note.within.as_ref()?;
                // One before this part of the line, or after it, is of another row.
                let byte = at.column.checked_sub(line.start)?;
                let after = u64::from(!goes_on && !line.cut);
                let here = byte < line.text.len() as u64 + after;
                here.then_some((byte, at.text.as_str(), note.face.as_str()))
            })
            .collect();
        notes.sort_by_key(|&(byte, ..)| byte);
        let mut notes = notes.into_iter().peekable();
        let write = |said: &str, face: &str, text: &mut String| {
            let start = text.len();
            text.extend(said.chars().map(|c| if c.is_control() { ' ' } else { c }));
            (start..text.len(), face.to_owned())
        };
        let mut drawn = Vec::new();
        let mut hidden = conceals.iter().peekable();
        // The stretch being left out, where what is drawn instead begins and ends in
        // `text`, and whether no character of it has been left out yet.
        let mut inside: Option<(&Conceal, usize, usize, bool)> = None;
        // Draws what takes the place of a stretch, if its start is in this part.
        let put = |one: &Conceal, text: &mut String, drawn: &mut Vec<(Range<usize>, String)>| {
            let start = text.len();
            if one.start >= line.start {
                text.extend(
                    one.text
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c }),
                );
            }
            if let Some(face) = one.face.as_ref().filter(|_| start < text.len()) {
                drawn.push((start..text.len(), face.clone()));
            }
        };
        for (byte, c) in line.text.char_indices() {
            while let Some((_, said, face)) = notes.next_if(|&(at, ..)| at <= byte as u64) {
                within.push(write(said, face, &mut text));
            }
            let column_in_line = line.start + byte as u64;
            if inside.is_some_and(|(one, ..)| column_in_line >= one.end) {
                inside = None;
            }
            if inside.is_none() {
                // Those before this character, and any put in where nothing was.
                while let Some(one) = hidden.next_if(|one| one.end <= column_in_line) {
                    if one.start == one.end && one.start >= line.start {
                        put(one, &mut text, &mut drawn);
                    }
                }
                if let Some(one) = hidden.next_if(|one| one.start <= column_in_line) {
                    let start = text.len();
                    put(one, &mut text, &mut drawn);
                    inside = Some((one, start, text.len(), true));
                }
            }
            if let Some((one, from, to, first)) = inside {
                // The first character of a stretch is where what is drawn begins; the
                // others, where it ends.
                places.push((byte, if first { from } else { to }));
                inside = Some((one, from, to, false));
                column += text[from..to].chars().count() * usize::from(first);
                continue;
            }
            places.push((byte, text.len()));
            if matches!(c, ' ' | '\t') {
                blanks.push((text.len(), c == '\t'));
            }
            match c {
                '\t' => {
                    let width = tab - column % tab;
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
        // A stretch put in at the end of the line.
        for one in hidden {
            if one.start == one.end && one.start >= line.start && !goes_on {
                put(one, &mut text, &mut drawn);
            }
        }
        let end = text.len();
        // What belongs after the last character: a cursor there stays before it.
        for (_, said, face) in notes {
            within.push(write(said, face, &mut text));
        }
        if line.cut {
            text.push(MORE);
        }
        let folded_len = if line.folded > 0 {
            let note = folded_note(line.folded);
            text.push_str(&note);
            note.len()
        } else {
            0
        };
        Self {
            text,
            blanks,
            places,
            sent: line.text.len(),
            end,
            start: line.start,
            goes_on,
            lead,
            folded: line.folded > 0,
            folded_len,
            within,
            drawn,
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
        // Nor what is written between it and the next.
        let mut written = self.within.iter().map(|(range, _)| range.start);
        let after = written
            .find(|&at| at >= start && at < after)
            .unwrap_or(after);
        // At the end of a folded line, it is on the space before the mark.
        let end = if self.text[start..after].starts_with(' ') || (self.folded && start == self.end)
        {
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
        // A stretch from before a further row begins covers the blanks it starts with.
        let before = self.lead > 0 && from.column < self.start;
        let start = if number == from.line && !before {
            self.at(from.column)
        } else {
            0
        };
        let end = if number == to.line {
            let end = self.at(to.column);
            // A stretch that ends where something is written ends before that.
            let before = self.within.iter().rev();
            before.fold(end, |end, (range, _)| match range.end == end {
                true => range.start,
                false => end,
            })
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

/// The lines sent of a window, each with the number of the line it is of.
pub(crate) fn numbered(window: &TextWindow) -> impl Iterator<Item = (u64, &Line)> {
    // The number the next line has if it is not a further row, and what is folded
    // away before it.
    let (mut next, mut folded) = (window.first_line, 0);
    window.lines.iter().enumerate().map(move |(index, line)| {
        // Further rows of a line have its number.
        let number = match index > 0 && line.continues {
            true => next - 1,
            false => next + folded,
        };
        (next, folded) = (number + 1, line.folded);
        (number, line)
    })
}

/// The rows of a text window, in order.
pub fn rows(window: &TextWindow) -> Vec<Row> {
    let tab = match window.settings.get("tab-width") {
        Some(&Value::Integer(apart)) => usize::try_from(apart.clamp(1, 16)).unwrap_or(TAB_WIDTH),
        _ => TAB_WIDTH,
    };
    let rows = numbered(window)
        .enumerate()
        .map(|(index, (number, line))| {
            let goes_on = window.lines.get(index + 1);
            let goes_on = goes_on.is_some_and(|line| line.continues);
            // A diff's heading says with its arrow that lines are folded under it: the
            // mark of folds would stop its background short.
            // The faces of a text the editor wrote come as font lock does.
            let mut faces = window.font_lock.iter();
            let heading = faces.any(|one| one.start.line == number && one.face == HEADING);
            let turned = heading && line.folded > 0 && line.text.starts_with('▾');
            let unmarked = turned.then(|| Line {
                text: line.text.replacen('▾', "▸", 1),
                folded: 0,
                ..line.clone()
            });
            let from = window.notes.partition_point(|note| note.line < number);
            let notes = window.notes[from..].iter();
            let notes: Vec<&Note> = notes.take_while(|note| note.line == number).collect();
            let from = window.conceals.partition_point(|one| one.line < number);
            let conceals = window.conceals[from..].iter();
            let conceals: Vec<&Conceal> = conceals.take_while(|one| one.line == number).collect();
            let shown = Shown::new(
                unmarked.as_ref().unwrap_or(line),
                goes_on,
                tab,
                &notes,
                &conceals,
            );
            let selected = window.selections.iter().filter_map(|selection| {
                let (anchor, head) = (selection.anchor, selection.head);
                let (from, to) = (anchor.min(head), anchor.max(head));
                shown.mark(number, from, to, SELECTION)
            });
            // The current match of a search is on the fill of a selection, the most marked colour a
            // theme has, so that it stands out from the others in every theme.
            let highlighted = window.highlights.iter().flat_map(|highlight| {
                let fill = (highlight.face == "isearch").then_some("selection");
                let faces = [highlight.face.as_str()].into_iter().chain(fill);
                faces
                    .filter_map(|face| shown.mark(number, highlight.start, highlight.end, face))
                    .collect::<Vec<_>>()
            });
            // Beneath the selections and what a search found.
            let locked = window
                .font_lock
                .iter()
                .filter_map(|locked| shown.mark(number, locked.start, locked.end, &locked.face));
            let folded = shown.folded.then(|| Mark {
                range: shown.text.len() - shown.folded_len..shown.text.len(),
                face: FOLDED_FACE.to_owned(),
                line_break: false,
            });
            let marks = folded.into_iter().chain(locked).chain(selected);
            // Over the rest, so that it keeps its own face.
            let written = shown
                .within
                .iter()
                .chain(&shown.drawn)
                .map(|(range, face)| Mark {
                    range: range.clone(),
                    face: face.clone(),
                    line_break: false,
                });
            let marks: Vec<Mark> = marks.chain(highlighted).chain(written).collect();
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
            let origin = Origin {
                places: shown.places,
                start: shown.start,
                sent: shown.sent,
                end: shown.end,
            };
            Row {
                number,
                continues: line.continues,
                origin: Some(origin),
                text: shown.text,
                blanks: shown.blanks,
                marks,
                cursors,
                current,
                note: None,
                clicks: Vec::new(),
            }
        })
        .collect();
    noted(rows, window)
}

/// How many spaces a row's text starts with, or none for a row with nothing after
/// them, which has no guides drawn through it.
pub fn indentation(row: &Row) -> Option<usize> {
    let own = &row.text[..row.note.unwrap_or(row.text.len())];
    let indent = own.len() - own.trim_start_matches(' ').len();
    (indent < own.len()).then_some(indent)
}

/// Of the guides `apart` columns apart, the one beside the block that holds the
/// cursor's `line`, or that the line opens or closes: its column, and the first to
/// last of the rows it stands out in. Only the rows given are looked at.
pub fn active_guide(rows: &[Row], line: u64, apart: usize) -> Option<(usize, Range<usize>)> {
    if apart == 0 {
        return None;
    }
    // Blank rows and further rows of a line are inside whatever block surrounds them.
    let lines: Vec<(usize, u64, usize)> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| !row.continues)
        .filter_map(|(index, row)| Some((index, row.number, indentation(row)?)))
        .collect();
    let from = lines.partition_point(|&(_, number, _)| number < line);
    let after = lines.partition_point(|&(_, number, _)| number <= line);
    let own = (from < after).then(|| lines[from].2);
    let previous = lines[..from].last().map(|&(.., indent)| indent);
    let next = lines.get(after).map(|&(.., indent)| indent);
    // The column of a block deeper than the cursor's line, which it opens or closes.
    let deeper = |indent: usize, other: Option<usize>| {
        let column = indent.div_ceil(apart) * apart;
        other.is_some_and(|other| column < other).then_some(column)
    };
    let around = |indent: usize| indent.checked_sub(1).map(|last| last / apart * apart);
    let (column, start) = match own {
        Some(indent) => {
            if let Some(column) = deeper(indent, next) {
                (column, after)
            } else if let Some(column) = deeper(indent, previous) {
                (column, from.checked_sub(1)?)
            } else {
                (around(indent)?, from)
            }
        }
        None => {
            let indent = previous.into_iter().chain(next).min()?;
            let start = match next {
                Some(next) if next >= indent && next > 0 => after,
                _ => from.checked_sub(1)?,
            };
            (around(indent)?, start)
        }
    };
    let inside = |&&(.., indent): &&(usize, u64, usize)| indent > column;
    let above = lines[..start].iter().rev().take_while(inside).last();
    let below = lines.get(start..)?.iter().take_while(inside).last()?;
    let first = above.map_or(lines[start].0, |&(index, ..)| index);
    Some((column, first..below.0 + 1))
}

/// Rows with the window's notes written among them, as far as the window is high.
fn noted(rows: Vec<Row>, window: &TextWindow) -> Vec<Row> {
    if window.notes.is_empty() {
        return rows;
    }
    // A server that says nothing of the height sends only what there is room for.
    let most = match window.rows {
        0 => usize::MAX,
        high => high as usize + usize::from(window.offset > 0),
    };
    let mut all = Vec::with_capacity(rows.len() + window.notes.len());
    let mut rows = rows.into_iter().peekable();
    // Where the rows of the line being read begin, which what is above it goes before.
    let mut first = 0;
    while let Some(mut row) = rows.next() {
        let number = row.number;
        if rows.peek().is_some_and(|next| next.number == number) {
            all.push(row);
            continue;
        }
        let from = window.notes.partition_point(|note| note.line < number);
        let notes = window.notes[from..].iter();
        let notes = notes.take_while(|note| note.line == number);
        // Those written within the line are there already.
        let notes = notes.filter(|note| note.within.is_none());
        let mark = |range, face: &str| Mark {
            range,
            face: face.to_owned(),
            line_break: false,
        };
        let mut below = Vec::new();
        let mut above = Vec::new();
        for note in notes {
            let text: String = note
                .text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            if note.above {
                // A row of its own before the line, in line with the line's code.
                let own = all
                    .get(first)
                    .map_or(row.text.as_str(), |own| own.text.as_str());
                let indent = own.len() - own.trim_start_matches(' ').len();
                let words = indent..indent + text.len();
                above.push(Row {
                    number,
                    continues: true,
                    blanks: Vec::new(),
                    marks: vec![mark(words.clone(), &note.face)],
                    cursors: Vec::new(),
                    current: false,
                    origin: None,
                    note: Some(indent),
                    clicks: if note.clickable {
                        vec![words]
                    } else {
                        Vec::new()
                    },
                    text: format!("{}{text}", " ".repeat(indent)),
                });
            } else if note.below {
                let (text, spans) = spans_of(&note.text);
                let mut marks = vec![mark(0..text.len(), &note.face)];
                marks.extend(spans.into_iter().map(|(range, face)| mark(range, &face)));
                below.push(Row {
                    number,
                    continues: true,
                    blanks: Vec::new(),
                    marks,
                    cursors: Vec::new(),
                    current: false,
                    origin: None,
                    note: Some(0),
                    clicks: Vec::new(),
                    text,
                });
            } else {
                row.note.get_or_insert(row.text.len());
                row.text.push_str("  ");
                let start = row.text.len();
                row.text.push_str(&text);
                row.marks.push(mark(start..row.text.len(), &note.face));
                if note.clickable {
                    row.clicks.push(start..row.text.len());
                }
            }
        }
        all.splice(first..first, above);
        all.push(row);
        all.extend(below);
        first = all.len();
    }
    // What was put above lines may push the cursor's row out: the top gives way.
    if let Some(at) = all.iter().position(|row| row.current) {
        all.drain(..(at + 1).saturating_sub(most));
    }
    all.truncate(most);
    all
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
    use vyne_protocol::{Highlight, Selected, Within};

    use super::*;

    #[test]
    fn a_row_below_a_line_may_have_stretches_of_faces_of_their_own() {
        let (text, spans) = spans_of("  \u{1}number\u{2}7be0d11 \u{1}muted\u{2}ada\u{3}!");
        assert_eq!(text, "  7be0d11 ada !");
        assert_eq!(
            spans,
            [(2..10, "number".to_owned()), (10..15, "muted".to_owned())]
        );
        assert_eq!(spans_of("plain").0, "plain");
    }

    #[test]
    fn the_guide_of_the_cursors_block_stands_out() {
        let text = [
            "fn a() {",     // 0
            "    if b {",   // 1
            "        c();", // 2
            "",             // 3
            "        d();", // 4
            "    }",        // 5
            "    e();",     // 6
            "}",            // 7
            "fn f() {}",    // 8
        ];
        let guide = |line| {
            let rows = rows(&window(0, &text, at(line, 0)));
            active_guide(&rows, line, 4)
        };
        // The line that opens a block, those inside it, and the one that closes it.
        for line in [1, 2, 3, 4, 5] {
            assert_eq!(guide(line), Some((4, 2..5)), "{line}");
        }
        for line in [0, 6, 7] {
            assert_eq!(guide(line), Some((0, 1..7)), "{line}");
        }
        // Nothing around the line, and nothing it opens.
        assert_eq!(guide(8), None);
        assert_eq!(active_guide(&[], 0, 4), None);
        assert_eq!(active_guide(&rows(&window(0, &text, at(2, 0))), 2, 0), None);
    }

    #[test]
    fn a_row_is_filled_by_a_face_of_lines_over_all_of_it() {
        let filled = |marks: &[(Range<usize>, &str)]| {
            let mut window = window(0, &["abc"], at(0, 0));
            window.highlights = marks
                .iter()
                .map(|(range, face)| Highlight {
                    start: at(0, range.start as u64),
                    end: at(0, range.end as u64),
                    face: (*face).to_owned(),
                })
                .collect();
            rows(&window)[0].filled().map(str::to_owned)
        };
        // Over the whole row, whatever else is in it.
        let found = filled(&[(0..3, "diff-added"), (1..2, "string")]);
        assert_eq!(found.as_deref(), Some("diff-added"));
        // Not over a part, and not another face over all of it.
        assert_eq!(filled(&[(1..3, "diff-added")]), None);
        assert_eq!(filled(&[(0..3, SELECTION)]), None);
    }

    #[test]
    fn the_arrow_of_a_diffs_heading_turns_while_it_is_folded() {
        let shown = |folded, face: &str| {
            let mut window = window(0, &["▾ a"], at(0, 0));
            window.lines[0].folded = folded;
            window.font_lock = vec![Highlight {
                start: at(0, 0),
                end: at(0, 5),
                face: face.to_owned(),
            }];
            rows(&window)[0].text.clone()
        };
        assert_eq!(shown(2, HEADING), "▸ a");
        assert_eq!(shown(0, HEADING), "▾ a");
        assert_eq!(shown(2, "string"), "▾ a … 2 lines");
    }

    fn conceal(line: u64, start: u64, end: u64, text: &str, face: Option<&str>) -> Conceal {
        Conceal {
            line,
            start,
            end,
            text: text.to_owned(),
            face: face.map(str::to_owned),
        }
    }

    #[test]
    fn what_is_drawn_in_place_of_text_leaves_places_in_it_at_its_ends() {
        // The cursor is on the first line, so the second is drawn without its marks.
        let mut shown = window(0, &["x", "a **b** c"], at(0, 0));
        shown.conceals = vec![conceal(1, 2, 4, "", None), conceal(1, 5, 7, "", None)];
        let rows = rows(&shown);
        assert_eq!(rows[1].text, "a b c");
        // A click on a character is on it; one past `b` is on the space after the mark.
        assert_eq!(rows[1].column_at(2), Some(4));
        assert_eq!(rows[1].column_at(3), Some(7));
        assert_eq!(rows[1].column_at(0), Some(0));
        // A stretch that starts and ends within marks is cut to the text between.
        shown.highlights = vec![Highlight {
            start: at(1, 3),
            end: at(1, 6),
            face: "search".to_owned(),
        }];
        let rows = super::rows(&shown);
        let found = rows[1].marks.iter().find(|mark| mark.face == "search");
        assert_eq!(found.map(|mark| mark.range.clone()), Some(2..3));
        // One wholly within a mark is nothing, and nothing panics.
        shown.highlights[0].start = at(1, 2);
        shown.highlights[0].end = at(1, 4);
        let rows = super::rows(&shown);
        assert!(rows[1].marks.iter().all(|mark| mark.face != "search"));
    }

    #[test]
    fn text_in_place_of_a_mark_has_its_face_and_is_where_a_click_on_it_goes_to_the_mark() {
        let mut shown = window(0, &["x", "- a"], at(0, 0));
        shown.conceals = vec![conceal(1, 0, 1, "•", Some("markdown-live-bullet"))];
        let rows = rows(&shown);
        assert_eq!(rows[1].text, "• a");
        let bullet = rows[1]
            .marks
            .iter()
            .find(|mark| mark.face == "markdown-live-bullet");
        assert_eq!(bullet.map(|mark| mark.range.clone()), Some(0..3));
        assert_eq!(rows[1].column_at(0), Some(0));
        assert_eq!(rows[1].column_at(1), Some(0));
        assert_eq!(rows[1].column_at(3), Some(1));
    }

    #[test]
    fn a_stretch_left_out_across_the_rows_of_a_wrapped_line_is_left_out_of_each() {
        let mut shown = window(0, &["a **", "b** c"], at(5, 0));
        shown.lines[1].start = 4;
        shown.lines[1].continues = true;
        shown.line_count = 6;
        shown.conceals = vec![conceal(0, 3, 6, "", None)];
        let rows = rows(&shown);
        assert_eq!(rows[0].text, "a *");
        assert_eq!(rows[1].text, "* c");
        assert_eq!(rows[1].column_at(0), Some(6));
    }

    fn line(text: &str) -> Line {
        Line {
            start: 0,
            text: text.to_owned(),
            cut: false,
            continues: false,
            folded: 0,
            indent: 0,
        }
    }

    fn at(line: u64, column: u64) -> Position {
        Position { line, column }
    }

    fn window(first_line: u64, lines: &[&str], cursor: Position) -> TextWindow {
        TextWindow {
            surface: None,
            terminal: None,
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
            selected: 0,
            focused: true,
            offset: 0,
            highlights: Vec::new(),
            font_lock: Vec::new(),
            signs: Vec::new(),
            changes: Vec::new(),
            notes: Vec::new(),
            conceals: Vec::new(),
            popup: None,
            settings: Default::default(),
            modes: Vec::new(),
            status: Vec::new(),
            tabs: Vec::new(),
            tab_status: Vec::new(),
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
            folded: 0,
            indent: 0,
        };
        // The tab is shown as seven spaces, and is one blank.
        assert_eq!(
            Shown::new(&line, false, TAB_WIDTH, &[], &[]).blanks,
            [(1, true), (9, false)]
        );
    }

    #[test]
    fn notes_follow_their_lines_as_far_as_the_window_is_high() {
        let mut shown = window(0, &["a", "b", "c"], at(1, 0));
        shown.rows = 4;
        let note = |line, text: &str, below| Note {
            line,
            text: text.to_owned(),
            face: "diagnostic-error".to_owned(),
            below,
            above: false,
            clickable: false,
            within: None,
        };
        shown.notes = vec![
            note(0, "ends", false),
            note(1, "under", true),
            note(1, "more", true),
        ];
        let found = rows(&shown);
        let texts: Vec<&str> = found.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["a  ends", "b", "under", "more"]);
        assert_eq!(found[0].note, Some(1));
        assert_eq!(found[0].marks[0].range, 3..7);
        assert!(found[2].continues && found[2].cursors.is_empty());
        assert_eq!(found[2].number, 1);
    }

    #[test]
    fn a_note_that_can_be_clicked_says_where() {
        let mut shown = window(0, &["ab"], at(0, 0));
        shown.notes = vec![Note {
            line: 0,
            text: "run".to_owned(),
            face: "ui-muted".to_owned(),
            below: false,
            above: false,
            clickable: true,
            within: None,
        }];
        let clicks = &rows(&shown)[0].clicks;
        assert!(clicks.len() == 1 && clicks[0] == (4..7));
    }

    #[test]
    fn a_note_above_a_line_is_a_row_before_it_in_line_with_its_code() {
        let mut shown = window(0, &["a", "    b"], at(1, 4));
        shown.rows = 4;
        shown.notes = vec![Note {
            line: 1,
            text: "Run | Debug".to_owned(),
            face: "code-lens".to_owned(),
            below: false,
            above: true,
            clickable: true,
            within: None,
        }];
        let found = rows(&shown);
        let texts: Vec<&str> = found.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["a", "    Run | Debug", "    b"]);
        assert!(found[1].continues && found[1].origin.is_none());
        assert!(found[1].clicks.len() == 1 && found[1].clicks[0] == (4..15));
        assert_eq!(found[1].marks[0].range, 4..15);
        // The cursor's row is kept in a window too low for all of them.
        shown.rows = 2;
        let found = rows(&shown);
        let texts: Vec<&str> = found.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["    Run | Debug", "    b"]);
        assert!(found[1].current);
    }

    #[test]
    fn a_note_within_a_line_moves_what_comes_after_it() {
        let mut shown = window(0, &["let a = b;"], at(0, 5));
        let note = |column, text: &str| Note {
            line: 0,
            text: format!("end {text}"),
            face: "inlay-hint".to_owned(),
            below: false,
            above: false,
            clickable: false,
            within: Some(Within {
                column,
                text: text.to_owned(),
            }),
        };
        shown.notes = vec![note(5, ": u8"), note(10, " //")];
        let found = rows(&shown);
        assert_eq!(found[0].text, "let a: u8 = b; //");
        // The cursor is on the character it is at, after what is written before it.
        assert_eq!(found[0].cursors, [cursor(9..10)]);
        let written = |mark: &Mark| mark.range.clone();
        let hints: Vec<_> = found[0].marks.iter().map(written).collect();
        assert_eq!(hints, [5..9, 14..17]);
        // At the end it stays before what follows the line.
        shown.cursor = at(0, 10);
        assert_eq!(rows(&shown)[0].cursors, [cursor(14..14)]);
        // The character before covers itself alone.
        shown.cursor = at(0, 4);
        assert_eq!(rows(&shown)[0].cursors, [cursor(4..5)]);
    }

    #[test]
    fn a_further_row_starts_under_the_indent_it_was_told() {
        let mut shown = window(0, &["    one two", "three"], at(0, 0));
        shown.lines[1].continues = true;
        shown.lines[1].indent = 4;
        shown.lines[1].start = 8;
        let found = rows(&shown);
        assert_eq!(found[1].text, "    three");
        // A click on the blanks is the row's first character; the text is where it was.
        assert_eq!(found[1].column_at(0), Some(8));
        assert_eq!(found[1].column_at(4), Some(8));
        assert_eq!(found[1].column_at(6), Some(10));
    }

    #[test]
    fn a_folded_line_is_marked_and_what_follows_has_its_own_number() {
        let mut shown = window(2, &["fn f() {", "}", "g"], at(2, 8));
        shown.lines[0].folded = 5;
        let found = rows(&shown);
        let numbers: Vec<_> = found.iter().map(|row| row.number).collect();
        assert_eq!(numbers, [2, 8, 9]);
        assert_eq!(found[0].text, "fn f() { … 5 lines");
        assert_eq!(found[0].cursors, [cursor(8..9)]);
        assert!(found[1].cursors.is_empty());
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
        // The current match of a search has a selection's fill over its own face.
        assert_eq!(faces[2], ["first", "second", "isearch", "selection"]);
        assert_eq!(
            faces[3],
            ["first", "second", "selection", "isearch", "selection"]
        );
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
            folded: 0,
            indent: 0,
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
            note: None,
            clicks: Vec::new(),
            origin: None,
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

    #[test]
    fn a_place_in_a_row_is_a_column_of_the_buffers_line() {
        let shown = window(0, &["\tab日c"], Position { line: 0, column: 0 });
        let row = &rows(&shown)[0];
        // The tab is eight columns of spaces; the wide character is three bytes.
        assert_eq!(row.column_at(0), Some(0));
        assert_eq!(row.column_at(7), Some(0));
        assert_eq!(row.column_at(8), Some(1));
        assert_eq!(row.column_at(10), Some(3));
        assert_eq!(row.column_at(11), Some(3));
        assert_eq!(row.column_at(13), Some(6));
        // Past the text is the end of the line.
        assert_eq!(row.column_at(99), Some(7));
    }
}
