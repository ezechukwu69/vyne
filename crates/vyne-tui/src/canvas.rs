//! The graph canvas in a terminal, in three tiers, the first that the terminal allows:
//!
//! 1. [`Mode::Kitty`]: a bitmap sent with the Kitty graphics protocol, drawn under the
//!    text of the cells, which still hold the labels.
//! 2. [`Mode::Braille`]: Unicode braille cells (2×4 dots each) and block characters for
//!    bars, one colour a cell. Works on any terminal that draws Unicode.
//! 3. [`Mode::Text`]: one line of text naming the canvas, for a terminal that draws
//!    neither and for a box too small for a picture.
//!
//! No sixel. The mode is found from the environment, or set with `VYNE_CANVAS`
//! (`kitty`, `braille`, `text`, or `auto`).

use vyne_client::canvas::{self, Canvas};

use crate::grid::{Grid, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Kitty,
    Braille,
    Text,
}

impl Mode {
    /// The mode `name` asks for, or none for `auto` and anything unknown.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "kitty" => Some(Self::Kitty),
            "braille" => Some(Self::Braille),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    /// What the environment allows. Graphics are claimed only by terminals known to
    /// draw them, and never inside a multiplexer, which would swallow the sequences.
    pub fn detect(env: &dyn Fn(&str) -> Option<String>) -> Self {
        if let Some(mode) = env("VYNE_CANVAS").and_then(|name| Self::named(&name)) {
            return mode;
        }
        let term = env("TERM").unwrap_or_default();
        if term == "dumb" || term == "linux" {
            return Self::Text;
        }
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .find_map(|name| env(name).filter(|value| !value.is_empty()))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !(locale.contains("utf-8") || locale.contains("utf8")) {
            return Self::Text;
        }
        let multiplexed = env("TMUX").is_some() || term.starts_with("screen");
        let program = env("TERM_PROGRAM").unwrap_or_default();
        let graphics = term == "xterm-kitty"
            || term == "xterm-ghostty"
            || env("KITTY_WINDOW_ID").is_some()
            || matches!(program.as_str(), "ghostty" | "WezTerm");
        if graphics && !multiplexed {
            Self::Kitty
        } else {
            Self::Braille
        }
    }
}

/// A bitmap for the terminal to put under the cells of a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub x: usize,
    pub y: usize,
    pub columns: usize,
    pub rows: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// A PNG file, which the terminal decodes, in place of `rgba`.
    pub png: Option<std::sync::Arc<Vec<u8>>>,
}

/// The most pixels a bitmap has on a side: the terminal scales it to the box, and a
/// picture sent on every change must stay small.
const MAX_WIDTH: u32 = 640;
const MAX_HEIGHT: u32 = 320;

/// The text a canvas is replaced by where it cannot be drawn.
pub fn placeholder(canvas: &Canvas) -> String {
    format!("[graph: {}]", canvas.label)
}

/// Draws `canvas` in the box of `columns` by `rows` cells at (`x`, `y`), in the cells of
/// `grid`. `style` gives the look of a face. A bitmap to send after the cells is returned
/// in kitty mode.
pub fn paint(
    grid: &mut Grid,
    (x, y, columns, rows): (usize, usize, usize, usize),
    canvas: &Canvas,
    mode: Mode,
    style: &dyn Fn(&str) -> Style,
) -> Option<Image> {
    let blank = style("");
    grid.fill(x, y, columns, rows, blank);
    let (c, r) = (columns as u32, rows as u32);
    let drawing = match mode {
        Mode::Text => None,
        _ if c < canvas::MIN_COLUMNS || r < canvas::MIN_ROWS => None,
        Mode::Braille => canvas::braille(canvas, c, r),
        Mode::Kitty => Some(Vec::new()),
    };
    let Some(cells) = drawing else {
        grid.put(x, y, &placeholder(canvas), style("muted"), 0, x + columns);
        return None;
    };
    match mode {
        Mode::Kitty => {
            for (column, row, text, face) in canvas::labels(canvas, c, r) {
                let at = x + column as usize;
                grid.put(at, y + row as usize, &text, style(&face), 0, x + columns);
            }
            let (width, height) = ((c * 8).min(MAX_WIDTH), (r * 16).min(MAX_HEIGHT));
            let colour = |face: &str| style(face).foreground.unwrap_or(0xcccccc);
            Some(Image {
                x,
                y,
                columns,
                rows,
                width,
                height,
                rgba: canvas::rgba(canvas, width, height, &colour),
                png: None,
            })
        }
        _ => {
            for (row, line) in cells.iter().enumerate() {
                for (column, glyph) in line.iter().enumerate() {
                    if glyph.ch != ' ' {
                        let mut text = [0u8; 4];
                        let text = glyph.ch.encode_utf8(&mut text);
                        grid.put(
                            x + column,
                            y + row,
                            text,
                            style(&glyph.face),
                            0,
                            x + columns,
                        );
                    }
                }
            }
            None
        }
    }
}

/// The sequences that put `image` in its box, with `id` so that it can be replaced. The
/// cursor is saved and put back, and the picture goes under the text (`z=-1`) without
/// moving the cursor. Payload is chunked as the protocol requires.
pub fn kitty_place(image: &Image, id: u32) -> String {
    let encoded = crate::base64(image.png.as_deref().unwrap_or(&image.rgba));
    // A PNG says its own size; a bitmap of pixels is told it.
    let format = if image.png.is_some() {
        "f=100".to_owned()
    } else {
        format!("f=32,s={},v={}", image.width, image.height)
    };
    let mut out = format!("\x1b7\x1b[{};{}H", image.y + 1, image.x + 1);
    let mut chunks = encoded.as_bytes().chunks(4096).peekable();
    let mut first = true;
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        let body = std::str::from_utf8(chunk).unwrap_or_default();
        if first {
            out.push_str(&format!(
                "\x1b_Ga=T,{format},c={},r={},i={id},z=-1,C=1,q=2,m={more};{body}\x1b\\",
                image.columns, image.rows
            ));
            first = false;
        } else {
            out.push_str(&format!("\x1b_Gm={more};{body}\x1b\\"));
        }
    }
    out.push_str("\x1b8");
    out
}

/// The box in cells that a picture of this many pixels fills in a room of `columns` by
/// `rows`, keeping its shape (a cell is taken to be 8 by 16 pixels) and never drawn
/// larger than it is, and where in the room it starts so that it is centred.
pub fn fitted(
    (width, height): (u32, u32),
    (columns, rows): (usize, usize),
) -> (usize, usize, usize, usize) {
    let (cw, ch) = (f64::from(width) / 8.0, f64::from(height) / 16.0);
    let scale = (columns as f64 / cw).min(rows as f64 / ch).min(1.0);
    let c = ((cw * scale).ceil() as usize).clamp(1, columns.max(1));
    let r = ((ch * scale).ceil() as usize).clamp(1, rows.max(1));
    (
        (columns - c.min(columns)) / 2,
        (rows - r.min(rows)) / 2,
        c,
        r,
    )
}

/// Draws the picture at `path` in the box at (`x`, `y`) of `columns` by `rows`: sent
/// with the Kitty protocol if the mode allows and the file is a PNG that is not too big,
/// else written as lines that say what it is and why it is not drawn.
pub fn paint_picture(
    grid: &mut Grid,
    (x, y, columns, rows): (usize, usize, usize, usize),
    (path, label): (&str, &str),
    mode: Mode,
    style: &dyn Fn(&str) -> Style,
) -> Option<Image> {
    grid.fill(x, y, columns, rows, style(""));
    let found = vyne_client::image::probe(std::path::Path::new(path));
    let sent = match (&found, mode) {
        (Ok(info), Mode::Kitty) => vyne_client::image::png_for_terminal(std::path::Path::new(path))
            .map(|png| (png, (info.width, info.height))),
        (Ok(_), _) => Err("this terminal does not draw pictures".to_owned()),
        (Err(why), _) => Err(why.clone()),
    };
    match sent {
        Ok((png, pixels)) if columns >= 2 && rows >= 1 => {
            let (dx, dy, c, r) = fitted(pixels, (columns, rows));
            Some(Image {
                x: x + dx,
                y: y + dy,
                columns: c,
                rows: r,
                width: pixels.0,
                height: pixels.1,
                rgba: Vec::new(),
                png: Some(png),
            })
        }
        other => {
            let why = other.err().unwrap_or_default();
            let name = std::path::Path::new(path)
                .file_name()
                .map_or(path.to_owned(), |n| n.to_string_lossy().into_owned());
            let lines = [
                format!("[picture: {label}]"),
                match &found {
                    Ok(info) => format!("{name}: {}", info.describe()),
                    Err(_) => name,
                },
                why,
            ];
            for (n, line) in lines.iter().enumerate().take(rows) {
                grid.put(
                    x,
                    y + n,
                    line,
                    style(if n == 0 { "" } else { "muted" }),
                    0,
                    x + columns,
                );
            }
            None
        }
    }
}

/// Removes every picture put on the screen.
pub fn kitty_clear() -> &'static str {
    "\x1b_Ga=d,d=A,q=2\x1b\\"
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picture_keeps_its_shape_and_is_centred() {
        // 160 by 160 pixels is 20 by 10 cells, centred in 40 by 20.
        assert_eq!(super::fitted((160, 160), (40, 20)), (10, 5, 20, 10));
        // Too big for the room: scaled down to the width, half as many rows as wide.
        assert_eq!(super::fitted((1600, 1600), (40, 40)), (0, 10, 40, 20));
        // Never made larger than it is.
        assert_eq!(super::fitted((8, 16), (40, 20)), (19, 9, 1, 1));
    }

    use std::collections::BTreeMap;

    use vyne_protocol::{Node, Value};

    use super::*;

    fn canvas() -> Canvas {
        let list = |parts: Vec<Value>| Value::List(parts);
        let t = |s: &str| Value::Text(s.into());
        let n = Value::Integer;
        Canvas::from_node(&Node {
            kind: "canvas".into(),
            version: 1,
            attributes: BTreeMap::from([
                ("bounds".into(), list(vec![n(0), n(0), n(10), n(10)])),
                ("label".into(), t("cpu")),
                (
                    "items".into(),
                    list(vec![
                        list(vec![t("rect"), t("bar"), n(0), n(0), n(10), n(5)]),
                        list(vec![t("text"), t("label"), n(0), n(10), t("cpu")]),
                    ]),
                ),
            ]),
            children: Vec::new(),
        })
        .unwrap()
    }

    fn plain(_: &str) -> Style {
        Style::default()
    }

    #[test]
    fn braille_draws_bars_and_labels_in_cells() {
        let mut grid = Grid::new(12, 6);
        let image = paint(&mut grid, (1, 1, 10, 4), &canvas(), Mode::Braille, &plain);
        assert!(image.is_none());
        assert_eq!(grid.text(1).trim(), "cpu");
        // The lower half of the box is a bar, drawn as blocks.
        assert!(grid.text(4).contains('█'));
    }

    #[test]
    fn a_box_too_small_or_a_text_terminal_gets_the_placeholder() {
        for (mode, size) in [
            (Mode::Braille, (4, 2)),
            (Mode::Text, (20, 5)),
            (Mode::Kitty, (4, 2)),
        ] {
            let mut grid = Grid::new(24, 8);
            let image = paint(&mut grid, (0, 0, size.0, size.1), &canvas(), mode, &plain);
            assert!(image.is_none());
            assert!(
                grid.text(0)
                    .starts_with("[graph: cpu]".get(..size.0.min(12)).unwrap())
            );
        }
    }

    #[test]
    fn kitty_sends_a_bitmap_and_leaves_the_labels_to_the_cells() {
        let mut grid = Grid::new(12, 6);
        let image = paint(&mut grid, (1, 1, 10, 4), &canvas(), Mode::Kitty, &plain).unwrap();
        assert_eq!((image.width, image.height), (80, 64));
        assert_eq!(image.rgba.len(), 80 * 64 * 4);
        assert_eq!(grid.text(1).trim(), "cpu");
        let sent = kitty_place(&image, 7);
        assert!(sent.starts_with("\x1b7\x1b[2;2H\x1b_Ga=T,f=32,s=80,v=64,c=10,r=4,i=7,z=-1"));
        assert!(sent.ends_with("\x1b\\\x1b8"));
        // Long payloads continue in chunks that end with m=0.
        assert!(sent.contains("\x1b_Gm=1;") && sent.contains("m=0;"));
    }

    #[test]
    fn the_mode_follows_the_terminal() {
        fn with(pairs: &[(&str, &str)]) -> Mode {
            Mode::detect(&|name| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        }
        let utf8 = ("LANG", "en_GB.UTF-8");
        assert_eq!(with(&[utf8, ("TERM", "xterm-kitty")]), Mode::Kitty);
        assert_eq!(
            with(&[utf8, ("TERM", "xterm-kitty"), ("TMUX", "1")]),
            Mode::Braille
        );
        assert_eq!(with(&[utf8, ("TERM", "xterm-256color")]), Mode::Braille);
        assert_eq!(with(&[("TERM", "xterm-256color")]), Mode::Text);
        assert_eq!(with(&[utf8, ("TERM", "linux")]), Mode::Text);
        assert_eq!(
            with(&[utf8, ("TERM", "xterm"), ("VYNE_CANVAS", "kitty")]),
            Mode::Kitty
        );
    }
}
