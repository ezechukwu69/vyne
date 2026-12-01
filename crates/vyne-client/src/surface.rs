//! Where the elements of a surface go. One layout, in cells, which both renderers call
//! and paint as it says, so the GUI and the terminal agree by construction. See
//! `docs/m20-plugin-ui-plan.md` section 5.1.
//!
//! Sizes are columns and rows. Text is never wrapped unless asked and is cut at the edge
//! of its box (a renderer draws the `…`). The kinds known so far are `text`, `column`,
//! `row`, `box`, `spacer`, `separator` and `canvas`; any other is drawn as its name in
//! brackets, so a surface from a newer plugin shows what it could not be.

use vyne_protocol::{Element, ModelPage, ModelRow, Node, Value};

use crate::canvas::Canvas;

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
    Frame { title: String, border: Border },
    /// A line along the width of the box, or down its height.
    Rule { across: bool },
    /// A drawing, or what is wrong with it.
    Canvas(Result<Box<Canvas>, String>),
    /// The rows of a list or tree: those of the [`ModelPage`] of this element, which a
    /// renderer finds in the surface and cuts with [`visible`].
    Rows { element: u64, label: String },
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
    (&page.rows[start..end], cursor.and_then(|at| at.checked_sub(start)))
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

fn spans(node: &Node) -> Vec<Span> {
    if let Some(Value::List(list)) = node.attributes.get("spans") {
        return list
            .iter()
            .filter_map(|span| match span {
                Value::List(parts) => match &parts[..] {
                    [Value::Text(text), Value::Text(face)] => Some(Span {
                        text: text.clone(),
                        face: face.clone(),
                    }),
                    [Value::Text(text)] => Some(Span {
                        text: text.clone(),
                        face: String::new(),
                    }),
                    _ => None,
                },
                _ => None,
            })
            .collect();
    }
    vec![Span {
        text: text_of(node, "text").unwrap_or_default().to_owned(),
        face: text_of(node, "face").unwrap_or_default().to_owned(),
    }]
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
    matches!(node.kind.as_str(), "separator" | "canvas" | "box" | "list" | "tree")
}

/// What an element needs, in columns and rows, in a room `across` wide.
fn natural(node: &Node, across: u32, in_row: bool, measure: Measure) -> (u32, u32) {
    match node.kind.as_str() {
        "text" => {
            let width: usize = spans(node).iter().map(|span| measure(&span.text)).sum();
            let width = u32::try_from(width).unwrap_or(u32::MAX);
            if wraps(node) {
                let room = across.max(1);
                (width.min(room), width.div_ceil(room).max(1))
            } else {
                (width, 1)
            }
        }
        "spacer" => {
            let size = number(node, "size", 1);
            if in_row { (size, 0) } else { (0, size) }
        }
        "separator" => {
            if in_row { (1, 0) } else { (0, 1) }
        }
        "canvas" => (0, number(node, "rows", CANVAS_ROWS).max(1)),
        "list" | "tree" => (0, number(node, "rows", LIST_ROWS).max(1)),
        "column" => stacked(node, across, false, measure),
        "row" => stacked(node, across, true, measure),
        "box" => {
            let edge = edge(node);
            let inside = stacked(node, across.saturating_sub(2 * edge), false, measure);
            let title = text_of(node, "title").map_or(0, |title| measure(title) as u32 + 2);
            ((inside.0 + 2 * edge).max(title), inside.1 + 2 * edge)
        }
        // A kind this does not know is drawn as its name in brackets.
        other => (measure(other) as u32 + 2, 1),
    }
}

fn stacked(node: &Node, across: u32, in_row: bool, measure: Measure) -> (u32, u32) {
    let gap = number(node, "gap", 0);
    let (mut main, mut cross, mut count) = (0u32, 0u32, 0u32);
    for child in nodes(node) {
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
            let height = if wraps(node) { height } else { height.min(1) };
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
        "list" | "tree" => put(Paint::Rows {
            element: u64::from(number(node, "id", 0)),
            label: text_of(node, "label").unwrap_or_default().to_owned(),
        }),
        "row" => {
            let gap = number(node, "gap", 0);
            let children: Vec<&Node> = nodes(node).collect();
            let sizes: Vec<(u32, u32)> = children
                .iter()
                .map(|child| natural(child, width, true, measure))
                .collect();
            // A canvas in a row takes the width that the others leave, shared.
            let stretches = |child: &Node| matches!(child.kind.as_str(), "canvas" | "list" | "tree");
            let fixed: u32 = children
                .iter()
                .zip(&sizes)
                .filter(|(child, _)| !stretches(child))
                .map(|(_, size)| size.0)
                .sum();
            let gaps = gap * u32::try_from(children.len()).unwrap_or(0).saturating_sub(1);
            let stretching = u32::try_from(children.iter().filter(|child| stretches(child)).count()).unwrap_or(1);
            let share = width.saturating_sub(fixed + gaps) / stretching.max(1);
            let mut at = x;
            for (child, &(w, h)) in children.iter().zip(&sizes) {
                let w = if stretches(child) { share } else { w };
                let h = if matches!(child.kind.as_str(), "separator" | "box") {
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
            for child in nodes(node) {
                let (w, h) = natural(child, width, false, measure);
                let w = if fills(child) { width } else { w.min(width) };
                let left = match align {
                    "center" => x + (width - w) / 2,
                    "end" => x + width - w,
                    _ => x,
                };
                place(child, (left, at, w, h), measure, out);
                at += h + gap;
            }
        }
        "box" => {
            put(Paint::Frame {
                title: text_of(node, "title").unwrap_or_default().to_owned(),
                border: border(node),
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
        }])),
    }
}

/// Lays `root` out in a room of `columns` by `rows`. What falls outside is left out, and
/// what reaches over the edge is cut to it.
pub fn layout(root: &Node, columns: u32, rows: u32, measure: Measure) -> Vec<Placed> {
    let mut out = Vec::new();
    let (_, height) = natural(root, columns, false, measure);
    place(root, (0, 0, columns, height.min(rows)), measure, &mut out);
    out.retain_mut(|placed| {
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

    fn count(text: &str) -> usize {
        // Two cells for what a terminal would draw wide.
        text.chars().map(|c| if c as u32 > 0x2e80 { 2 } else { 1 }).sum()
    }

    fn node(kind: &str, attributes: &[(&str, Value)], children: Vec<Node>) -> Node {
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

    fn text(words: &str) -> Node {
        node("text", &[("text", Value::Text(words.into()))], vec![])
    }

    fn at(placed: &[Placed], words: &str) -> (u32, u32, u32, u32) {
        let found = placed.iter().find(|p| {
            matches!(&p.paint, Paint::Text(spans) if spans.iter().any(|s| s.text == words))
        });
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
    fn a_box_holds_its_contents_inside_its_border() {
        let title = [("title", Value::Text("Load".into()))];
        let tree = node("box", &title, vec![text("fine")]);
        let placed = layout(&tree, 30, 10, count);
        let frame = Paint::Frame {
            title: "Load".into(),
            border: Border::Line,
        };
        assert_eq!(placed[0].paint, frame);
        assert_eq!((placed[0].width, placed[0].height), (30, 3));
        assert_eq!(at(&placed, "fine"), (1, 1, 4, 1));
    }

    #[test]
    fn wide_characters_count_two_and_the_edge_cuts() {
        let tree = node("column", &[], vec![text("日本語 text")]);
        let placed = layout(&tree, 5, 5, count);
        // Ten cells wanted, five there are.
        assert_eq!(at(&placed, "日本語 text"), (0, 0, 5, 1));
        // Below the room, left out.
        let tall = node("column", &[], (0..9).map(|_| text("x")).collect());
        assert_eq!(layout(&tall, 5, 4, count).len(), 4);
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
    fn a_kind_not_known_is_drawn_as_its_name() {
        let placed = layout(&node("hologram", &[], vec![]), 20, 5, count);
        assert_eq!(at(&placed, "[hologram]"), (0, 0, 20, 1));
    }

    #[test]
    fn a_list_takes_the_width_and_the_rows_it_asks_for_and_shows_the_cursor() {
        let list = node(
            "list",
            &[("id", Value::Integer(7)), ("rows", Value::Integer(3)), ("label", Value::Text("Files".into()))],
            vec![],
        );
        let placed = layout(&node("column", &[], vec![list]), 20, 10, count);
        assert_eq!((placed[0].width, placed[0].height), (20, 3));
        assert_eq!(placed[0].paint, Paint::Rows { element: 7, label: "Files".into() });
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
            rows: ["a", "b", "c", "d", "e"].map(row).to_vec(),
        };
        // The cursor, at the end, is the last row of three shown.
        let (shown, cursor) = visible(&page, 3);
        assert_eq!((shown[0].key.as_str(), cursor), ("c", Some(2)));
        let at_top = ModelPage { cursor: Some(1), ..page };
        let (shown, cursor) = visible(&at_top, 3);
        assert_eq!((shown[0].key.as_str(), cursor), ("a", Some(1)));
    }
}
