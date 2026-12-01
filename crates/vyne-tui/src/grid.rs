//! The screen as a grid of cells, and the bytes that bring a terminal from one grid
//! to the next.
//!
//! Text reaches the terminal only through [`Grid::put`], which turns what could
//! command the terminal into harmless characters: buffer names, messages and
//! candidates come from the server, and a terminal executes escape sequences. The
//! only escape sequences written are those [`Grid::changes`] makes itself.

use std::fmt::Write as _;

use unicode_width::UnicodeWidthChar;
use vyne_client::status::printable;

use crate::colour::Depth;

/// How a cell looks. Colours are RGB; none is the terminal's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub reverse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub character: char,
    /// The second column of a wide character, which has no character of its own.
    pub tail: bool,
    pub style: Style,
}

impl Cell {
    const BLANK: Self = Self {
        character: ' ',
        tail: false,
        style: Style {
            foreground: None,
            background: None,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            reverse: false,
        },
    };
}

/// Where the terminal's own cursor is to be, and what it looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub x: usize,
    pub y: usize,
    /// The number of the DECSCUSR sequence: 2 a block, 4 an underline, 6 a bar.
    pub shape: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
}

/// What may be written to a terminal of a character: nothing that commands it.
fn harmless(text: &str) -> String {
    // Controls become U+FFFD, except tab, which has no place in a cell.
    printable(text)
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .collect()
}

impl Grid {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::BLANK; width * height],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn cell(&self, x: usize, y: usize) -> Option<&Cell> {
        (x < self.width && y < self.height).then(|| &self.cells[y * self.width + x])
    }

    /// A row's characters, wide ones once. For tests and for looking at.
    pub fn text(&self, y: usize) -> String {
        let row = &self.cells[y * self.width..(y + 1) * self.width];
        row.iter()
            .filter(|c| !c.tail)
            .map(|c| c.character)
            .collect()
    }

    /// Every row, trimmed of the spaces at its end, one to a line.
    pub fn screen(&self) -> String {
        let rows = (0..self.height).map(|y| self.text(y).trim_end().to_owned());
        rows.collect::<Vec<_>>().join("\n")
    }

    /// Makes room for `width` columns of `height` rows, forgetting what was drawn.
    pub fn resize(&mut self, width: usize, height: usize) {
        *self = Self::new(width, height);
    }

    /// Blanks a rectangle in a style, as much of it as there is.
    pub fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, style: Style) {
        for y in y..(y + height).min(self.height) {
            for x in x..(x + width).min(self.width) {
                self.clear(x, y);
                self.cells[y * self.width + x] = Cell {
                    style,
                    ..Cell::BLANK
                };
            }
        }
    }

    /// Takes a place so that half of a wide character is not left in a neighbour.
    fn clear(&mut self, x: usize, y: usize) {
        let at = y * self.width + x;
        if self.cells[at].tail && x > 0 {
            self.cells[at - 1] = Cell::BLANK;
        }
        let head = self.cells.get(at + 1).is_some_and(|next| next.tail);
        if head && x + 1 < self.width {
            self.cells[at + 1] = Cell::BLANK;
        }
    }

    /// Writes `text` from column `x` of a row, leaving out its first `skip` columns
    /// and stopping before column `limit`. Returns the column after what was written.
    pub fn put(
        &mut self,
        x: usize,
        y: usize,
        text: &str,
        style: Style,
        skip: usize,
        limit: usize,
    ) -> usize {
        let limit = limit.min(self.width);
        if y >= self.height {
            return x;
        }
        let (mut x, mut passed) = (x, 0);
        for c in harmless(text).chars() {
            let wide = c.width().unwrap_or(0);
            // Nothing that takes no room is drawn: a combining mark would need its
            // base's cell to be a string.
            if wide == 0 {
                continue;
            }
            if passed < skip {
                passed += wide;
                // A wide character cut by the edge leaves a space of what shows.
                if passed > skip && x < limit {
                    self.set(x, y, ' ', style, false);
                    x += 1;
                }
                continue;
            }
            if x + wide > limit {
                break;
            }
            self.set(x, y, c, style, false);
            if wide == 2 {
                self.set(x + 1, y, ' ', style, true);
            }
            x += wide;
        }
        x
    }

    fn set(&mut self, x: usize, y: usize, character: char, style: Style, tail: bool) {
        self.clear(x, y);
        self.cells[y * self.width + x] = Cell {
            character,
            tail,
            style,
        };
    }

    /// Gives the cells of a rectangle the style, whatever they hold.
    pub fn paint(&mut self, x: usize, y: usize, width: usize, style: impl Fn(Style) -> Style) {
        if y >= self.height {
            return;
        }
        for x in x..(x + width).min(self.width) {
            let cell = &mut self.cells[y * self.width + x];
            cell.style = style(cell.style);
        }
    }

    /// The bytes that turn what a terminal shows, `before`, into this: only the cells
    /// that differ, or every one if `before` is none or another size. Empty if
    /// nothing changed and the cursor stays.
    pub fn changes(
        &self,
        before: Option<&Self>,
        depth: Depth,
        cursor: Option<Cursor>,
        before_cursor: Option<Cursor>,
    ) -> String {
        let before =
            before.filter(|before| (before.width, before.height) == (self.width, self.height));
        let mut out = String::new();
        let mut at_style: Option<Style> = None;
        // Where the terminal's cursor is after what was written, if known.
        let mut at: Option<(usize, usize)> = None;
        for y in 0..self.height {
            let row = &self.cells[y * self.width..(y + 1) * self.width];
            let old = before.map(|before| &before.cells[y * self.width..(y + 1) * self.width]);
            let mut changed: Vec<bool> = (0..self.width)
                .map(|x| old.is_none_or(|old| old[x] != row[x]))
                .collect();
            // A wide character is written whole.
            for x in 1..self.width {
                if row[x].tail && changed[x] {
                    changed[x - 1] = true;
                }
                if row[x].tail && changed[x - 1] {
                    changed[x] = true;
                }
            }
            for x in 0..self.width {
                if !changed[x] || row[x].tail {
                    continue;
                }
                if at != Some((x, y)) {
                    let _ = write!(out, "\x1b[{};{}H", y + 1, x + 1);
                }
                if at_style != Some(row[x].style) {
                    out.push_str(&sgr(row[x].style, depth));
                    at_style = Some(row[x].style);
                }
                out.push(row[x].character);
                let wide = 1 + usize::from(row.get(x + 1).is_some_and(|next| next.tail));
                // The cursor stays where it is when a character fills the last
                // column, which is not where the next goes.
                at = (x + wide < self.width).then_some((x + wide, y));
            }
        }
        if out.is_empty() && cursor == before_cursor {
            return out;
        }
        if at_style.is_some() {
            out.push_str("\x1b[0m");
        }
        let mut frame = String::from("\x1b[?2026h\x1b[?25l");
        frame.push_str(&out);
        if let Some(Cursor { x, y, shape }) = cursor {
            let _ = write!(frame, "\x1b[{};{}H\x1b[{shape} q\x1b[?25h", y + 1, x + 1);
        }
        frame.push_str("\x1b[?2026l");
        frame
    }
}

/// The sequence that sets a style from nothing.
fn sgr(style: Style, depth: Depth) -> String {
    let mut parts = vec!["0".to_owned()];
    let flags = [
        (style.bold, "1"),
        (style.italic, "3"),
        (style.underline, "4"),
        (style.reverse, "7"),
        (style.strikethrough, "9"),
    ];
    parts.extend(
        flags
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, code)| (*code).to_owned()),
    );
    parts.extend(style.foreground.and_then(|rgb| depth.sgr(rgb, false)));
    parts.extend(style.background.and_then(|rgb| depth.sgr(rgb, true)));
    format!("\x1b[{}m", parts.join(";"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Style = Style {
        foreground: None,
        background: None,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        reverse: false,
    };

    #[test]
    fn what_could_command_a_terminal_is_written_harmless() {
        let mut grid = Grid::new(30, 1);
        // A clear-screen, a title set by OSC and a bell, as a buffer name could hold.
        let name = "a\x1b[2Jb\x1b]0;owned\x07c\u{9b}d\te";
        grid.put(0, 0, name, PLAIN, 0, 30);
        let drawn = grid.text(0);
        assert!(!drawn.chars().any(|c| c.is_control()), "{drawn:?}");
        assert!(drawn.starts_with("a\u{fffd}[2Jb"), "{drawn:?}");
        // And what is written out holds no sequence but our own.
        let bytes = grid.changes(None, Depth::True, None, None);
        assert!(!bytes.contains("owned\x07"));
        assert_eq!(
            bytes.matches('\x1b').count(),
            bytes.matches("\x1b[").count()
        );
        assert!(!bytes.contains('\x07') && !bytes.contains('\u{9b}'));
        assert!(!bytes.contains("\x1b]") && !bytes.contains("\x1b[2J"));
    }

    #[test]
    fn wide_characters_take_two_cells_and_are_never_cut_in_half() {
        let mut grid = Grid::new(6, 1);
        let end = grid.put(0, 0, "a日本b", PLAIN, 0, 6);
        assert_eq!(end, 6);
        assert_eq!(grid.text(0), "a日本b");
        // One that does not fit is left out.
        let mut grid = Grid::new(4, 1);
        assert_eq!(grid.put(0, 0, "a日本", PLAIN, 0, 4), 3);
        assert_eq!(grid.text(0), "a日 ");
        // Writing over half of one blanks the other half.
        let mut grid = Grid::new(4, 1);
        grid.put(0, 0, "日日", PLAIN, 0, 4);
        grid.put(1, 0, "x", PLAIN, 0, 4);
        assert_eq!(grid.text(0), " x日");
        // Skipping columns into the middle of one leaves a space.
        let mut grid = Grid::new(4, 1);
        grid.put(0, 0, "日ab", PLAIN, 1, 4);
        assert_eq!(grid.text(0), " ab ");
        // Combining marks take no room.
        let mut grid = Grid::new(4, 1);
        assert_eq!(grid.put(0, 0, "e\u{301}x", PLAIN, 0, 4), 2);
    }

    #[test]
    fn only_what_changed_is_written() {
        let mut one = Grid::new(10, 2);
        one.put(0, 0, "hello", PLAIN, 0, 10);
        let mut two = one.clone();
        assert_eq!(two.changes(Some(&one), Depth::True, None, None), "");
        two.put(1, 0, "a", PLAIN, 0, 10);
        let bytes = two.changes(Some(&one), Depth::True, None, None);
        assert!(bytes.contains("\x1b[1;2H\x1b[0ma"), "{bytes:?}");
        assert!(!bytes.contains("llo"), "{bytes:?}");
        // A first frame is all of it, and the cursor is put where it is asked.
        let first = two.changes(
            None,
            Depth::True,
            Some(Cursor {
                x: 2,
                y: 1,
                shape: 6,
            }),
            None,
        );
        assert!(first.contains("hallo"), "{first:?}");
        assert!(
            first.ends_with("\x1b[2;3H\x1b[6 q\x1b[?25h\x1b[?2026l"),
            "{first:?}"
        );
        // A change of cursor alone is written.
        let moved = two.changes(
            Some(&two),
            Depth::True,
            Some(Cursor {
                x: 0,
                y: 0,
                shape: 2,
            }),
            None,
        );
        assert!(moved.contains("\x1b[1;1H"));
    }

    #[test]
    fn styles_are_set_once_and_reduced_to_the_depth() {
        let mut grid = Grid::new(4, 1);
        let red = Style {
            foreground: Some(0xff0000),
            bold: true,
            ..PLAIN
        };
        grid.put(0, 0, "ab", red, 0, 4);
        let bytes = grid.changes(None, Depth::Ansi16, None, None);
        assert_eq!(bytes.matches("\x1b[0;1;91m").count(), 1, "{bytes:?}");
        let none = grid.changes(None, Depth::None, None, None);
        assert!(
            none.contains("\x1b[0;1m") && !none.contains("91"),
            "{none:?}"
        );
    }
}
