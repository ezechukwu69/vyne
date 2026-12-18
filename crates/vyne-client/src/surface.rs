//! Where the elements of a surface go. One layout, in cells, which both renderers call
//! and paint as it says, so the GUI and the terminal agree by construction. See
//! `docs/m20-plugin-ui-plan.md` section 5.1.
//!
//! Sizes are columns and rows. Text is never wrapped unless asked and is cut at the edge
//! of its box (a renderer draws the `…`). The kinds known so far are `text`, `column`,
//! `row`, `box`, `spacer`, `separator`, `canvas` and `image`; any other is drawn as its name in
//! brackets, so a surface from a newer plugin shows what it could not be.

use vyne_protocol::{Element, ModelPage, ModelRow, Node, Value};

use crate::canvas::Canvas;
use crate::icons::Icon;

/// How many columns a text takes: a renderer says, since a terminal and a window count
/// wide characters by their own tables.
pub type Measure = fn(&str) -> usize;

/// The rows of a canvas whose attributes do not say.
const CANVAS_ROWS: u32 = 8;
/// The rows of a list or tree whose attributes do not say.
const LIST_ROWS: u32 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    /// The name of a face, or empty for `ui-text`.
    pub face: String,
    /// What the window draws in place of the text, in as much room; a terminal writes the
    /// text.
    pub icon: Option<Icon>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Border {
    Line,
    Rounded,
    None,
}

/// What a placed box holds, for a renderer to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paint {
    /// Spans written from the top left of the box, cut at its right edge.
    Text(Vec<Span>),
    /// A border round the box, with a title set in its top edge.
    Frame {
        title: String,
        border: Border,
        /// A face whose colour the border is drawn in; empty for the usual.
        face: String,
        /// A face whose background fills the box, border or none; empty for none.
        background: String,
    },
    /// A line along the width of the box, or down its height.
    Rule { across: bool },
    /// A drawing, or what is wrong with it.
    Canvas(Result<Box<Canvas>, String>),
    /// A picture from a file: its path, what to read out for it, and whether a line under
    /// it says its size and format (a picture file opened in a window). A renderer asks
    /// [`crate::image::probe`] whether it may be shown.
    Image {
        path: String,
        label: String,
        caption: bool,
        /// A percent of the picture's own size, or 0 for as large as the box lets it be.
        zoom: u32,
    },
    /// A web page: its address and what to read out for it. Only a client that declared
    /// `browser` is sent one; the window shows the page there.
    Browser {
        element: u64,
        url: String,
        label: String,
    },
    /// The rows of a list or tree: those of the [`ModelPage`] of this element, which a
    /// renderer finds in the surface and cuts with [`visible`].
    /// A button, toggle, field or choice, written out; the one with the keyboard is
    /// drawn as chosen, which a renderer knows from the surface's `focus`.
    /// The window draws it from its kind, label and value (a toggle's is `x` when it is
    /// on, a field's the text shown); a terminal writes `text`.
    Control {
        element: u64,
        text: String,
        kind: String,
        label: String,
        value: String,
        /// Where a field's caret is, as a number of characters into `value`.
        caret: usize,
        /// How many rows a field shows ('rows), 1 unless told.
        rows: usize,
        /// A field's placeholder ('placeholder), shown dimmed while it is empty, in place of
        /// its label, which is still what is read out.
        hint: String,
        /// A button's key cap ('cap), drawn before its label, or empty.
        cap: String,
        /// The face a button's border takes its colour from ('face), or empty.
        face: String,
        /// A flat button (`flat`): a row of a list of choices, drawn without a border, its
        /// `left` spans from the left edge, its `right` spans (key caps, a state) against the
        /// right edge, and the whole width highlighted while it has the keyboard.
        flat: bool,
        left: Vec<Span>,
        right: Vec<Span>,
    },
    Rows {
        element: u64,
        label: String,
        /// The names of a table's columns; empty for a list or a tree.
        columns: Vec<String>,
    },
}

/// `text` cut to `width` characters, ending in `…` where it was cut.
#[must_use]
pub fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    if width > 0 {
        out.push('…');
    }
    out
}

/// Spans that fit in `width` columns: the one that does not fit is cut and ends in `…`, and
/// nothing follows it, as a line of text too long for its box is drawn.
#[must_use]
pub fn fitted(spans: &[Span], width: usize, measure: Measure) -> Vec<Span> {
    let mut left = width;
    let mut out = Vec::new();
    for span in spans {
        let wide = measure(&span.text);
        if wide <= left {
            left -= wide;
            out.push(span.clone());
            continue;
        }
        let mut text = String::new();
        for c in span.text.chars() {
            let mut one = [0; 4];
            if measure(&text) + measure(c.encode_utf8(&mut one)) + 1 > left {
                break;
            }
            text.push(c);
        }
        if left > 0 {
            text.push('…');
        }
        out.push(Span {
            text,
            ..span.clone()
        });
        break;
    }
    out
}

/// `text` broken into lines of at most `room` columns, at the spaces between words; a word
/// longer than a line is broken where the line ends.
#[must_use]
pub fn wrapped(text: &str, room: usize, measure: Measure) -> Vec<String> {
    let room = room.max(1);
    let (mut lines, mut line) = (Vec::new(), String::new());
    for word in text.split_inclusive(' ') {
        let bare = word.trim_end_matches(' ');
        if !line.is_empty() && measure(&line) + measure(bare) > room {
            lines.push(line.trim_end().to_owned());
            line.clear();
        }
        for c in word.chars() {
            let mut one = [0; 4];
            let one = c.encode_utf8(&mut one);
            if measure(&line) + measure(one) > room {
                if one == " " {
                    continue;
                }
                lines.push(line.trim_end().to_owned());
                line.clear();
            }
            line.push_str(one);
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line.trim_end().to_owned());
    }
    lines
}

/// The widths of a table's columns in a box `width` wide: each as wide as its name and
/// the cells of the rows there, the widest shrunk, but none below its name, until all fit,
/// a gap of two between. When even the names do not fit, the columns at the right are left out,
/// so there may be fewer widths than columns.
#[must_use]
pub fn widths(columns: &[String], rows: &[ModelRow], width: usize) -> Vec<usize> {
    let names: Vec<usize> = columns
        .iter()
        .map(|name| name.chars().count().max(1))
        .collect();
    let mut widths: Vec<usize> = columns
        .iter()
        .enumerate()
        .map(|(n, name)| {
            // A row of one cell goes across the table, and is no column's.
            let cells = rows
                .iter()
                .filter(|row| row.cells.len() > 1 || columns.len() < 2)
                .filter_map(|row| row.cells.get(n));
            let widest = cells
                .map(|cell| cell.text.chars().count())
                .max()
                .unwrap_or(0);
            // Room for the mark of a sort beside the name.
            widest.max(name.chars().count() + 2).max(1)
        })
        .collect();
    let needs = |keep: usize| names[..keep].iter().sum::<usize>() + 2 * keep.saturating_sub(1);
    let mut keep = widths.len();
    while keep > 1 && needs(keep) > width {
        keep -= 1;
    }
    widths.truncate(keep);
    let gaps = 2 * widths.len().saturating_sub(1);
    let mut over = (widths.iter().sum::<usize>() + gaps).saturating_sub(width);
    // The widest give way first, the last of equals before the others, so that the long texts share
    // the loss and a short column is kept whole.
    while over > 0 {
        let wide = (0..widths.len())
            .filter(|&n| widths[n] > names[n])
            .max_by_key(|&n| (widths[n], n));
        let Some(at) = wide else { break };
        widths[at] -= 1;
        over -= 1;
    }
    // A lone column that is wider than the box is cut to it.
    if let [only] = widths.as_mut_slice() {
        *only = (*only).min(width.max(1));
    }
    widths
}

/// Whether a table names its columns, and so draws a line of the names. One whose names
/// are all empty does not.
#[must_use]
pub fn headed(columns: &[String]) -> bool {
    columns.iter().any(|name| !name.is_empty())
}

/// A row of one cell in a table of several columns: it goes across the whole table, as a
/// heading between its rows does.
#[must_use]
pub fn across(cells: usize, widths: &[usize]) -> bool {
    cells == 1 && widths.len() > 1
}

/// One line of a table: the cells cut or padded to `widths`.
#[must_use]
pub fn line(cells: &[&str], widths: &[usize]) -> String {
    if across(cells.len(), widths) {
        return cells[0].to_owned();
    }
    let parts: Vec<String> = widths
        .iter()
        .enumerate()
        .map(|(n, &width)| {
            let text = cut(cells.get(n).copied().unwrap_or(""), width);
            format!("{text:<width$}")
        })
        .collect();
    parts.join("  ")
}

/// The face of a tree row's icon: a folder's is the warm one, a file's that of its kind, by its name.
#[must_use]
pub fn icon_face(icon: &str, name: &str) -> &'static str {
    match icon {
        "▣" => crate::icons::Icon::Directory.face(),
        _ => crate::icons::Icon::of("file", name).face(),
    }
}

/// One line of a table as runs of text, each in the face of its cell: the cells cut or padded to
/// `widths`, as [`line`] has them, and a cell that names no face in that of the row (the first cell's);
/// the blanks that pad a cell are a run of their own.
#[must_use]
pub fn runs<'a>(cells: &'a [vyne_protocol::Cell], widths: &[usize]) -> Vec<(String, &'a str)> {
    let row = cells.first().map_or("", |cell| cell.face.as_str());
    if across(cells.len(), widths) {
        return vec![(cells[0].text.clone(), row)];
    }
    widths
        .iter()
        .enumerate()
        .flat_map(|(n, &width)| {
            let cell = cells.get(n);
            let face = cell.map_or("", |cell| cell.face.as_str());
            let whole = [(cell.map_or("", |cell| cell.text.as_str()), face)];
            // A cell of several spans is one run for each, cut together at the column's width.
            let spans: Vec<(&str, &str)> = match cell {
                Some(cell) if !cell.spans.is_empty() => cell
                    .spans
                    .iter()
                    .map(|(text, face)| (text.as_str(), face.as_str()))
                    .collect(),
                _ => whole.to_vec(),
            };
            let mut left = width;
            let mut pieces: Vec<(String, &str)> = Vec::new();
            for (text, face) in spans {
                // The span that does not fit ends in the ellipsis, and nothing follows it.
                let text = cut(text, left);
                left -= text.chars().count();
                pieces.push((text, if face.is_empty() { row } else { face }));
            }
            let gap = if n + 1 < widths.len() { "  " } else { "" };
            // The padding is a run of its own, in no face, so that a chip (a face with a colour
            // behind it) is as wide as its text and not as its column.
            pieces.push((format!("{:<1$}{gap}", "", left), ""));
            pieces
        })
        .collect()
}

/// The line of a table's column names, the sorted one marked with an arrow.
#[must_use]
pub fn header(columns: &[String], page: &ModelPage, widths: &[usize]) -> String {
    let named: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(n, name)| match page.sort {
            Some(sorted) if sorted as usize == n => {
                format!("{name} {}", if page.descending { '▼' } else { '▲' })
            }
            _ => name.clone(),
        })
        .collect();
    let named: Vec<&str> = named.iter().map(String::as_str).collect();
    line(&named, widths)
}

/// The face a control is drawn in: the one it names, else the one of its `variant`
/// (primary, danger or ghost) when it is a button.
fn control_face(node: &Node) -> String {
    let given = text_of(node, "face").unwrap_or_default();
    let by_variant = match text_of(node, "variant") {
        Some("primary") => "ui-button-primary",
        Some("danger") => "ui-button-danger",
        Some("ghost") => "ui-button-ghost",
        _ => "",
    };
    match (given, node.kind.as_str()) {
        ("", "button") => by_variant.to_owned(),
        _ => given.to_owned(),
    }
}

/// How many columns of text a field of this placed `width` shows: what the label and the
/// brackets of the terminal's `label: [..]` leave, or the brackets alone with a placeholder.
#[must_use]
pub fn field_columns(width: u32, label: &str, hint: &str, measure: Measure) -> usize {
    let used = if hint.is_empty() {
        measure(label) + 4
    } else {
        2
    };
    (width as usize).saturating_sub(used).max(1)
}

/// What a text field shows: its `value` laid out in `width` columns and `rows` lines, and
/// where the caret (a character index) stands in what is shown, as column and row.
///
/// A field of several rows breaks lines at `\n` and wraps those longer than `width` (at the
/// column, not at words, so the caret's place is exact), and scrolls to keep the caret's
/// line in view. A field of one row takes no line breaks and scrolls sideways to keep the
/// caret in view. The caret may stand one past the end of a line, in the last column's
/// right: a full line's end is on a line of its own.
#[must_use]
pub fn field_view(
    value: &str,
    caret: usize,
    width: usize,
    rows: usize,
    measure: Measure,
) -> (Vec<String>, (usize, usize)) {
    let (width, rows) = (width.max(1), rows.max(1));
    let chars: Vec<char> = value.chars().collect();
    let caret = caret.min(chars.len());
    let cell = |c: char| {
        let mut one = [0; 4];
        measure(c.encode_utf8(&mut one))
    };
    if rows == 1 {
        // The window starts as late as it must for the caret's cell to be in it.
        let mut start = 0;
        let mut room: usize = chars[..caret].iter().map(|c| cell(*c)).sum();
        while room >= width && start < caret {
            room -= cell(chars[start]);
            start += 1;
        }
        let (mut line, mut used) = (String::new(), 0);
        for c in &chars[start..] {
            let c = if *c == '\n' { ' ' } else { *c };
            if used + cell(c) > width {
                break;
            }
            used += cell(c);
            line.push(c);
        }
        return (vec![line], (room, 0));
    }
    // Lines as the character they start at and their text.
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut at = 0;
    for hard in value.split('\n') {
        let mut line = String::new();
        let (mut used, mut start) = (0, at);
        for c in hard.chars() {
            if used + cell(c) > width && !line.is_empty() {
                lines.push((start, std::mem::take(&mut line)));
                (used, start) = (0, at);
            }
            line.push(c);
            used += cell(c);
            at += 1;
        }
        // A full last line leaves the caret at its end no room: it gets one of its own.
        let full = used >= width && caret == at;
        lines.push((start, line));
        if full {
            lines.push((at, String::new()));
        }
        at += 1;
    }
    let row = lines
        .iter()
        .rposition(|(start, _)| *start <= caret)
        .unwrap_or(0);
    let (start, line) = &lines[row];
    let column: usize = line.chars().take(caret - start).map(cell).sum();
    let top = (row + 1).saturating_sub(rows);
    let shown = lines.into_iter().skip(top).take(rows).map(|(_, line)| line);
    (shown.collect(), (column, row - top))
}

/// What a control reads, from its kind and attributes.
fn control_text(node: &Node, measure: Measure) -> String {
    let label = text_of(node, "label").unwrap_or_default();
    match node.kind.as_str() {
        "button" if flat(node) => {
            let (left, right) = flat_sides(node);
            let join = |side: &[Span]| {
                side.iter()
                    .map(|span| span.text.as_str())
                    .collect::<String>()
            };
            if right.is_empty() {
                join(&left)
            } else {
                format!("{}  {}", join(&left), join(&right))
            }
        }
        // A key cap ('cap) is written before the label.
        "button" => match text_of(node, "cap") {
            Some(cap) => format!("[ {cap}  {label} ]"),
            None => format!("[ {label} ]"),
        },
        "link" => format!("{label} →"),
        "toggle" => {
            let mark = if node.attributes.get("checked") == Some(&Value::Bool(true)) {
                'x'
            } else {
                ' '
            };
            format!("[{mark}] {label}")
        }
        "field" => {
            let room = number(node, "width", 20).max(1) as usize;
            let value = text_of(node, "value").unwrap_or_default();
            let caret = number(node, "caret", u32::MAX) as usize;
            // The caret's place is what shows, which is the end while it is being typed at.
            let shown = field_view(value, caret, room, 1, measure).0.remove(0);
            match text_of(node, "placeholder") {
                Some(hint) if !hint.is_empty() => {
                    let shown = if shown.is_empty() {
                        cut(hint, room)
                    } else {
                        shown
                    };
                    format!("[{shown:<room$}]")
                }
                _ => format!("{label}: [{shown:<room$}]"),
            }
        }
        _ => {
            let options = match node.attributes.get("options") {
                Some(Value::List(options)) => options.as_slice(),
                _ => &[],
            };
            let at = usize::try_from(number(node, "selected", 0)).unwrap_or(0);
            let chosen = match options.get(at) {
                Some(Value::Text(text)) => text.as_str(),
                _ => "",
            };
            // A label shown above it ('hide-label) is not written again.
            if node.attributes.get("hide-label") == Some(&Value::Bool(true)) {
                format!(" ‹ {chosen} › ")
            } else {
                format!("{label}: ‹ {chosen} ›")
            }
        }
    }
}

/// The text of a progress bar `width` wide, with its percentage written out too.
fn bar(label: &str, done: Option<i64>, width: u32) -> String {
    let Some(done) = done else {
        return format!("{label} …");
    };
    let done = done.clamp(0, 100);
    let tail = format!(" {done}%");
    let prefix = if label.is_empty() {
        String::new()
    } else {
        format!("{label} ")
    };
    let room = (width as usize)
        .saturating_sub(prefix.chars().count() + tail.len())
        .max(2);
    let full = room * done as usize / 100;
    format!(
        "{prefix}{}{}{tail}",
        "█".repeat(full),
        "░".repeat(room - full)
    )
}

/// The rows of a page a box `height` rows high shows, with where the cursor is among
/// them. The cursor stays in view: the rows start at the top until it passes the
/// bottom, and then it stays on the last.
pub fn visible(page: &ModelPage, height: usize) -> (&[ModelRow], Option<usize>) {
    let height = height.max(1);
    let cursor = page
        .cursor
        .and_then(|at| usize::try_from(at).ok())
        .and_then(|at| at.checked_sub(usize::try_from(page.first).ok()?));
    let start = cursor.map_or(0, |at| (at + 1).saturating_sub(height));
    let end = (start + height).min(page.rows.len());
    let start = start.min(end);
    (
        &page.rows[start..end],
        cursor.and_then(|at| at.checked_sub(start)),
    )
}

/// How many of `rows` a surface shown at the cursor needs, in a box `columns` wide.
pub fn used_rows(root: &Node, columns: u32, rows: u32, measure: Measure) -> u32 {
    let placed = layout(root, columns, rows, measure);
    let used = placed.iter().map(|one| one.y + one.height).max();
    used.unwrap_or(0).clamp(1, rows.max(1))
}

/// A box in cells, from the top left of the surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub paint: Paint,
}

fn text_of<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    match node.attributes.get(name) {
        Some(Value::Text(text)) => Some(text),
        _ => None,
    }
}

fn number(node: &Node, name: &str, otherwise: u32) -> u32 {
    match node.attributes.get(name) {
        Some(Value::Integer(n)) => u32::try_from((*n).max(0)).unwrap_or(u32::MAX),
        _ => otherwise,
    }
}

fn wraps(node: &Node) -> bool {
    node.attributes.get("wrap") == Some(&Value::Bool(true))
}

fn nodes(node: &Node) -> impl Iterator<Item = &Node> {
    node.children.iter().filter_map(|child| match child {
        Element::Node(node) => Some(node),
        Element::Window(_) => None,
    })
}

/// The children a row or column stacks: a spacer of size 0, or a row or column with
/// nothing in it, is nothing, so it has no gap either. Scripts use them for "nothing here".
fn stacked_nodes(node: &Node) -> impl Iterator<Item = &Node> {
    nodes(node).filter(|child| match child.kind.as_str() {
        "spacer" => number(child, "size", 1) != 0,
        "row" | "column" => stacked_nodes(child).next().is_some(),
        _ => true,
    })
}

fn span_list(list: &[Value]) -> Vec<Span> {
    list.iter()
        .filter_map(|span| match span {
            Value::List(parts) => {
                let mut texts = parts.iter().map(|part| match part {
                    Value::Text(text) => Some(text.as_str()),
                    _ => None,
                });
                Some(Span {
                    text: texts.next()??.to_owned(),
                    face: texts.next().unwrap_or(Some(""))?.to_owned(),
                    // An icon not known leaves the text to be read.
                    icon: texts.next().flatten().and_then(Icon::named),
                })
            }
            _ => None,
        })
        .collect()
}

fn spans(node: &Node) -> Vec<Span> {
    if let Some(Value::List(list)) = node.attributes.get("spans") {
        return span_list(list);
    }
    vec![Span {
        text: text_of(node, "text").unwrap_or_default().to_owned(),
        face: text_of(node, "face").unwrap_or_default().to_owned(),
        icon: None,
    }]
}

/// Whether a node is a flat button: a row of a list of choices, not a bordered chip.
fn flat(node: &Node) -> bool {
    node.kind == "button" && node.attributes.get("flat") == Some(&Value::Bool(true))
}

/// Whether a box is told to `grow`: it takes its share of the width the others of its row leave,
/// as cards side by side do.
fn grows(node: &Node) -> bool {
    matches!(node.kind.as_str(), "box" | "field")
        && node.attributes.get("grow") == Some(&Value::Bool(true))
}

/// Whether an element in a column takes the height the column has left over: one told to
/// `grow`, and a split.
fn grows_tall(node: &Node) -> bool {
    node.kind == "split" || node.attributes.get("grow") == Some(&Value::Bool(true))
}

/// A flat button in a row takes the width the others leave, unless it is told to `fit` its
/// content (a small control at the end of the row, such as a board button).
fn stretching_flat(node: &Node) -> bool {
    flat(node) && node.attributes.get("fit") != Some(&Value::Bool(true))
}

/// The spans a flat button has at its left (`spans`, else its label) and at its right
/// (`right`).
fn flat_sides(node: &Node) -> (Vec<Span>, Vec<Span>) {
    let right = match node.attributes.get("right") {
        Some(Value::List(list)) => span_list(list),
        _ => Vec::new(),
    };
    (spans_or_label(node), right)
}

fn spans_or_label(node: &Node) -> Vec<Span> {
    match node.attributes.get("spans") {
        Some(Value::List(list)) => span_list(list),
        _ => vec![Span {
            text: text_of(node, "label").unwrap_or_default().to_owned(),
            face: String::new(),
            icon: None,
        }],
    }
}

fn border(node: &Node) -> Border {
    match text_of(node, "border") {
        Some("none") => Border::None,
        Some("rounded") => Border::Rounded,
        _ => Border::Line,
    }
}

/// The cells between a box's outside and its contents: its border and its padding.
fn edge(node: &Node) -> u32 {
    u32::from(border(node) != Border::None) + number(node, "padding", 0)
}

/// Whether the element takes the whole width it is given along a column, rather than
/// only what it needs.
fn fills(node: &Node) -> bool {
    // A flat button is a row of a list: it takes the whole width.
    flat(node)
        // So does a column of them, which is a list's rows.
        || (node.kind == "column" && nodes(node).any(flat))
        // A row with something that stretches in it takes the width too, or that has none.
        || matches!(node.kind.as_str(), "separator" | "canvas" | "image" | "browser" | "list" | "tree" | "table" | "progress" | "grid" | "split" | "scroll")
        // A box takes the width unless it is told its own, and so does what is told to grow.
        || (node.kind == "box" && number(node, "width", 0) == 0)
        || grows(node)
        || (node.kind == "row" && nodes(node).any(|child| stretching_flat(child) || matches!(child.kind.as_str(), "canvas" | "image" | "browser" | "list" | "tree" | "table") || (child.kind == "box" && number(child, "width", 0) == 0) || grows(child)))
}

/// What an element needs, in columns and rows, in a room `across` wide.
fn natural(node: &Node, across: u32, in_row: bool, measure: Measure) -> (u32, u32) {
    match node.kind.as_str() {
        "text" => {
            let width: usize = spans(node).iter().map(|span| measure(&span.text)).sum();
            let width = u32::try_from(width).unwrap_or(u32::MAX);
            if wraps(node) {
                let room = across.max(1);
                let all: String = spans(node).iter().map(|span| span.text.as_str()).collect();
                let rows = wrapped(&all, room as usize, measure).len();
                (width.min(room), u32::try_from(rows).unwrap_or(u32::MAX))
            } else {
                // A line of a larger face is told its rows.
                let rows = number(node, "rows", 1).max(1);
                (width * rows, rows)
            }
        }
        "spacer" => {
            let size = number(node, "size", 1);
            if in_row { (size, 0) } else { (0, size) }
        }
        "separator" => {
            if in_row {
                (1, 0)
            } else {
                (0, 1)
            }
        }
        "canvas" => (0, number(node, "rows", CANVAS_ROWS).max(1)),
        "image" => (0, number(node, "rows", crate::image::ROWS).max(1)),
        // A page wants room: it fills what the surface gives unless it is told its rows.
        "browser" => (0, number(node, "rows", 1000).max(1)),
        "list" | "tree" => (0, number(node, "rows", LIST_ROWS).max(1)),
        // One more than a list: the line of column names.
        "table" => {
            let named = match node.attributes.get("columns") {
                Some(Value::List(names)) => names
                    .iter()
                    .any(|name| matches!(name, Value::Text(name) if !name.is_empty())),
                _ => true,
            };
            (0, number(node, "rows", LIST_ROWS).max(1) + u32::from(named))
        }
        "progress" => (0, 1),
        "button" | "link" | "toggle" | "field" | "choice" => (
            measure(&control_text(node, measure)) as u32,
            if node.kind == "field" {
                number(node, "rows", 1).max(1)
            } else {
                1
            },
        ),
        "grid" => {
            let columns = number(node, "columns", 1).max(1) as usize;
            let gap = number(node, "gap", 0);
            let children: Vec<&Node> = nodes(node).collect();
            let cell = across / columns as u32;
            let height: u32 = children
                .chunks(columns)
                .map(|row| {
                    row.iter()
                        .map(|child| natural(child, cell, true, measure).1)
                        .max()
                        .unwrap_or(0)
                })
                .sum();
            let rows = children.chunks(columns).count() as u32;
            (0, height + gap * rows.saturating_sub(1))
        }
        "stack" => {
            let shown = number(node, "shown", 0) as usize;
            nodes(node)
                .nth(shown)
                .map_or((0, 0), |child| natural(child, across, in_row, measure))
        }
        "scroll" => (0, number(node, "rows", LIST_ROWS).max(1)),
        "split" => {
            let (first, second) = {
                let mut both = nodes(node);
                (both.next(), both.next())
            };
            let size = |child: Option<&Node>| {
                child.map_or((0, 0), |child| natural(child, across, false, measure))
            };
            let (a, b) = (size(first), size(second));
            if text_of(node, "direction") == Some("column") {
                (0, number(node, "divide", a.1) + 1 + b.1)
            } else {
                (0, a.1.max(b.1))
            }
        }
        "column" => stacked(node, across, false, measure),
        "row" => match button_lines(node, across, measure) {
            Some(lines) => (
                lines.iter().map(|line| line.1).max().unwrap_or(0),
                u32::try_from(lines.len()).unwrap_or(1),
            ),
            None => stacked(node, across, true, measure),
        },
        "box" => {
            let edge = edge(node);
            let told = number(node, "width", 0);
            let across = if told > 0 { told.min(across) } else { across };
            let inside = stacked(node, across.saturating_sub(2 * edge), false, measure);
            let title = text_of(node, "title").map_or(0, |title| measure(title) as u32 + 2);
            let wide = if told > 0 {
                across
            } else {
                inside.0 + 2 * edge
            };
            (wide.max(title), inside.1 + 2 * edge)
        }
        // A kind this does not know is drawn as its name in brackets.
        other => (measure(other) as u32 + 2, 1),
    }
}

/// A line of a wrapped row of buttons: each with its width, and the line's width.
type ButtonLine<'a> = (Vec<(&'a Node, u32)>, u32);

/// A row of nothing but buttons that is wider than its room, broken into lines of as many as
/// fit: each line's buttons and its width. None for any other row, and for one that fits.
fn button_lines(node: &Node, across: u32, measure: Measure) -> Option<Vec<ButtonLine<'_>>> {
    let buttons: Vec<&Node> = stacked_nodes(node).collect();
    let plain = |child: &&Node| {
        matches!(child.kind.as_str(), "button" | "link" | "toggle" | "choice")
            && !stretching_flat(child)
            && !grows(child)
    };
    if buttons.len() < 2 || !buttons.iter().all(plain) {
        return None;
    }
    let gap = number(node, "gap", 0);
    let mut lines: Vec<ButtonLine> = vec![(Vec::new(), 0)];
    for child in buttons {
        let w = natural(child, across, true, measure).0;
        let line = lines.last_mut()?;
        let more = if line.0.is_empty() { w } else { gap + w };
        if !line.0.is_empty() && line.1 + more > across {
            lines.push((vec![(child, w)], w));
        } else {
            line.0.push((child, w));
            line.1 += more;
        }
    }
    (lines.len() > 1).then_some(lines)
}

fn stacked(node: &Node, across: u32, in_row: bool, measure: Measure) -> (u32, u32) {
    let gap = number(node, "gap", 0);
    let (mut main, mut cross, mut count) = (0u32, 0u32, 0u32);
    for child in stacked_nodes(node) {
        let (w, h) = natural(child, across, in_row, measure);
        let (along, athwart) = if in_row { (w, h) } else { (h, w) };
        main += along;
        cross = cross.max(athwart);
        count += 1;
    }
    main += gap * count.saturating_sub(1);
    if in_row { (main, cross) } else { (cross, main) }
}

/// Places `node` in the box at (`x`, `y`) that is `width` by `height`.
fn place(
    node: &Node,
    (x, y, width, height): (u32, u32, u32, u32),
    measure: Measure,
    out: &mut Vec<Placed>,
) {
    let mut put = |paint| {
        out.push(Placed {
            x,
            y,
            width,
            height,
            paint,
        });
    };
    match node.kind.as_str() {
        "text" => {
            let rows = number(node, "rows", 1).max(1);
            let height = if wraps(node) {
                height
            } else {
                height.min(rows)
            };
            out.push(Placed {
                x,
                y,
                width,
                height,
                paint: Paint::Text(spans(node)),
            });
        }
        "spacer" => {}
        "separator" => put(Paint::Rule { across: true }),
        "canvas" => put(Paint::Canvas(Canvas::from_node(node).map(Box::new))),
        "browser" => put(Paint::Browser {
            element: u64::from(number(node, "id", 0)),
            url: text_of(node, "url").unwrap_or_default().to_owned(),
            label: text_of(node, "label").unwrap_or_default().to_owned(),
        }),
        "image" => put(Paint::Image {
            path: text_of(node, "path").unwrap_or_default().to_owned(),
            label: text_of(node, "label").unwrap_or_default().to_owned(),
            caption: node.attributes.get("caption") == Some(&Value::Bool(true)),
            zoom: number(node, "zoom", 0),
        }),
        "list" | "tree" | "table" => put(Paint::Rows {
            element: u64::from(number(node, "id", 0)),
            label: text_of(node, "label").unwrap_or_default().to_owned(),
            columns: match node.attributes.get("columns") {
                Some(Value::List(names)) => names
                    .iter()
                    .filter_map(|name| match name {
                        Value::Text(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
        }),
        "button" | "link" | "toggle" | "field" | "choice" => put(Paint::Control {
            element: u64::from(number(node, "id", 0)),
            text: control_text(node, measure),
            kind: node.kind.clone(),
            label: text_of(node, "label").unwrap_or_default().to_owned(),
            value: match node.kind.as_str() {
                "toggle" if node.attributes.get("checked") == Some(&Value::Bool(true)) => {
                    "x".to_owned()
                }
                "field" => text_of(node, "value").unwrap_or_default().to_owned(),
                _ => String::new(),
            },
            caret: number(node, "caret", u32::MAX) as usize,
            rows: number(node, "rows", 1).max(1) as usize,
            hint: text_of(node, "placeholder").unwrap_or_default().to_owned(),
            cap: text_of(node, "cap").unwrap_or_default().to_owned(),
            face: control_face(node),
            flat: flat(node),
            left: if flat(node) {
                flat_sides(node).0
            } else {
                Vec::new()
            },
            right: if flat(node) {
                flat_sides(node).1
            } else {
                Vec::new()
            },
        }),
        "grid" => {
            let columns = number(node, "columns", 1).max(1) as usize;
            let gap = number(node, "gap", 0);
            let cell = width.saturating_sub(gap * (columns as u32 - 1)) / columns as u32;
            let children: Vec<&Node> = nodes(node).collect();
            let mut at = y;
            for row in children.chunks(columns) {
                let sizes: Vec<(u32, u32)> = row
                    .iter()
                    .map(|child| natural(child, cell, true, measure))
                    .collect();
                // Like a column's, a grid's rows stop at its bottom.
                if at >= y + height {
                    break;
                }
                let tall = sizes
                    .iter()
                    .map(|size| size.1)
                    .max()
                    .unwrap_or(0)
                    .min(y + height - at);
                for (n, (child, &(w, _))) in row.iter().zip(&sizes).enumerate() {
                    let w = if fills(child) { cell } else { w.min(cell) };
                    place(
                        child,
                        (x + n as u32 * (cell + gap), at, w, tall),
                        measure,
                        out,
                    );
                }
                at += tall + gap;
            }
        }
        "stack" => {
            let shown = number(node, "shown", 0) as usize;
            if let Some(child) = nodes(node).nth(shown) {
                place(child, (x, y, width, height), measure, out);
            }
        }
        "scroll" => {
            let top = number(node, "top", 0);
            let Some(child) = nodes(node).next() else {
                return;
            };
            let (_, tall) = natural(child, width, false, measure);
            let mut inside = Vec::new();
            place(child, (0, 0, width, tall), measure, &mut inside);
            // Whole boxes only: one that is cut by the edge is left out.
            out.extend(inside.into_iter().filter_map(|mut one| {
                (one.y >= top && one.y + one.height <= top + height).then(|| {
                    one.x += x;
                    one.y = one.y - top + y;
                    one
                })
            }));
        }
        "split" => {
            let (first, second) = {
                let mut both = nodes(node);
                (both.next(), both.next())
            };
            let across_rows = text_of(node, "direction") != Some("column");
            let divide = number(
                node,
                "divide",
                if across_rows { width / 2 } else { height / 2 },
            );
            let (Some(first), Some(second)) = (first, second) else {
                return;
            };
            if across_rows {
                let left = divide.min(width.saturating_sub(2));
                place(first, (x, y, left, height), measure, out);
                out.push(Placed {
                    x: x + left,
                    y,
                    width: 1,
                    height,
                    paint: Paint::Rule { across: false },
                });
                place(
                    second,
                    (x + left + 1, y, width - left - 1, height),
                    measure,
                    out,
                );
            } else {
                let top = divide.min(height.saturating_sub(2));
                place(first, (x, y, width, top), measure, out);
                out.push(Placed {
                    x,
                    y: y + top,
                    width,
                    height: 1,
                    paint: Paint::Rule { across: true },
                });
                place(
                    second,
                    (x, y + top + 1, width, height - top - 1),
                    measure,
                    out,
                );
            }
        }
        "progress" => {
            let done = match node.attributes.get("done") {
                Some(Value::Integer(done)) => Some(*done),
                _ => None,
            };
            let label = text_of(node, "label").unwrap_or_default();
            put(Paint::Text(vec![Span {
                text: bar(label, done, width),
                face: text_of(node, "face")
                    .filter(|face| !face.is_empty())
                    .unwrap_or("ui-progress")
                    .into(),
                icon: None,
            }]));
        }
        "row" if button_lines(node, width, measure).is_some() => {
            let gap = number(node, "gap", 0);
            let lines = button_lines(node, width, measure).unwrap_or_default();
            for (n, (line, _)) in lines.iter().enumerate() {
                let mut at = x;
                for &(child, w) in line {
                    place(child, (at, y + n as u32, w.min(width), 1), measure, out);
                    at += w + gap;
                }
            }
        }
        "row" => {
            let gap = number(node, "gap", 0);
            let children: Vec<&Node> = stacked_nodes(node).collect();
            let sizes: Vec<(u32, u32)> = children
                .iter()
                .map(|child| natural(child, width, true, measure))
                .collect();
            // A canvas in a row takes the width that the others leave, shared, and so does
            // a box with nothing in it that has a width of its own (a card of a chart).
            let stretches = |child: &Node| {
                stretching_flat(child)
                    || matches!(
                        child.kind.as_str(),
                        "canvas" | "image" | "browser" | "list" | "tree" | "table"
                    )
                    || (child.kind == "box"
                        && number(child, "width", 0) == 0
                        && natural(child, width, true, measure).0 <= 2 * edge(child))
                    || grows(child)
            };
            let fixed: u32 = children
                .iter()
                .zip(&sizes)
                .filter(|(child, _)| !stretches(child))
                .map(|(_, size)| size.0)
                .sum();
            let gaps = gap * u32::try_from(children.len()).unwrap_or(0).saturating_sub(1);
            let stretching =
                u32::try_from(children.iter().filter(|child| stretches(child)).count())
                    .unwrap_or(1);
            let share = width.saturating_sub(fixed + gaps) / stretching.max(1);
            let mut at = x;
            for (child, &(w, h)) in children.iter().zip(&sizes) {
                // Nothing is placed past the row's own right edge; what does not fit is cut.
                let w =
                    if stretches(child) { share } else { w }.min((x + width).saturating_sub(at));
                // What stretches into no room is left out, and what follows it still has the
                // room there is (a fill before a branch name that is cut, not dropped).
                if w == 0 && stretches(child) && at < x + width {
                    continue;
                }
                if w == 0 {
                    break;
                }
                let h = if matches!(child.kind.as_str(), "separator" | "box") || grows_tall(child) {
                    height
                } else {
                    h.min(height)
                };
                if child.kind == "separator" {
                    out.push(Placed {
                        x: at,
                        y,
                        width: w,
                        height: h,
                        paint: Paint::Rule { across: false },
                    });
                } else {
                    place(child, (at, y, w, h), measure, out);
                }
                at += w + gap;
            }
        }
        "column" => {
            let gap = number(node, "gap", 0);
            let align = text_of(node, "align").unwrap_or("start");
            let mut at = y;
            let children: Vec<&Node> = stacked_nodes(node).collect();
            // The height a column has beyond what its elements need goes to those that grow.
            let sizes: Vec<u32> = children
                .iter()
                .map(|child| natural(child, width, false, measure).1)
                .collect();
            let used = sizes.iter().sum::<u32>()
                + gap * u32::try_from(children.len()).unwrap_or(0).saturating_sub(1);
            let tall = u32::try_from(children.iter().filter(|child| grows_tall(child)).count())
                .unwrap_or(0);
            let extra = if tall > 0 {
                height.saturating_sub(used)
            } else {
                0
            };
            let mut left_over = extra;
            let mut growing = tall;
            // Elements left out below say so on the column's last row, which they then give up.
            let mut starts = y;
            let cut = sizes.iter().any(|h| {
                let out = starts >= y + height;
                starts += h + gap;
                out
            });
            let bottom = if cut && height >= 2 {
                y + height - 1
            } else {
                y + height
            };
            let mut left_out = 0;
            for child in children {
                let (w, mut h) = natural(child, width, false, measure);
                if grows_tall(child) {
                    let more = left_over / growing.max(1);
                    h += more;
                    left_over -= more;
                    growing -= 1;
                }
                // Nothing goes past the column's own bottom: a box cut short there keeps what it
                // holds above its border.
                if at >= bottom {
                    left_out += 1;
                    continue;
                }
                let h = h.min(bottom - at);
                let w = if fills(child) { width } else { w.min(width) };
                let left = match align {
                    "center" => x + (width - w) / 2,
                    "end" => x + width - w,
                    _ => x,
                };
                place(child, (left, at, w, h), measure, out);
                at += h + gap;
            }
            if left_out > 0 && bottom < y + height {
                out.push(Placed {
                    x,
                    y: bottom,
                    width,
                    height: 1,
                    paint: Paint::Text(vec![Span {
                        text: format!("▾ {left_out} more below"),
                        face: "ui-muted".into(),
                        icon: None,
                    }]),
                });
            }
        }
        "box" => {
            put(Paint::Frame {
                title: text_of(node, "title").unwrap_or_default().to_owned(),
                border: border(node),
                face: text_of(node, "face").unwrap_or_default().to_owned(),
                background: text_of(node, "background").unwrap_or_default().to_owned(),
            });
            let edge = edge(node);
            let inside = (
                x + edge,
                y + edge,
                width.saturating_sub(2 * edge),
                height.saturating_sub(2 * edge),
            );
            let mut column = node.clone();
            column.kind = "column".into();
            place(&column, inside, measure, out);
        }
        other => put(Paint::Text(vec![Span {
            text: format!("[{other}]"),
            face: "ui-muted".into(),
            icon: None,
        }])),
    }
}

/// Lays `root` out in a room of `columns` by `rows`. What falls outside is left out, and
/// what reaches over the edge is cut to it.
pub fn layout(root: &Node, columns: u32, rows: u32, measure: Measure) -> Vec<Placed> {
    let mut out = Vec::new();
    // A root marked `inset` stands that many columns in from the edge, as a window's text does.
    let inset = match root.attributes.get("inset") {
        Some(Value::Integer(inset)) => u32::try_from(*inset).unwrap_or(0).min(columns / 2),
        _ => 0,
    };
    let (_, height) = natural(root, columns - inset, false, measure);
    // A root marked `follow` that is taller than the surface shows its end, as a chat or a
    // terminal does: what is above the top is left out whole.
    let follow = root.attributes.get("follow") == Some(&Value::Bool(true));
    let over = if follow {
        height.saturating_sub(rows)
    } else {
        0
    };
    // A root marked `full` takes the whole surface, so that what grows in it has room.
    let full = root.attributes.get("full") == Some(&Value::Bool(true));
    let height = if follow {
        height
    } else if full {
        rows
    } else {
        height.min(rows)
    };
    place(root, (inset, 0, columns - inset, height), measure, &mut out);
    out.retain_mut(|placed| {
        if placed.y < over {
            return false;
        }
        placed.y -= over;
        if placed.x >= columns || placed.y >= rows {
            return false;
        }
        placed.width = placed.width.min(columns - placed.x);
        placed.height = placed.height.min(rows - placed.y);
        true
    });
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    pub(super) fn count(text: &str) -> usize {
        // Two cells for what a terminal would draw wide.
        text.chars()
            .map(|c| if c as u32 > 0x2e80 { 2 } else { 1 })
            .sum()
    }

    pub(super) fn node(kind: &str, attributes: &[(&str, Value)], children: Vec<Node>) -> Node {
        Node {
            kind: kind.into(),
            version: 1,
            attributes: attributes
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect::<BTreeMap<_, _>>(),
            children: children.into_iter().map(Element::Node).collect(),
        }
    }

    pub(super) fn text(words: &str) -> Node {
        node("text", &[("text", Value::Text(words.into()))], vec![])
    }

    pub(super) fn at(placed: &[Placed], words: &str) -> (u32, u32, u32, u32) {
        let found = placed.iter().find(
            |p| matches!(&p.paint, Paint::Text(spans) if spans.iter().any(|s| s.text == words)),
        );
        let found = found.unwrap_or_else(|| panic!("{words} is placed"));
        (found.x, found.y, found.width, found.height)
    }

    #[test]
    fn a_column_stacks_with_gaps_and_a_row_goes_across() {
        let spacer = node("spacer", &[("size", Value::Integer(3))], vec![]);
        let tree = node(
            "column",
            &[("gap", Value::Integer(1))],
            vec![
                text("one"),
                node(
                    "row",
                    &[("gap", Value::Integer(2))],
                    vec![text("a"), spacer, text("b")],
                ),
            ],
        );
        let placed = layout(&tree, 40, 10, count);
        assert_eq!(at(&placed, "one"), (0, 0, 3, 1));
        assert_eq!(at(&placed, "a"), (0, 2, 1, 1));
        // After a, a gap, a spacer of three and another gap.
        assert_eq!(at(&placed, "b"), (8, 2, 1, 1));
    }

    #[test]
    fn a_full_root_gives_what_is_left_to_what_grows() {
        let panel = node(
            "box",
            &[("padding", Value::Integer(1)), ("grow", Value::Bool(true))],
            vec![node(
                "row",
                &[("grow", Value::Bool(true))],
                vec![text("body")],
            )],
        );
        let tree = node(
            "box",
            &[
                ("border", Value::Text("none".into())),
                ("full", Value::Bool(true)),
            ],
            vec![
                node(
                    "box",
                    &[
                        ("border", Value::Text("none".into())),
                        ("padding", Value::Integer(1)),
                    ],
                    vec![text("head")],
                ),
                node("split", &[], vec![panel, text("side")]),
                text("foot"),
            ],
        );
        let placed = layout(&tree, 40, 20, count);
        let boxes: Vec<_> = placed
            .iter()
            .map(|p| (p.x, p.y, p.width, p.height))
            .collect();
        assert_eq!(at(&placed, "foot").1, 19, "{boxes:?}");
        let body = at(&placed, "body");
        assert!(body.1 >= 1, "{body:?}");
    }

    #[test]
    fn a_root_that_follows_shows_its_end() {
        let lines = || {
            (0..6)
                .map(|n| text(&format!("line {n}")))
                .collect::<Vec<_>>()
        };
        let placed = layout(&node("column", &[], lines()), 20, 4, count);
        assert_eq!(at(&placed, "line 0"), (0, 0, 6, 1));
        let follow = [("follow", Value::Bool(true))];
        let placed = layout(&node("column", &follow, lines()), 20, 4, count);
        assert!(
            placed
                .iter()
                .all(|p| !matches!(&p.paint, Paint::Text(s) if s[0].text == "line 1"))
        );
        assert_eq!(at(&placed, "line 2"), (0, 0, 6, 1));
        assert_eq!(at(&placed, "line 5"), (0, 3, 6, 1));
        // Short enough, it starts at the top as any other.
        let placed = layout(&node("column", &follow, lines()), 20, 10, count);
        assert_eq!(at(&placed, "line 0"), (0, 0, 6, 1));
    }

    #[test]
    fn a_box_told_its_width_is_centred_in_a_column() {
        let card = node("box", &[("width", Value::Integer(10))], vec![text("hi")]);
        let tree = node(
            "column",
            &[("align", Value::Text("center".into()))],
            vec![card],
        );
        // In 40 columns the box starts at 15; its border puts the text one further in.
        assert_eq!(at(&layout(&tree, 40, 10, count), "hi"), (16, 1, 2, 1));
    }

    #[test]
    fn a_field_told_to_grow_takes_the_width_of_its_column_and_its_share_of_a_row() {
        let field = |grow: bool| {
            node(
                "field",
                &[
                    ("label", Value::Text("Message".into())),
                    ("width", Value::Integer(10)),
                    ("grow", Value::Bool(grow)),
                ],
                vec![],
            )
        };
        let widths = |tree: &Node| -> Vec<u32> {
            layout(tree, 40, 4, count)
                .iter()
                .filter(|p| matches!(&p.paint, Paint::Control { kind, .. } if kind == "field"))
                .map(|p| p.width)
                .collect()
        };
        assert_eq!(widths(&node("column", &[], vec![field(true)])), [40]);
        let fixed = widths(&node("column", &[], vec![field(false)]))[0];
        assert!(fixed < 40);
        assert_eq!(
            widths(&node("row", &[], vec![text("hi"), field(true)])),
            [38]
        );
    }

    #[test]
    fn a_field_told_its_rows_is_that_tall_and_a_choice_can_leave_its_label_out() {
        let field = node(
            "field",
            &[
                ("label", Value::Text("About".into())),
                ("rows", Value::Integer(4)),
            ],
            vec![],
        );
        let tree = node("column", &[], vec![field, text("after")]);
        assert_eq!(at(&layout(&tree, 40, 10, count), "after").1, 4);
        let choice = |hidden: bool| {
            control_text(
                &node(
                    "choice",
                    &[
                        ("label", Value::Text("Mode".into())),
                        ("options", Value::List(vec![Value::Text("Ask".into())])),
                        ("hide-label", Value::Bool(hidden)),
                    ],
                    vec![],
                ),
                count,
            )
        };
        assert_eq!(choice(false), "Mode: ‹ Ask ›");
        assert_eq!(choice(true), " ‹ Ask › ");
    }

    #[test]
    fn an_empty_spacer_takes_no_gap() {
        let nothing = || node("spacer", &[("size", Value::Integer(0))], vec![]);
        let gap = [("gap", Value::Integer(1))];
        let tree = node(
            "column",
            &gap,
            vec![text("one"), nothing(), nothing(), text("two")],
        );
        let placed = layout(&tree, 40, 10, count);
        assert_eq!(at(&placed, "two"), (0, 2, 3, 1));
        let empty = node("column", &gap, vec![nothing()]);
        let tree = node("row", &gap, vec![text("a"), nothing(), empty, text("b")]);
        assert_eq!(at(&layout(&tree, 40, 10, count), "b"), (2, 0, 1, 1));
    }

    #[test]
    fn a_fill_with_no_room_leaves_what_follows_it_the_room_there_is() {
        // ui-fill: a box with no border, no width and nothing in it.
        let fill = node("box", &[("border", Value::Text("none".into()))], vec![]);
        let tree = node(
            "row",
            &[("gap", Value::Integer(1))],
            vec![text("title"), fill, text("task/branch")],
        );
        let placed = layout(&tree, 12, 1, count);
        assert_eq!(at(&placed, "task/branch"), (6, 0, 6, 1));
    }

    #[test]
    fn a_row_too_wide_is_cut_at_its_edge() {
        let gap = [("gap", Value::Integer(2))];
        let tree = node("row", &gap, vec![text("abcdef"), text("ghij"), text("kl")]);
        let placed = layout(&tree, 10, 1, count);
        assert_eq!(at(&placed, "ghij"), (8, 0, 2, 1));
        assert!(placed.iter().all(|one| one.x + one.width <= 10));
    }

    #[test]
    fn a_box_holds_its_contents_inside_its_border() {
        let title = [("title", Value::Text("Load".into()))];
        let tree = node("box", &title, vec![text("fine")]);
        let placed = layout(&tree, 30, 10, count);
        let frame = Paint::Frame {
            title: "Load".into(),
            border: Border::Line,
            face: String::new(),
            background: String::new(),
        };
        assert_eq!(placed[0].paint, frame);
        assert_eq!((placed[0].width, placed[0].height), (30, 3));
        assert_eq!(at(&placed, "fine"), (1, 1, 4, 1));
        // A box cut short (here by its row) keeps what is inside above its bottom border.
        let tall = node(
            "box",
            &[],
            (0..6).map(|n| text(&format!("line {n}"))).collect(),
        );
        let short = node("row", &[], vec![tall, text("x")]);
        let cut = node("column", &[], vec![node("box", &[], vec![short])]);
        let placed = layout(&cut, 30, 6, count);
        // The inner box is four rows, its border at rows 1 and 4: two rows between, one line and
        // the note of the five left out.
        assert!(
            placed
                .iter()
                .all(|p| !matches!(&p.paint, Paint::Text(s) if s[0].text == "line 1"))
        );
        assert_eq!(at(&placed, "line 0").1, 2);
        assert_eq!(at(&placed, "▾ 5 more below").1, 3);
    }

    #[test]
    fn wide_characters_count_two_and_the_edge_cuts() {
        let tree = node("column", &[], vec![text("日本語 text")]);
        let placed = layout(&tree, 5, 5, count);
        // Ten cells wanted, five there are.
        assert_eq!(at(&placed, "日本語 text"), (0, 0, 5, 1));
        // Below the room, left out, and the last row says how many.
        let tall = node("column", &[], (0..9).map(|_| text("x")).collect());
        let placed = layout(&tall, 5, 4, count);
        assert_eq!(placed.len(), 4);
        assert_eq!(at(&placed, "▾ 6 more below"), (0, 3, 5, 1));
    }

    #[test]
    fn an_image_takes_the_width_and_its_rows() {
        let image = node(
            "image",
            &[
                ("path", Value::Text("/a.png".into())),
                ("label", Value::Text("logo".into())),
            ],
            vec![],
        );
        let tall = node("image", &[("rows", Value::Integer(5))], vec![]);
        let tree = node("column", &[], vec![text("t"), image, tall]);
        let placed = layout(&tree, 20, 40, count);
        let first = &placed[1];
        assert_eq!(
            (first.y, first.width, first.height),
            (1, 20, crate::image::ROWS)
        );
        assert_eq!(
            first.paint,
            Paint::Image {
                path: "/a.png".into(),
                label: "logo".into(),
                caption: false,
                zoom: 0,
            }
        );
        assert_eq!((placed[2].y, placed[2].height), (1 + crate::image::ROWS, 5));
    }

    #[test]
    fn a_web_page_takes_the_room_it_is_given() {
        let page = node(
            "browser",
            &[
                ("url", Value::Text("https://a.test/".into())),
                ("label", Value::Text("docs".into())),
            ],
            vec![],
        );
        let placed = layout(&page, 30, 10, count);
        assert_eq!((placed[0].width, placed[0].height), (30, 10));
        assert_eq!(
            placed[0].paint,
            Paint::Browser {
                element: 0,
                url: "https://a.test/".into(),
                label: "docs".into()
            }
        );
    }

    #[test]
    fn a_canvas_takes_the_width_and_its_rows_and_a_separator_the_width() {
        let bounds = [0, 0, 9, 9].map(Value::Integer).to_vec();
        let canvas = node(
            "canvas",
            &[
                ("bounds", Value::List(bounds)),
                ("label", Value::Text("cpu".into())),
                ("rows", Value::Integer(4)),
            ],
            vec![],
        );
        let rule = node("separator", &[], vec![]);
        let tree = node("column", &[], vec![text("t"), rule, canvas]);
        let placed = layout(&tree, 20, 20, count);
        let rule = placed
            .iter()
            .find(|p| matches!(p.paint, Paint::Rule { .. }))
            .unwrap();
        assert_eq!((rule.x, rule.y, rule.width, rule.height), (0, 1, 20, 1));
        let picture = placed
            .iter()
            .find(|p| matches!(p.paint, Paint::Canvas(_)))
            .unwrap();
        assert_eq!((picture.y, picture.width, picture.height), (2, 20, 4));
        assert!(matches!(&picture.paint, Paint::Canvas(Ok(_))));
    }

    #[test]
    fn canvases_in_a_row_in_a_column_share_its_width() {
        let chart = || node("canvas", &[("rows", Value::Integer(5))], vec![]);
        let row = node("row", &[("gap", Value::Integer(2))], vec![chart(), chart()]);
        let placed = layout(&node("column", &[], vec![row]), 40, 10, count);
        let widths: Vec<u32> = placed
            .iter()
            .filter(|p| matches!(p.paint, Paint::Canvas(_)))
            .map(|p| p.width)
            .collect();
        assert_eq!(widths, [19, 19]);
    }

    #[test]
    fn a_kind_not_known_is_drawn_as_its_name() {
        let placed = layout(&node("hologram", &[], vec![]), 20, 5, count);
        assert_eq!(at(&placed, "[hologram]"), (0, 0, 20, 1));
    }

    #[test]
    fn a_list_takes_the_width_and_the_rows_it_asks_for_and_shows_the_cursor() {
        let list = node(
            "list",
            &[
                ("id", Value::Integer(7)),
                ("rows", Value::Integer(3)),
                ("label", Value::Text("Files".into())),
            ],
            vec![],
        );
        let placed = layout(&node("column", &[], vec![list]), 20, 10, count);
        assert_eq!((placed[0].width, placed[0].height), (20, 3));
        assert_eq!(
            placed[0].paint,
            Paint::Rows {
                element: 7,
                label: "Files".into(),
                columns: Vec::new()
            }
        );
        let row = |key: &str| ModelRow {
            key: key.into(),
            depth: 0,
            children: false,
            open: false,
            icon: String::new(),
            cells: vec![],
        };
        let page = ModelPage {
            element: 7,
            first: 0,
            total: 5,
            cursor: Some(4),
            sort: None,
            descending: false,
            rows: ["a", "b", "c", "d", "e"].map(row).to_vec(),
        };
        // The cursor, at the end, is the last row of three shown.
        let (shown, cursor) = visible(&page, 3);
        assert_eq!((shown[0].key.as_str(), cursor), ("c", Some(2)));
        let at_top = ModelPage {
            cursor: Some(1),
            ..page
        };
        let (shown, cursor) = visible(&at_top, 3);
        assert_eq!((shown[0].key.as_str(), cursor), ("a", Some(1)));
    }
}

#[cfg(test)]
mod table_tests {
    use super::tests::{at, count, node, text};
    use super::*;

    #[test]
    fn a_progress_bar_says_its_percentage_and_columns_fit_the_width() {
        assert_eq!(bar("Index", Some(50), 20), "Index █████░░░░░ 50%");
        assert_eq!(bar("Index", None, 20), "Index …");
        let columns = vec!["Name".to_owned(), "CPU".to_owned()];
        assert_eq!(widths(&columns, &[], 13), vec![6, 5]);
        assert_eq!(line(&["vyne", "12"], &[6, 5]), "vyne    12   ");
    }

    #[test]
    fn controls_read_out_a_grid_goes_in_rows_and_a_split_has_a_rule() {
        let control = |kind: &str, extra: &[(&str, Value)]| {
            let mut all = vec![
                ("label", Value::Text("Name".into())),
                ("id", Value::Integer(4)),
            ];
            all.extend_from_slice(extra);
            node(kind, &all, vec![])
        };
        let tree = node(
            "column",
            &[],
            vec![
                control("toggle", &[("checked", Value::Bool(true))]),
                control(
                    "field",
                    &[
                        ("value", Value::Text("ab".into())),
                        ("width", Value::Integer(4)),
                    ],
                ),
                node(
                    "grid",
                    &[("columns", Value::Integer(2))],
                    vec![text("1"), text("2"), text("3")],
                ),
                node(
                    "split",
                    &[("divide", Value::Integer(3))],
                    vec![text("l"), text("r")],
                ),
            ],
        );
        let placed = layout(&tree, 20, 10, count);
        let controls: Vec<&str> = placed
            .iter()
            .filter_map(|p| match &p.paint {
                Paint::Control { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(controls, ["[x] Name", "Name: [ab  ]"]);
        // The grid's second row starts under the first; the split has a rule at 3.
        assert_eq!(at(&placed, "3"), (0, 3, 1, 1));
        assert_eq!(at(&placed, "r"), (4, 4, 16, 1));
        assert!(
            placed
                .iter()
                .any(|p| p.paint == Paint::Rule { across: false } && p.x == 3)
        );
    }
}

#[cfg(test)]
mod flat_tests {
    use super::tests::{count, node};
    use super::*;

    #[test]
    fn a_flat_button_is_a_row_of_the_whole_width_with_its_spans_at_each_end() {
        let span = |text: &str| Value::List(vec![Value::Text(text.into())]);
        let marked = |icon: &str| {
            Value::List(
                ["▤  ", "link", icon]
                    .map(|part| Value::Text(part.into()))
                    .into(),
            )
        };
        let row = node(
            "button",
            &[
                ("label", Value::Text("Open".into())),
                ("flat", Value::Bool(true)),
                (
                    "spans",
                    Value::List(vec![span("Open"), marked("file"), marked("no such")]),
                ),
                ("right", Value::List(vec![span("C-x")])),
            ],
            vec![],
        );
        let tree = node("column", &[], vec![row]);
        let placed = layout(&tree, 30, 5, count);
        let [one] = placed.as_slice() else {
            panic!("one box: {placed:?}");
        };
        assert_eq!((one.x, one.y, one.width, one.height), (0, 0, 30, 1));
        let Paint::Control {
            flat,
            left,
            right,
            text,
            ..
        } = &one.paint
        else {
            panic!("a control");
        };
        assert!(flat);
        assert_eq!(
            (left[0].text.as_str(), right[0].text.as_str()),
            ("Open", "C-x")
        );
        assert_eq!(text, "Open▤  ▤    C-x");
        // Where nothing can be drawn, and for an icon not known, the text stays.
        assert_eq!(
            (left[1].text.as_str(), left[1].icon, left[2].icon),
            ("▤  ", Some(Icon::File), None)
        );
    }
}

#[cfg(test)]
mod hug_tests {
    use super::tests::{count, node};
    use super::*;

    #[test]
    fn a_flat_button_that_fits_leaves_the_width_to_the_one_beside_it() {
        let flat = |label: &str, fit: bool| {
            let mut attributes = vec![
                ("label", Value::Text(label.into())),
                ("flat", Value::Bool(true)),
            ];
            if fit {
                attributes.push(("fit", Value::Bool(true)));
            }
            node("button", &attributes, vec![])
        };
        let tree = node(
            "row",
            &[],
            vec![flat("project", false), flat("board", true)],
        );
        let placed = layout(&tree, 30, 2, count);
        let widths: Vec<(u32, u32)> = placed.iter().map(|one| (one.x, one.width)).collect();
        assert_eq!(widths, [(0, 25), (25, 5)]);
    }

    #[test]
    fn a_cell_of_several_spans_is_a_run_for_each_cut_together_at_the_columns_width() {
        let cells = [vyne_protocol::Cell {
            text: "RET open".into(),
            face: "vc-keycap".into(),
            spans: vec![
                ("RET".into(), "vc-keycap".into()),
                (" open".into(), "ui-muted".into()),
            ],
        }];
        assert_eq!(
            runs(&cells, &[6]),
            [
                ("RET".to_owned(), "vc-keycap"),
                (" o…".to_owned(), "ui-muted"),
                (String::new(), ""),
            ]
        );
    }

    #[test]
    fn a_text_told_its_rows_takes_them_and_its_width_grows_with_them() {
        let rows = [("rows", Value::Integer(2))];
        let tree = node(
            "text",
            &[("text", Value::Text("Vyne".into())), rows[0].clone()],
            vec![],
        );
        let placed = layout(&tree, 30, 5, count);
        assert_eq!(placed[0].height, 2);
        assert_eq!(natural(&tree, 30, false, count).0, 8);
    }

    #[test]
    fn the_padding_of_a_cell_is_a_run_of_its_own_so_that_a_chip_is_as_wide_as_its_text() {
        let cells = [
            vyne_protocol::Cell {
                text: "ab".into(),
                face: "chip-info".into(),
                spans: Vec::new(),
            },
            vyne_protocol::Cell {
                text: "c".into(),
                face: String::new(),
                spans: Vec::new(),
            },
        ];
        assert_eq!(
            runs(&cells, &[5, 2]),
            [
                ("ab".to_owned(), "chip-info"),
                ("     ".to_owned(), ""),
                ("c".to_owned(), "chip-info"),
                (" ".to_owned(), "")
            ]
        );
    }

    #[test]
    fn spans_too_wide_end_in_an_ellipsis_and_nothing_follows() {
        let span = |text: &str| Span {
            text: text.into(),
            face: "f".into(),
            icon: None,
        };
        let line = [
            span("title "),
            span("task/loan-origination-issue"),
            span("x"),
        ];
        let cut: Vec<String> = fitted(&line, 12, count)
            .into_iter()
            .map(|s| s.text)
            .collect();
        assert_eq!(cut, ["title ", "task/…"]);
        assert_eq!(fitted(&line, 40, count).len(), 3);
    }

    #[test]
    fn cut_text_ends_in_an_ellipsis_and_wrapping_keeps_words_whole() {
        assert_eq!(cut("holds events", 8), "holds e…");
        assert_eq!(cut("holds", 8), "holds");
        assert_eq!(
            wrapped("changes proposed on a file are dropped", 14, count),
            ["changes", "proposed on a", "file are", "dropped"]
        );
        assert_eq!(wrapped("abcdefgh", 3, count), ["abc", "def", "gh"]);
    }

    #[test]
    fn a_narrow_table_leaves_out_its_last_columns_and_never_cuts_a_name() {
        let names: Vec<String> = ["State", "Agent", "Kind", "Project"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let rows = [ModelRow {
            key: String::new(),
            depth: 0,
            children: false,
            open: false,
            icon: String::new(),
            cells: ["idle now", "fake agent", "ACP v1", "vyne"]
                .iter()
                .map(|text| vyne_protocol::Cell {
                    text: (*text).into(),
                    face: String::new(),
                    spans: Vec::new(),
                })
                .collect(),
        }];
        assert_eq!(widths(&names, &rows, 80), [8, 10, 6, 9]);
        // Each keeps its name's width, the widest giving way first.
        assert_eq!(widths(&names, &rows, 30), [6, 6, 5, 7]);
        // Where the names do not fit, the columns at the right go.
        assert_eq!(widths(&names, &rows, 20), [6, 5, 5]);
    }

    #[test]
    fn a_row_of_buttons_that_does_not_fit_goes_on_a_second_line() {
        let button = |label: &str| node("button", &[("label", Value::Text(label.into()))], vec![]);
        let row = node(
            "row",
            &[("gap", Value::Integer(1))],
            vec![button("one"), button("two"), button("three")],
        );
        // "[ one ]" is 7 wide, "[ two ]" 7, "[ three ]" 9.
        assert_eq!(natural(&row, 40, false, count), (25, 1));
        assert_eq!(natural(&row, 16, false, count), (15, 2));
    }

    #[test]
    fn a_field_wraps_breaks_scrolls_and_shows_where_its_caret_is() {
        let view = |value: &str, caret: usize, width: usize, rows: usize| {
            field_view(value, caret, width, rows, count)
        };
        // Wrapped at the width, the caret on the line it is in.
        assert_eq!(
            view("abcdefgh", 6, 4, 3),
            (vec!["abcd".into(), "efgh".into()], (2, 1))
        );
        // A hard break; the caret after it starts the next line.
        assert_eq!(
            view("ab\ncd", 3, 4, 3),
            (vec!["ab".into(), "cd".into()], (0, 1))
        );
        // At the end of a full line the caret has a line of its own.
        assert_eq!(
            view("abcd", 4, 4, 3),
            (vec!["abcd".into(), String::new()], (0, 1))
        );
        // Empty.
        assert_eq!(view("", 0, 4, 2), (vec![String::new()], (0, 0)));
        // Scrolled down to the caret's line, and back up to it.
        assert_eq!(
            view("a\nb\nc\nd", 7, 4, 2),
            (vec!["c".into(), "d".into()], (1, 1))
        );
        assert_eq!(view("a\nb\nc\nd", 0, 4, 2).0, ["a", "b"]);
        // One row scrolls sideways: the caret at the end, and in the middle of a long line.
        assert_eq!(view("abcdefgh", 8, 4, 1), (vec!["fgh".into()], (3, 0)));
        assert_eq!(view("abcdefgh", 2, 4, 1), (vec!["abcd".into()], (2, 0)));
        assert_eq!(view("abcdefgh", 5, 4, 1), (vec!["cdef".into()], (3, 0)));
    }
}
