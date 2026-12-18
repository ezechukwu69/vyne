//! The graph canvas element: a drawing in data coordinates that a plugin fills with
//! vector primitives, shared by both renderers so they agree on what is drawn.
//!
//! The wire form is a [`Node`] of kind `canvas` (version 1). Data coordinates are
//! integers, since the wire has no floats; a plugin scales (milli-units, say).
//!
//! Attributes: `bounds` = `(xmin ymin xmax ymax)`, `label` (required, read out when the
//! element takes focus). `items` = a list of lists, each starting with a kind and a face
//! name, drawn in order, the later over the earlier:
//!
//! | Item | After kind and face |
//! |---|---|
//! | `line` | `x y x y …` a polyline, two or more points |
//! | `points` | `x y x y …` one dot each |
//! | `rect` | `x0 y0 x1 y1` filled: a bar |
//! | `area` | `baseline x y x y …` filled between the polyline and the baseline |
//! | `text` | `x y "label"` written from that place, on cell boundaries in a terminal |
//! | `axes` | `xticks yticks` rules along the left and bottom edges with that many ticks |
//! | `dashed` | `x y x y …` a dashed polyline; a terminal draws it as a `line` |
//! | `box` | `x0 y0 x1 y1 "fill" width dashed` a rounded box with a border `width` (0 to 4) in the face, filled with the background of the face `fill` (none if empty), its border dashed if `dashed` is 1; a terminal draws its outline |
//!
//! The bounds are inclusive of the box; `y` grows upward as in a chart. `grid` = n, when
//! given, makes n data units a column across and a row up, drawn from the top left of the
//! box and not stretched to it, in a client that paints shapes; a terminal stretches as
//! ever.

use vyne_protocol::{Node, Value};

/// The most items a canvas holds, and the most points in one: a canvas is a picture, not
/// a data store.
pub const MAX_ITEMS: usize = 512;
pub const MAX_POINTS: usize = 4096;
/// The smallest box, in cells, a terminal draws a canvas in; below it, the placeholder.
pub const MIN_COLUMNS: u32 = 8;
pub const MIN_ROWS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Line(Vec<(i64, i64)>),
    Points(Vec<(i64, i64)>),
    Rect(i64, i64, i64, i64),
    Area(i64, Vec<(i64, i64)>),
    Text(i64, i64, String),
    Axes(u32, u32),
    Dashed(Vec<(i64, i64)>),
    Box {
        corners: (i64, i64, i64, i64),
        fill: String,
        width: u32,
        dashed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub face: String,
    pub shape: Shape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    /// `(xmin, ymin, xmax, ymax)`.
    pub bounds: (i64, i64, i64, i64),
    pub label: String,
    pub items: Vec<Item>,
    /// Data units to a column and to a row, or 0 to stretch to the box.
    pub grid: u32,
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Integer(n) => Some(*n),
        _ => None,
    }
}

fn pairs(values: &[Value]) -> Option<Vec<(i64, i64)>> {
    if !values.len().is_multiple_of(2) || values.len() / 2 > MAX_POINTS {
        return None;
    }
    values
        .chunks(2)
        .map(|pair| Some((integer(&pair[0])?, integer(&pair[1])?)))
        .collect()
}

impl Canvas {
    /// Reads a node of kind `canvas`. Anything malformed is an error naming it, so a
    /// plugin sees what it got wrong rather than a blank box.
    pub fn from_node(node: &Node) -> Result<Self, String> {
        if node.kind != "canvas" {
            return Err(format!("not a canvas: {}", node.kind));
        }
        let Some(Value::List(bounds)) = node.attributes.get("bounds") else {
            return Err("canvas needs bounds".into());
        };
        let bounds: Vec<i64> = bounds.iter().filter_map(integer).collect();
        let [x0, y0, x1, y1] = bounds[..] else {
            return Err("bounds are four integers".into());
        };
        if x1 <= x0 || y1 <= y0 {
            return Err("bounds must have a positive width and height".into());
        }
        let label = match node.attributes.get("label") {
            Some(Value::Text(text)) if !text.is_empty() => text.clone(),
            _ => return Err("canvas needs a label".into()),
        };
        let mut items = Vec::new();
        if let Some(Value::List(list)) = node.attributes.get("items") {
            if list.len() > MAX_ITEMS {
                return Err(format!("a canvas holds at most {MAX_ITEMS} items"));
            }
            for item in list {
                items.push(Self::item(item)?);
            }
        }
        let grid = match node.attributes.get("grid") {
            None => 0,
            Some(Value::Integer(n)) if (1..=1000).contains(n) => *n as u32,
            Some(_) => return Err("grid is a whole number from 1 to 1000".into()),
        };
        Ok(Self {
            bounds: (x0, y0, x1, y1),
            label,
            items,
            grid,
        })
    }

    fn item(value: &Value) -> Result<Item, String> {
        let Value::List(parts) = value else {
            return Err("an item is a list".into());
        };
        let [Value::Text(kind), Value::Text(face), rest @ ..] = &parts[..] else {
            return Err("an item starts with its kind and face".into());
        };
        let bad = || format!("bad {kind} item");
        let numbers = || rest.iter().map(integer).collect::<Option<Vec<_>>>();
        let shape = match kind.as_str() {
            "line" => Shape::Line(pairs(rest).filter(|p| p.len() >= 2).ok_or_else(bad)?),
            "points" => Shape::Points(pairs(rest).ok_or_else(bad)?),
            "rect" => match numbers() {
                Some(n) if n.len() == 4 => Shape::Rect(n[0], n[1], n[2], n[3]),
                _ => return Err(bad()),
            },
            "area" => {
                let Some(base) = rest.first().and_then(integer) else {
                    return Err(bad());
                };
                let points = pairs(&rest[1..]).filter(|p| p.len() >= 2);
                Shape::Area(base, points.ok_or_else(bad)?)
            }
            "text" => match rest {
                [x, y, Value::Text(text)] => Shape::Text(
                    integer(x).ok_or_else(bad)?,
                    integer(y).ok_or_else(bad)?,
                    text.clone(),
                ),
                _ => return Err(bad()),
            },
            "axes" => match numbers() {
                Some(n) if n.len() == 2 && n.iter().all(|&t| (0..=64).contains(&t)) => {
                    Shape::Axes(n[0] as u32, n[1] as u32)
                }
                _ => return Err(bad()),
            },
            "dashed" => Shape::Dashed(pairs(rest).filter(|p| p.len() >= 2).ok_or_else(bad)?),
            "box" => match rest {
                [x0, y0, x1, y1, Value::Text(fill), width, dashed] => {
                    let n = [x0, y0, x1, y1, width, dashed]
                        .map(integer)
                        .into_iter()
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(bad)?;
                    if !(0..=4).contains(&n[4]) || !(0..=1).contains(&n[5]) {
                        return Err(bad());
                    }
                    Shape::Box {
                        corners: (n[0], n[1], n[2], n[3]),
                        fill: fill.clone(),
                        width: n[4] as u32,
                        dashed: n[5] == 1,
                    }
                }
                _ => return Err(bad()),
            },
            other => return Err(format!("unknown canvas item {other}")),
        };
        Ok(Item {
            face: face.clone(),
            shape,
        })
    }

    /// Data to a position in a grid `width` by `height` dots, row 0 at the top. Rounds to
    /// the nearest dot; points outside the bounds fall outside the grid.
    fn dot(&self, x: i64, y: i64, width: u32, height: u32) -> (i64, i64) {
        let (x0, y0, x1, y1) = self.bounds;
        let scale = |v: i64, lo: i64, hi: i64, size: u32| -> i64 {
            let span = i128::from(hi) - i128::from(lo);
            let at =
                (i128::from(v) - i128::from(lo)) * i128::from(size.saturating_sub(1)) * 2 + span;
            at.div_euclid(span * 2) as i64
        };
        let column = scale(x, x0, x1, width);
        let row = i64::from(height.saturating_sub(1)) - scale(y, y0, y1, height);
        (column, row)
    }
}

/// A grid of dots, each holding the face of the item that wrote it last, as an index
/// into `faces` plus one (zero is empty). Also the bitmap a graphics protocol draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub faces: Vec<String>,
    pub dots: Vec<u16>,
    /// Texts to write over it, as (dot column, dot row, text, face index plus one).
    pub texts: Vec<(i64, i64, String, u16)>,
    /// Whether the dot came of a filled shape, which tells a bar from a line.
    pub filled: Vec<bool>,
}

impl Raster {
    fn set(&mut self, column: i64, row: i64, face: u16, filled: bool) {
        if column < 0 || row < 0 || column >= i64::from(self.width) || row >= i64::from(self.height)
        {
            return;
        }
        let at = (row as usize) * self.width as usize + column as usize;
        self.dots[at] = face;
        self.filled[at] = filled;
    }

    pub fn at(&self, column: u32, row: u32) -> u16 {
        self.dots[(row * self.width + column) as usize]
    }

    fn solid(&self, column: u32, row: u32) -> bool {
        self.at(column, row) != 0 && self.filled[(row * self.width + column) as usize]
    }
}

/// Draws the canvas into a grid of `width` by `height` dots.
pub fn rasterise(canvas: &Canvas, width: u32, height: u32) -> Raster {
    let mut raster = Raster {
        width,
        height,
        faces: Vec::new(),
        dots: vec![0; (width * height) as usize],
        texts: Vec::new(),
        filled: vec![false; (width * height) as usize],
    };
    if width == 0 || height == 0 {
        return raster;
    }
    let (right, bottom) = (i64::from(width) - 1, i64::from(height) - 1);
    for item in &canvas.items {
        let face = match raster.faces.iter().position(|f| *f == item.face) {
            Some(at) => at as u16 + 1,
            None => {
                raster.faces.push(item.face.clone());
                raster.faces.len() as u16
            }
        };
        let dot = |&(x, y): &(i64, i64)| canvas.dot(x, y, width, height);
        match &item.shape {
            Shape::Line(points) | Shape::Dashed(points) => {
                for pair in points.windows(2) {
                    segment(&mut raster, dot(&pair[0]), dot(&pair[1]), face);
                }
            }
            Shape::Points(points) => {
                for point in points {
                    let (c, r) = dot(point);
                    raster.set(c, r, face, false);
                }
            }
            Shape::Rect(x0, y0, x1, y1) => {
                let (ca, ra) = canvas.dot(*x0.min(x1), *y0.max(y1), width, height);
                let (cb, rb) = canvas.dot(*x0.max(x1), *y0.min(y1), width, height);
                for row in ra.max(0)..=rb.min(bottom) {
                    for column in ca.max(0)..=cb.min(right) {
                        raster.set(column, row, face, true);
                    }
                }
            }
            Shape::Area(base, points) => {
                let (_, base_row) = canvas.dot(canvas.bounds.0, *base, width, height);
                let dots: Vec<_> = points.iter().map(dot).collect();
                for pair in dots.windows(2) {
                    let ((c0, r0), (c1, r1)) = (pair[0], pair[1]);
                    for column in c0.min(c1).max(0)..=c0.max(c1).min(right) {
                        let row = if c1 == c0 {
                            r0
                        } else {
                            r0 + (r1 - r0) * (column - c0) / (c1 - c0)
                        };
                        for r in row.min(base_row).max(0)..=row.max(base_row).min(bottom) {
                            raster.set(column, r, face, true);
                        }
                    }
                }
            }
            Shape::Box {
                corners: (x0, y0, x1, y1),
                ..
            } => {
                let corners = [(*x0, *y0), (*x1, *y0), (*x1, *y1), (*x0, *y1), (*x0, *y0)];
                for pair in corners.windows(2) {
                    segment(&mut raster, dot(&pair[0]), dot(&pair[1]), face);
                }
            }
            Shape::Text(x, y, text) => {
                let (c, r) = canvas.dot(*x, *y, width, height);
                raster.texts.push((c, r, text.clone(), face));
            }
            Shape::Axes(xticks, yticks) => {
                for column in 0..=right {
                    raster.set(column, bottom, face, false);
                }
                for row in 0..=bottom {
                    raster.set(0, row, face, false);
                }
                for tick in 0..=*xticks {
                    let column = right * i64::from(tick) / i64::from((*xticks).max(1));
                    raster.set(column, bottom - 1, face, false);
                }
                for tick in 0..=*yticks {
                    let row = bottom * i64::from(tick) / i64::from((*yticks).max(1));
                    raster.set(1, row, face, false);
                }
            }
        }
    }
    raster
}

/// Bresenham: every dot between two, ends included. Dots off the grid are skipped, and
/// the walk is cut at a bound so a far-off point costs little.
fn segment(raster: &mut Raster, from: (i64, i64), to: (i64, i64), face: u16) {
    let (mut x, mut y) = from;
    let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
    let sx = if to.0 < x { -1 } else { 1 };
    let sy = if to.1 < y { -1 } else { 1 };
    let mut error = dx + dy;
    for _ in 0..=(dx.max(-dy)).min(1 << 20) {
        raster.set(x, y, face, false);
        if (x, y) == to {
            break;
        }
        let double = 2 * error;
        if double >= dy {
            error += dy;
            x += sx;
        }
        if double <= dx {
            error += dx;
            y += sy;
        }
    }
}

/// One cell of a terminal drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub ch: char,
    /// The face of what wrote the cell last, or empty for a blank cell.
    pub face: String,
}

/// The bit of U+2800 each dot of a braille cell sets, by column and row of the dot.
const BRAILLE: [[u32; 4]; 2] = [[0, 1, 2, 6], [3, 4, 5, 7]];

/// Braille cells (2×4 dots each) with block characters for bars, one face a cell with the
/// last writer winning, and text labels on cell boundaries. `None` when the box is too
/// small to draw in: the caller shows the placeholder.
pub fn braille(canvas: &Canvas, columns: u32, rows: u32) -> Option<Vec<Vec<Glyph>>> {
    if columns < MIN_COLUMNS || rows < MIN_ROWS {
        return None;
    }
    let raster = rasterise(canvas, columns * 2, rows * 4);
    let mut grid = Vec::with_capacity(rows as usize);
    for row in 0..rows {
        let mut line = Vec::with_capacity(columns as usize);
        for column in 0..columns {
            let (mut bits, mut face) = (0u32, 0u16);
            for dx in 0..2 {
                for dy in 0..4 {
                    let at = raster.at(column * 2 + dx, row * 4 + dy);
                    if at != 0 {
                        bits |= 1 << BRAILLE[dx as usize][dy as usize];
                        face = at;
                    }
                }
            }
            // A bar fills the lower rows of a cell, and nothing above: a block says so.
            let lower = (0..=4u32)
                .take_while(|&k| {
                    k == 0
                        || (4 - k..4)
                            .all(|dy| (0..2).all(|dx| raster.solid(column * 2 + dx, row * 4 + dy)))
                })
                .last()
                .unwrap_or(0);
            let above_clear = (0..4 - lower)
                .all(|dy| (0..2).all(|dx| raster.at(column * 2 + dx, row * 4 + dy) == 0));
            let ch = match (lower, above_clear) {
                (4, _) => '█',
                (3, true) => '▆',
                (2, true) => '▄',
                (1, true) => '▂',
                _ if bits != 0 => char::from_u32(0x2800 + bits).unwrap_or(' '),
                _ => ' ',
            };
            line.push(Glyph {
                ch,
                face: match face {
                    0 => String::new(),
                    f => raster.faces[f as usize - 1].clone(),
                },
            });
        }
        grid.push(line);
    }
    for (column, row, text, face) in &raster.texts {
        let cell_row = row / 4;
        if !(0..i64::from(rows)).contains(&cell_row) {
            continue;
        }
        for (offset, ch) in text.chars().enumerate() {
            let at = column / 2 + offset as i64;
            if (0..i64::from(columns)).contains(&at) {
                grid[cell_row as usize][at as usize] = Glyph {
                    ch,
                    face: raster.faces[*face as usize - 1].clone(),
                };
            }
        }
    }
    Some(grid)
}

/// The text labels of the canvas as a terminal writes them over a picture: (column, row,
/// text, face), counted in cells of a box `columns` by `rows`.
pub fn labels(canvas: &Canvas, columns: u32, rows: u32) -> Vec<(u32, u32, String, String)> {
    let raster = rasterise(canvas, columns * 2, rows * 4);
    raster
        .texts
        .iter()
        .filter(|(column, row, ..)| *column >= 0 && *row >= 0)
        .map(|(column, row, text, face)| {
            (
                (column / 2) as u32,
                (row / 4) as u32,
                text.clone(),
                raster.faces[*face as usize - 1].clone(),
            )
        })
        .filter(|(column, row, ..)| *column < columns && *row < rows)
        .collect()
}

/// The bitmap for a graphics protocol: RGBA, `width` by `height`, transparent where
/// nothing is drawn. `colour` gives a face's `0xRRGGBB`. Text is left to the terminal's
/// own cells, drawn over the image.
pub fn rgba(canvas: &Canvas, width: u32, height: u32, colour: &dyn Fn(&str) -> u32) -> Vec<u8> {
    let raster = rasterise(canvas, width, height);
    let mut bytes = vec![0u8; (width * height * 4) as usize];
    for (at, &face) in raster.dots.iter().enumerate() {
        if face != 0 {
            let rgb = colour(&raster.faces[face as usize - 1]);
            bytes[at * 4..at * 4 + 4].copy_from_slice(&[
                (rgb >> 16) as u8,
                (rgb >> 8) as u8,
                rgb as u8,
                255,
            ]);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn text(s: &str) -> Value {
        Value::Text(s.into())
    }
    fn n(v: i64) -> Value {
        Value::Integer(v)
    }
    fn node(items: Vec<Value>) -> Node {
        Node {
            kind: "canvas".into(),
            version: 1,
            attributes: BTreeMap::from([
                ("bounds".into(), Value::List(vec![n(0), n(0), n(10), n(10)])),
                ("label".into(), text("usage")),
                ("items".into(), Value::List(items)),
            ]),
            children: Vec::new(),
        }
    }

    #[test]
    fn malformed_canvases_say_what_is_wrong() {
        let mut bare = node(vec![]);
        bare.attributes.remove("label");
        assert!(Canvas::from_node(&bare).unwrap_err().contains("label"));
        let bad = node(vec![Value::List(vec![text("line"), text("f"), n(1)])]);
        assert!(Canvas::from_node(&bad).unwrap_err().contains("line"));
        let unknown = node(vec![Value::List(vec![text("blob"), text("f")])]);
        assert!(Canvas::from_node(&unknown).unwrap_err().contains("blob"));
    }

    #[test]
    fn a_line_reaches_both_ends_and_the_last_writer_wins() {
        let line = |face: &str, y: i64| {
            Value::List(vec![text("line"), text(face), n(0), n(y), n(10), n(y)])
        };
        let canvas = Canvas::from_node(&node(vec![line("a", 5), line("b", 5)])).unwrap();
        let raster = rasterise(&canvas, 11, 11);
        // y = 5 of 0..10 in 11 dots is the middle row, from the first column to the last.
        assert_eq!(raster.faces, ["a", "b"]);
        assert_eq!(raster.at(0, 5), 2);
        assert_eq!(raster.at(10, 5), 2);
        assert_eq!(raster.at(5, 4), 0);
    }

    #[test]
    fn braille_cells_hold_dots_and_bars_become_blocks() {
        let bar = Value::List(vec![text("rect"), text("bar"), n(0), n(0), n(10), n(10)]);
        let label = Value::List(vec![text("text"), text("t"), n(0), n(10), text("ab")]);
        let canvas = Canvas::from_node(&node(vec![bar, label])).unwrap();
        let grid = braille(&canvas, 10, 4).unwrap();
        assert_eq!(grid[3][5].ch, '█');
        assert_eq!(grid[3][5].face, "bar");
        // The text is written from its cell, over the bar.
        assert_eq!((grid[0][0].ch, grid[0][1].ch), ('a', 'b'));
        let dots = Canvas::from_node(&node(vec![Value::List(vec![
            text("points"),
            text("p"),
            n(0),
            n(10),
        ])]))
        .unwrap();
        // The top left dot of the top left cell is braille dot 1.
        assert_eq!(braille(&dots, 10, 4).unwrap()[0][0].ch, '\u{2801}');
    }

    #[test]
    fn boxes_and_dashes_are_read_and_a_terminal_draws_their_lines() {
        let boxed = Value::List(vec![
            text("box"),
            text("border"),
            n(0),
            n(0),
            n(10),
            n(10),
            text("raised"),
            n(2),
            n(1),
        ]);
        let dashed = Value::List(vec![text("dashed"), text("d"), n(0), n(5), n(10), n(5)]);
        let mut wire = node(vec![boxed, dashed]);
        wire.attributes.insert("grid".into(), n(10));
        let canvas = Canvas::from_node(&wire).unwrap();
        assert_eq!(canvas.grid, 10);
        assert_eq!(
            canvas.items[0].shape,
            Shape::Box {
                corners: (0, 0, 10, 10),
                fill: "raised".into(),
                width: 2,
                dashed: true
            }
        );
        let raster = rasterise(&canvas, 11, 11);
        // The box's outline, not its inside; the dashed line drawn whole.
        assert_eq!(raster.at(0, 0), 1);
        assert_eq!(raster.at(10, 10), 1);
        assert_eq!(raster.at(3, 3), 0);
        assert_eq!(raster.at(3, 5), 2);
        let bad = node(vec![Value::List(vec![
            text("box"),
            text("b"),
            n(0),
            n(0),
            n(1),
            n(1),
            text(""),
            n(9),
            n(0),
        ])]);
        assert!(Canvas::from_node(&bad).unwrap_err().contains("box"));
    }

    #[test]
    fn a_box_too_small_gets_no_drawing() {
        let canvas = Canvas::from_node(&node(vec![])).unwrap();
        assert!(braille(&canvas, MIN_COLUMNS - 1, 10).is_none());
        assert!(braille(&canvas, 20, MIN_ROWS - 1).is_none());
    }

    #[test]
    fn a_bitmap_is_transparent_where_nothing_is_drawn() {
        let points = Value::List(vec![text("points"), text("p"), n(0), n(0)]);
        let canvas = Canvas::from_node(&node(vec![points])).unwrap();
        let bytes = rgba(&canvas, 4, 4, &|_| 0x112233);
        // The bottom left dot.
        assert_eq!(
            &bytes[(3 * 4) * 4..(3 * 4) * 4 + 4],
            [0x11, 0x22, 0x33, 255]
        );
        assert_eq!(&bytes[0..4], [0, 0, 0, 0]);
    }
}
