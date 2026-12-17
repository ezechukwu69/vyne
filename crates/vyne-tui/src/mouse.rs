//! What a click or the wheel does at a place on the screen. While drawing, the
//! renderer records where things are, as GPUI's handlers are attached to what they
//! belong to; the input thread looks them up.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use vyne_client::Event;

/// Whole cells of the screen: the left, the top, how many across and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Rect {
    pub fn contains(&self, x: usize, y: usize) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// What a click does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// A click on something that does nothing, which keeps it from reaching what is
    /// beneath.
    Nothing,
    /// What is offered beside a line, a diff's heading or a place compiling names.
    Lens {
        window: u64,
        line: u64,
    },
    /// The mark of a fold in the margin, which a click opens or closes the fold of.
    Fold {
        window: u64,
        line: u64,
    },
    /// A row of a window's text, which a click puts the cursor in. `left` is the
    /// column of the screen where the row's text begins, before it is shifted
    /// sideways by `shift`.
    Place {
        window: u64,
        line: u64,
        left: usize,
        shift: usize,
        row: Box<vyne_client::layout::Row>,
    },
    Choose {
        number: u64,
        text: String,
    },
    Tab {
        window: u64,
        buffer: u64,
        close: bool,
    },
    Workspace(u64),
    /// A terminal's cells, where `x` and `y` are the screen's cell of the top left one
    /// and `lift` how many rows of the program's screen are above what is shown.
    Cells {
        window: u64,
        x: usize,
        y: usize,
        lift: usize,
    },
    /// A segment of a line that can be clicked, of this name.
    Segment(String),
    /// The division before this window, which a drag moves. `from` and `span` are the
    /// column (or row) the two windows' room starts at and how many it is.
    Divide {
        window: u64,
        across: bool,
        from: usize,
        span: usize,
    },
}

/// Where things are on the screen, last drawn first looked at.
#[derive(Clone, Debug, Default)]
pub struct Hits {
    /// The text of each window.
    pub windows: Vec<(Rect, u64)>,
    pub hits: Vec<(Rect, Action)>,
}

impl Hits {
    fn action(&self, x: usize, y: usize) -> Option<&Action> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, action)| action)
    }

    /// The window whose text is at a place. Later ones are drawn over earlier ones.
    pub fn window(&self, x: usize, y: usize) -> Option<u64> {
        self.windows
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, id)| id)
    }
}

/// What the input thread and the renderer both need: the size of the screen, which
/// the first changes and the second draws for, and where things are.
#[derive(Default)]
pub struct Shared {
    size: AtomicU32,
    bar: AtomicBool,
    /// The lines the message area takes less one: a grid of keys is two.
    extra: AtomicU32,
    /// Whether the status lines are hidden.
    bare: AtomicBool,
    hits: Mutex<Hits>,
}

impl Shared {
    pub fn new(width: usize, height: usize) -> Self {
        let shared = Self::default();
        shared.resize(width, height);
        shared
    }

    pub fn resize(&self, width: usize, height: usize) {
        let pack = |n: usize| u32::from(u16::try_from(n).unwrap_or(u16::MAX));
        self.size
            .store(pack(width) << 16 | pack(height), Ordering::Relaxed);
    }

    pub fn size(&self) -> (usize, usize) {
        let size = self.size.load(Ordering::Relaxed);
        ((size >> 16) as usize, (size & 0xffff) as usize)
    }

    /// Whether a bar of workspaces takes the top row.
    pub fn set_bar(&self, bar: bool) {
        self.bar.store(bar, Ordering::Relaxed);
    }

    /// How many lines the message area takes.
    pub fn set_lines(&self, lines: usize) {
        self.extra
            .store(lines.saturating_sub(1) as u32, Ordering::Relaxed);
    }

    /// Whether windows have status lines.
    pub fn set_status(&self, status: bool) {
        self.bare.store(!status, Ordering::Relaxed);
    }

    /// The lines of text that fit: the screen less the bar of workspaces, the message
    /// area and the last window's status line.
    pub fn rows(&self) -> u32 {
        let (_, height) = self.size();
        let taken = 1
            + usize::from(!self.bare.load(Ordering::Relaxed))
            + usize::from(self.bar.load(Ordering::Relaxed))
            + self.extra.load(Ordering::Relaxed) as usize;
        height.saturating_sub(taken).max(1) as u32
    }

    pub fn set_hits(&self, hits: Hits) {
        *self
            .hits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = hits;
    }

    fn hits(&self) -> Hits {
        self.hits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// The lines the wheel scrolls for each step of it.
pub const WHEEL: f32 = 3.;

/// A press of a button, a drag or a wheel, as the terminal reports it, with the
/// cell it was at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Press,
    Drag,
    Release,
    /// A press of the right button.
    Menu,
    /// Up (true) or down (false) by a step.
    Wheel(bool),
}

/// Turns what the pointer does into events, remembering a division being dragged.
#[derive(Default)]
pub struct Mouse {
    dragging: Option<(u64, bool, usize, usize)>,
    /// The terminal window pressed in, with where its cells start and its lift, whose
    /// program hears of the drag and the release.
    pressed: Option<(u64, usize, usize, usize)>,
}

impl Mouse {
    /// What the mouse did over the terminal pressed in, at a place of the screen.
    fn cells(&self, x: usize, y: usize, action: vyne_protocol::MouseAction) -> Vec<Event> {
        let Some((window, left, top, lift)) = self.pressed else {
            return Vec::new();
        };
        let (line, column) = (
            (y.saturating_sub(top) + lift) as u64,
            x.saturating_sub(left) as u64,
        );
        vec![Event::Mouse {
            window,
            line,
            column,
            action,
        }]
    }
}

impl Mouse {
    pub fn handle(&mut self, shared: &Shared, pointer: Pointer, x: usize, y: usize) -> Vec<Event> {
        let hits = shared.hits();
        if pointer == Pointer::Press {
            self.pressed = None;
        }
        match pointer {
            Pointer::Menu => {
                // The cursor goes to a place in text first, so the menu is of what is there.
                let mut told = match hits.action(x, y) {
                    Some(Action::Place { .. }) => self.handle(shared, Pointer::Press, x, y),
                    _ => hits.window(x, y).map(Event::Focus).into_iter().collect(),
                };
                if !told.is_empty() {
                    told.push(Event::ContextMenu);
                }
                told
            }
            Pointer::Wheel(up) => {
                let window = hits.window(x, y);
                let lines = if up { -WHEEL } else { WHEEL };
                vec![Event::Scroll { window, lines }]
            }
            Pointer::Press => match hits.action(x, y) {
                Some(Action::Divide {
                    window,
                    across,
                    from,
                    span,
                }) => {
                    self.dragging = Some((*window, *across, *from, *span));
                    Vec::new()
                }
                Some(Action::Nothing) => Vec::new(),
                Some(Action::Lens { window, line }) => {
                    vec![
                        Event::Focus(*window),
                        Event::Lens {
                            window: *window,
                            line: *line,
                        },
                    ]
                }
                Some(Action::Fold { window, line }) => {
                    vec![
                        Event::Focus(*window),
                        Event::Fold {
                            window: *window,
                            line: *line,
                        },
                    ]
                }
                Some(Action::Place {
                    window,
                    line,
                    left,
                    shift,
                    row,
                }) => {
                    // The character under the pointer, or the row's end past it.
                    let column = (x + shift).saturating_sub(*left);
                    let (mut at, mut byte) = (0, row.text.len());
                    for (index, c) in row.text.char_indices() {
                        let wide = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                        if wide > 0 && column < at + wide {
                            byte = index;
                            break;
                        }
                        at += wide;
                    }
                    match row.column_at(byte) {
                        Some(column) => vec![Event::Click {
                            window: *window,
                            line: *line,
                            column,
                            add: false,
                        }],
                        None => vec![Event::Focus(*window)],
                    }
                }
                Some(&Action::Cells {
                    window,
                    x: left,
                    y: top,
                    lift,
                }) => {
                    self.pressed = Some((window, left, top, lift));
                    vec![Event::Click {
                        window,
                        line: (y - top + lift) as u64,
                        column: (x - left) as u64,
                        add: false,
                    }]
                }
                Some(Action::Choose { number, text }) => {
                    vec![Event::Choose {
                        number: *number,
                        text: text.clone(),
                    }]
                }
                Some(&Action::Tab {
                    window,
                    buffer,
                    close,
                }) => {
                    vec![Event::Tab {
                        window,
                        buffer,
                        close,
                    }]
                }
                Some(&Action::Workspace(workspace)) => vec![Event::Workspace(workspace)],
                Some(Action::Segment(name)) => vec![Event::Segment(name.clone())],
                None => hits.window(x, y).map(Event::Focus).into_iter().collect(),
            },
            Pointer::Drag => match self.dragging {
                Some((window, across, from, span)) => {
                    // The division lies in the last cell of the first window, so the
                    // second is what is left after the pointer's.
                    let at = if across { x } else { y };
                    let second = (from + span).saturating_sub(at + 1);
                    let share = (second * 10_000 / span.max(1)).clamp(100, 9_900) as u16;
                    vec![Event::Divide(window, share)]
                }
                None => self.cells(x, y, vyne_protocol::MouseAction::Drag),
            },
            Pointer::Release => {
                self.dragging = None;
                let told = self.cells(x, y, vyne_protocol::MouseAction::Release);
                self.pressed = None;
                told
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: usize, y: usize, width: usize, height: usize) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn shared() -> Shared {
        let shared = Shared::new(80, 24);
        shared.set_hits(Hits {
            windows: vec![(rect(0, 0, 40, 10), 1), (rect(41, 0, 39, 10), 2)],
            hits: vec![
                (
                    rect(40, 0, 1, 11),
                    Action::Divide {
                        window: 2,
                        across: true,
                        from: 0,
                        span: 80,
                    },
                ),
                (
                    rect(50, 12, 10, 1),
                    Action::Choose {
                        number: 4,
                        text: "x".into(),
                    },
                ),
                (rect(0, 12, 5, 1), Action::Workspace(9)),
            ],
        });
        shared
    }

    #[test]
    fn clicks_go_to_what_is_there() {
        let (shared, mut mouse) = (shared(), Mouse::default());
        let mut at = |x, y| mouse.handle(&shared, Pointer::Press, x, y);
        assert!(matches!(at(5, 3).as_slice(), [Event::Focus(1)]));
        assert!(matches!(at(45, 3).as_slice(), [Event::Focus(2)]));
        assert!(matches!(
            at(55, 12).as_slice(),
            [Event::Choose { number: 4, .. }]
        ));
        assert!(matches!(at(1, 12).as_slice(), [Event::Workspace(9)]));
        assert!(at(70, 20).is_empty());
    }

    #[test]
    fn the_wheel_scrolls_the_window_it_is_over() {
        let (shared, mut mouse) = (shared(), Mouse::default());
        let down = mouse.handle(&shared, Pointer::Wheel(false), 45, 3);
        assert!(
            matches!(down.as_slice(), [Event::Scroll { window: Some(2), lines }] if *lines == WHEEL)
        );
        let up = mouse.handle(&shared, Pointer::Wheel(true), 5, 3);
        assert!(
            matches!(up.as_slice(), [Event::Scroll { window: Some(1), lines }] if *lines == -WHEEL)
        );
    }

    #[test]
    fn dragging_a_division_gives_the_second_window_what_is_right_of_the_pointer() {
        let (shared, mut mouse) = (shared(), Mouse::default());
        assert!(mouse.handle(&shared, Pointer::Press, 40, 3).is_empty());
        // The division is in column 59: 20 columns of 80 are left after it.
        let moved = mouse.handle(&shared, Pointer::Drag, 59, 3);
        assert!(matches!(moved.as_slice(), [Event::Divide(2, 2_500)]));
        let far = mouse.handle(&shared, Pointer::Drag, 400, 3);
        assert!(matches!(far.as_slice(), [Event::Divide(2, 100)]));
        mouse.handle(&shared, Pointer::Release, 59, 3);
        assert!(mouse.handle(&shared, Pointer::Drag, 20, 3).is_empty());
    }

    #[test]
    fn a_right_click_opens_the_context_menu_of_the_window_under_it() {
        let (shared, mut mouse) = (shared(), Mouse::default());
        let told = mouse.handle(&shared, Pointer::Menu, 45, 3);
        assert!(matches!(
            told.as_slice(),
            [Event::Focus(2), Event::ContextMenu]
        ));
        assert!(mouse.handle(&shared, Pointer::Menu, 70, 20).is_empty());
    }

    #[test]
    fn a_drag_from_a_terminal_and_its_release_go_to_that_terminal() {
        use vyne_protocol::MouseAction::{Drag, Release};
        let shared = shared();
        let mut hits = shared.hits();
        hits.hits.push((
            rect(0, 14, 20, 5),
            Action::Cells {
                window: 7,
                x: 0,
                y: 14,
                lift: 2,
            },
        ));
        shared.set_hits(hits);
        let mut mouse = Mouse::default();
        let pressed = mouse.handle(&shared, Pointer::Press, 3, 15);
        assert!(matches!(
            pressed.as_slice(),
            [Event::Click {
                window: 7,
                line: 3,
                column: 3,
                add: false
            }]
        ));
        let dragged = mouse.handle(&shared, Pointer::Drag, 30, 16);
        assert!(matches!(
            dragged.as_slice(),
            [Event::Mouse {
                window: 7,
                line: 4,
                column: 30,
                action: Drag
            }]
        ));
        let let_go = mouse.handle(&shared, Pointer::Release, 30, 16);
        assert!(matches!(
            let_go.as_slice(),
            [Event::Mouse {
                action: Release,
                ..
            }]
        ));
        assert!(mouse.handle(&shared, Pointer::Drag, 20, 3).is_empty());
    }

    #[test]
    fn the_rows_that_fit_leave_the_status_line_and_the_message_area() {
        let shared = Shared::new(80, 24);
        assert_eq!(shared.rows(), 22);
        shared.set_bar(true);
        assert_eq!(shared.rows(), 21);
        shared.set_status(false);
        assert_eq!(shared.rows(), 22);
        shared.resize(10, 1);
        assert_eq!(shared.rows(), 1);
    }
}
