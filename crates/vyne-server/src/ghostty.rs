//! The emulator that is Ghostty's `libghostty-vt`, behind the [`Emulator`] trait: what
//! it parses is copied into Vyne's own [`Screen`] after every write, so nothing outside
//! this file sees the library. Built only with the `ghostty` feature.
//!
//! Its types cannot move between threads, so one is made and used on the thread that
//! reads its terminal.

use libghostty_vt::Terminal;
use libghostty_vt::render::{CellIterator, CursorVisualStyle, RenderState, RowIterator};
use libghostty_vt::style::{StyleColor, Underline};
use libghostty_vt::terminal::{Options, Point, PointCoordinate};
use vyne_core::terminal::{Cell, Colour, CursorShape, Emulator, Modes, MouseMode, Screen, attr};

pub(crate) struct Ghostty {
    terminal: Terminal<'static, 'static>,
    render: RenderState<'static>,
    rows: RowIterator<'static>,
    cells: CellIterator<'static>,
    screen: Screen,
    /// The modes the program set and the queries it made, read from its output by Vyne
    /// itself: the library at the commit that builds here can neither be asked its modes
    /// nor told to answer, and Vyne's answers are fixed forms in any case.
    modes: Modes,
    scan: Scan,
    asked_cursor: bool,
    asked_attributes: bool,
    asked_keyboard: bool,
}

#[derive(Default)]
enum Scan {
    #[default]
    Ground,
    Escape,
    /// In a control sequence: the byte it began with, if `?`, `>`, `<` or `=`, the number
    /// being read and those read.
    Csi(Option<u8>, Option<u32>, Vec<u32>),
}

impl Ghostty {
    pub(crate) fn new(cols: usize, rows: usize) -> Result<Self, libghostty_vt::Error> {
        let screen = Screen::new(cols, rows);
        let terminal = Terminal::new(Options {
            cols: screen.cols as u16,
            rows: screen.rows as u16,
            max_scrollback: vyne_core::terminal::SCROLLBACK,
        })?;
        Ok(Self {
            terminal,
            render: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            screen,
            modes: Modes::default(),
            scan: Scan::Ground,
            asked_cursor: false,
            asked_attributes: false,
            asked_keyboard: false,
        })
    }

    fn scan(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.scan = match (std::mem::take(&mut self.scan), byte) {
                (_, 0x1b) => Scan::Escape,
                (Scan::Escape, b'[') => Scan::Csi(None, None, Vec::new()),
                // A reset.
                (Scan::Escape, b'c') => {
                    self.modes = Modes::default();
                    Scan::Ground
                }
                (Scan::Csi(None, None, done), b'?' | b'>' | b'<' | b'=') if done.is_empty() => {
                    Scan::Csi(Some(byte), None, done)
                }
                (Scan::Csi(private, n, done), b'0'..=b'9') => {
                    let n = n
                        .unwrap_or(0)
                        .saturating_mul(10)
                        .saturating_add(u32::from(byte - b'0'));
                    Scan::Csi(private, Some(n), done)
                }
                (Scan::Csi(private, n, mut done), b';') => {
                    done.push(n.unwrap_or(0));
                    Scan::Csi(private, None, done)
                }
                (Scan::Csi(prefix, n, mut done), b'h' | b'l' | b'n' | b'c' | b'u') => {
                    done.push(n.unwrap_or(0));
                    match (prefix, byte) {
                        (Some(b'?'), b'h' | b'l') => {
                            done.iter().for_each(|&mode| self.set(mode, byte == b'h'))
                        }
                        (None, b'n') => self.asked_cursor |= done == [6],
                        (None, b'c') => self.asked_attributes |= done == [0],
                        (Some(prefix @ (b'>' | b'<' | b'=' | b'?')), b'u') => {
                            let numbers: Vec<_> =
                                done.iter().map(|&number| Some(number as usize)).collect();
                            // `CSI ? u` has no number, which is not a 0 to push or set.
                            let numbers = if prefix == b'?' { Vec::new() } else { numbers };
                            self.asked_keyboard |=
                                self.modes.keyboard.update(prefix, &numbers).is_some();
                        }
                        _ => {}
                    }
                    Scan::Ground
                }
                _ => Scan::Ground,
            };
        }
    }

    fn set(&mut self, mode: u32, on: bool) {
        let modes = &mut self.modes;
        match mode {
            1 => modes.application_cursor = on,
            47 | 1047 | 1049 => {
                modes.alternate = on;
                modes.keyboard.set_alternate(on);
            }
            1006 => modes.mouse_sgr = on,
            2004 => modes.bracketed_paste = on,
            1000 | 1002 | 1003 => {
                let level = match mode {
                    1000 => MouseMode::Clicks,
                    1002 => MouseMode::Drags,
                    _ => MouseMode::Motion,
                };
                modes.mouse = if on { level } else { MouseMode::Off };
            }
            _ => {}
        }
    }

    /// Copies what the library shows into the screen. A failure leaves it as it was.
    fn sync(&mut self) -> Result<(), libghostty_vt::Error> {
        let mut grid = vec![vec![Cell::BLANK; self.screen.cols]; self.screen.rows];
        let snapshot = self.render.update(&self.terminal)?;
        let (cursor, visible, shape) = (
            snapshot.cursor_viewport()?,
            snapshot.cursor_visible()?,
            snapshot.cursor_visual_style()?,
        );
        let mut rows = self.rows.update(&snapshot)?;
        self.screen.forget_links();
        let mut y = 0;
        while let Some(row) = rows.next() {
            let mut cells = self.cells.update(row)?;
            let mut x = 0;
            while let Some(cell) = cells.next() {
                if let Some(slot) = grid.get_mut(y).and_then(|row| row.get_mut(x)) {
                    let text = if cell.graphemes_len().unwrap_or(0) == 0 {
                        Vec::new()
                    } else {
                        cell.graphemes()?
                    };
                    let style = cell.style()?;
                    let tail =
                        cell.raw_cell()?.wide()? == libghostty_vt::screen::CellWide::SpacerTail;
                    let mut attrs = 0;
                    for (on, bit) in [
                        (style.bold, attr::BOLD),
                        (style.faint, attr::FAINT),
                        (style.italic, attr::ITALIC),
                        (style.underline != Underline::None, attr::UNDERLINE),
                        (style.strikethrough, attr::STRIKE),
                        (style.inverse, attr::INVERSE),
                        (style.invisible, attr::HIDDEN),
                    ] {
                        if on {
                            attrs |= bit;
                        }
                    }
                    let link = if cell.raw_cell()?.has_hyperlink()? {
                        let at = PointCoordinate {
                            x: x as u16,
                            y: y as u32,
                        };
                        // A target too long for the buffer is too long to be a link.
                        let mut target = [0; 1001];
                        let found = self.terminal.grid_ref(Point::Viewport(at));
                        found
                            .and_then(|cell| cell.hyperlink_uri(&mut target))
                            .ok()
                            .and_then(|len| std::str::from_utf8(&target[..len]).ok())
                            .map_or(0, |target| self.screen.number_link(target))
                    } else {
                        0
                    };
                    *slot = Cell {
                        ch: if tail {
                            '\0'
                        } else {
                            text.first().copied().unwrap_or(' ')
                        },
                        fg: colour(style.fg_color),
                        bg: colour(style.bg_color),
                        attrs,
                        link,
                    };
                }
                x += 1;
            }
            y += 1;
        }
        let screen = &mut self.screen;
        screen.set_grid(grid);
        if let Some(at) = cursor {
            screen.cursor_col = usize::from(at.x);
            screen.cursor_row = usize::from(at.y);
        }
        screen.cursor_visible = visible && cursor.is_some();
        screen.cursor_shape = match shape {
            CursorVisualStyle::Bar => CursorShape::Bar,
            CursorVisualStyle::Underline => CursorShape::Underline,
            _ => CursorShape::Block,
        };
        screen.title = vyne_core::terminal::clean_title(self.terminal.title().unwrap_or(""));
        screen.modes = self.modes;
        screen.set_history(self.terminal.scrollback_rows().unwrap_or(0));
        let back = self
            .terminal
            .scrollbar()
            .map_or(0, |bar| bar.total.saturating_sub(bar.offset + bar.len));
        screen.set_offset(back as usize);
        screen.revision += 1;
        Ok(())
    }
}

fn colour(colour: StyleColor) -> Colour {
    match colour {
        StyleColor::None => Colour::Default,
        StyleColor::Palette(index) => Colour::Palette(index.0),
        StyleColor::Rgb(rgb) => Colour::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

impl Emulator for Ghostty {
    fn feed(&mut self, bytes: &[u8], reply: &mut Vec<u8>) {
        self.terminal.vt_write(bytes);
        self.scan(bytes);
        let _ = self.sync();
        if std::mem::take(&mut self.asked_cursor) {
            let screen = &self.screen;
            let answer = format!("\x1b[{};{}R", screen.cursor_row + 1, screen.cursor_col + 1);
            reply.extend_from_slice(answer.as_bytes());
        }
        if std::mem::take(&mut self.asked_attributes) {
            reply.extend_from_slice(b"\x1b[?62;c");
        }
        if std::mem::take(&mut self.asked_keyboard) {
            let answer = format!("\x1b[?{}u", self.modes.keyboard.current());
            reply.extend_from_slice(answer.as_bytes());
        }
    }

    fn screen(&self) -> &Screen {
        &self.screen
    }

    fn scroll(&mut self, rows: isize) {
        use libghostty_vt::terminal::ScrollViewport;
        // The library counts up as negative.
        self.terminal.scroll_viewport(match rows {
            isize::MAX => ScrollViewport::Top,
            isize::MIN => ScrollViewport::Bottom,
            rows => ScrollViewport::Delta(-rows),
        });
        let _ = self.sync();
    }

    /// The library parses OSC 133 itself and marks the rows that begin a prompt.
    fn prompts(&mut self) -> Vec<usize> {
        use libghostty_vt::screen::RowSemanticPrompt;
        let total = self.terminal.total_rows().unwrap_or(0);
        (0..total)
            .filter(|&y| {
                let at = Point::Screen(PointCoordinate {
                    x: 0,
                    y: y as u32,
                });
                self.terminal
                    .grid_ref(at)
                    .and_then(|found| found.row())
                    .and_then(|row| row.semantic_prompt())
                    .is_ok_and(|state| state == RowSemanticPrompt::Prompt)
            })
            .collect()
    }

    fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.clamp(1, 1000) as u16, rows.clamp(1, 1000) as u16);
        if self.terminal.resize(cols, rows, 0, 0).is_ok() {
            self.screen.set_size(usize::from(cols), usize::from(rows));
            let _ = self.sync();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_colour_and_a_cursor_report() {
        let mut emulator = Ghostty::new(10, 3).unwrap();
        let mut reply = Vec::new();
        emulator.feed(b"\x1b[31mhi\x1b[0m\r\nx\x1b[6n", &mut reply);
        emulator.sync().unwrap();
        let screen = emulator.screen();
        assert_eq!(Screen::text_of(screen.row(0)), "hi");
        assert_eq!(screen.row(0)[0].fg, Colour::Palette(1));
        assert_eq!(screen.row(1)[0].ch, 'x');
        assert_eq!(reply, b"\x1b[2;2R");
        emulator.feed(b"\x1b[?2004;1006h\x1b[?1000h", &mut reply);
        let modes = emulator.screen().modes;
        assert!(modes.bracketed_paste && modes.mouse_sgr);
        assert_eq!(modes.mouse, MouseMode::Clicks);
    }

    #[test]
    fn each_screen_keeps_its_own_keyboard_flags_and_a_reset_clears_them() {
        let mut emulator = Ghostty::new(10, 3).unwrap();
        let mut feed = |bytes: &[u8]| {
            emulator.feed(bytes, &mut Vec::new());
            emulator.screen().modes.keyboard.current()
        };
        assert_eq!(feed(b"\x1b[>1u\x1b[?1049h"), 0);
        assert_eq!(feed(b"\x1b[>8u"), 8);
        assert_eq!(feed(b"\x1b[?1049l"), 1);
        assert_eq!(feed(b"\x1bc"), 0);
    }

    #[test]
    fn keyboard_flags_are_pushed_asked_and_popped() {
        let mut emulator = Ghostty::new(10, 3).unwrap();
        let mut reply = Vec::new();
        emulator.feed(b"\x1b[>1u\x1b[?u", &mut reply);
        assert_eq!(reply, b"\x1b[?1u");
        assert_eq!(emulator.screen().modes.keyboard.current(), 1);
        reply.clear();
        emulator.feed(b"\x1b[<u\x1b[?u", &mut reply);
        assert_eq!(reply, b"\x1b[?0u");
        assert_eq!(emulator.screen().modes.keyboard.current(), 0);
    }
}
