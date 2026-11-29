//! What is to be drawn, laid out in columns and rows of text, which are all a
//! terminal has. A renderer with finer measures says how many columns its own
//! margins and icons take, in parts of a column.

use std::ops::Range;

use vyne_protocol::{
    Candidate, DIVIDE, Element, FLOAT, Menu, Prompt, RIGHT, SHARE, SPLIT, TextWindow, Value,
};

use crate::frontend::Frontend;
use crate::layout::{self, Row};
use crate::look::{LineNumbers, Palette};
use crate::menu::{self, Grid};
use crate::status::{self, Words, one_line};

/// The fewest columns of text worth showing a description in. With less it is left
/// out, as the design has it for narrow windows.
const NOTE: usize = 24;
/// The fewest columns of a window that shows a preview beside a list.
const PREVIEWED: f32 = 90.;
/// The part of such a window that the list takes.
const LIST: f32 = 0.55;
/// How many rows of the list a preview is as high as.
const PREVIEW_ROWS: usize = 10;
/// The most rows of what can follow a prefix.
const HINT_ROWS: usize = 10;
/// The gutter's columns before and after the line number, and the fewest for it.
const MARKS: usize = 2;
const AFTER_NUMBER: usize = 2;
const NUMBER: usize = 4;

/// How much room a renderer has.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    /// The width in columns of the interface's text.
    pub columns: f32,
    /// The width in columns between the margins of a panel's row.
    pub inside: f32,
    /// The columns a candidate's icon takes, with the space about it.
    pub icon: f32,
    /// The most rows of key hints there is height for.
    pub hint_rows: usize,
}

/// Everything to draw.
#[derive(Debug)]
pub struct Frame<'a> {
    /// The windows of text as they are laid out, if the server has said what to show.
    pub panes: Option<Panes<'a>>,
    /// A window to draw over those.
    pub float: Option<Float<'a>>,
    pub prompt: Option<PromptPanel<'a>>,
    /// A menu whose keys take what is typed.
    pub menu: Option<&'a Menu>,
    /// What can follow the keys typed, in columns.
    pub hints: Option<Grid<'a>>,
    /// The message area's words, if it is shown.
    pub messages: Option<Vec<Words>>,
}

/// The windows, each dividing its room from here down.
#[derive(Debug)]
pub enum Panes<'a> {
    Window(Box<Pane<'a>>),
    Split {
        /// Whether the second is to the right of the first, and not below it.
        right: bool,
        /// The percent of the room that the second gets.
        share: u8,
        first: Box<Panes<'a>>,
        second: Box<Panes<'a>>,
    },
}

/// A window drawn over the others, in the middle of their room.
#[derive(Debug)]
pub struct Float<'a> {
    pub pane: Box<Pane<'a>>,
    /// The percent of the lines that it gets.
    pub share: u8,
}

/// A window of text with the line that says what it shows, which is beneath it.
#[derive(Debug)]
pub struct Pane<'a> {
    pub text: TextArea<'a>,
    pub status: StatusLine<'a>,
}

impl<'a> Panes<'a> {
    /// The lines from the top of these windows to the status line at their bottom:
    /// those of text, and of the status lines above others.
    pub fn rows(&self) -> u32 {
        match self {
            Panes::Window(pane) => pane.text.window.rows,
            Panes::Split {
                right,
                first,
                second,
                ..
            } => match right {
                true => first.rows().max(second.rows()),
                false => first.rows() + 1 + second.rows(),
            },
        }
    }

    /// Every window, from left to right and from top to bottom.
    pub fn windows(&self) -> Vec<&Pane<'a>> {
        match self {
            Panes::Window(pane) => vec![pane],
            Panes::Split { first, second, .. } => {
                let mut windows = first.windows();
                windows.extend(second.windows());
                windows
            }
        }
    }

    /// The window with the focus, or else the first.
    pub fn focused(&self) -> &Pane<'a> {
        let windows = self.windows();
        let focused = windows.iter().find(|pane| pane.text.window.focused);
        focused.copied().unwrap_or(windows[0])
    }
}

/// A window of text.
#[derive(Debug)]
pub struct TextArea<'a> {
    pub window: &'a TextWindow,
    /// The columns of the gutter before the number, for it, and after it.
    pub marks: usize,
    pub digits: usize,
    pub gutter: usize,
    /// What the numbers say.
    pub numbers: LineNumbers,
    /// What an input method is composing, to draw at the cursor.
    pub composing: Option<&'a str>,
}

impl TextArea<'_> {
    /// The lines to draw. Only the window with the focus has a current line, unless
    /// windows without it are to show theirs too.
    pub fn rows(&self, unfocused_too: bool) -> Vec<Row> {
        let mut rows = layout::rows(self.window);
        if !self.window.focused && !unfocused_too {
            rows.iter_mut().for_each(|row| row.current = false);
        }
        rows
    }

    /// What the gutter shows for a line, as wide as its place there.
    pub fn number(&self, row: &Row) -> String {
        let cursor = self.window.cursor.line;
        let number = match self.numbers {
            LineNumbers::Off => return String::new(),
            // A line is numbered at its first row only.
            _ if row.continues => return " ".repeat(self.digits),
            LineNumbers::Relative if row.number != cursor => row.number.abs_diff(cursor),
            LineNumbers::Relative | LineNumbers::Absolute => row.number + 1,
        };
        format!("{number:>width$}", width = self.digits)
    }
}

/// The line that says which buffer is shown, and where in it the cursor is.
#[derive(Debug)]
pub struct StatusLine<'a> {
    /// Whether its window has the focus.
    pub focused: bool,
    pub name: &'a str,
    pub modified: bool,
    pub position: String,
    pub modes: Option<String>,
}

/// A question being asked, with its choices.
#[derive(Debug)]
pub struct PromptPanel<'a> {
    /// Which choice of how many.
    pub count: String,
    pub label: String,
    pub input: Input,
    pub candidates: Vec<CandidateRow<'a>>,
    /// The columns that candidates' names and keys are given.
    pub name_columns: usize,
    pub preview: Option<Preview<'a>>,
}

/// What has been typed into a prompt.
#[derive(Debug)]
pub struct Input {
    /// What of it there is room for, ending in a space if the cursor is at its end.
    pub text: String,
    /// The bytes of `text` under the cursor.
    pub cursor: Range<usize>,
    /// The bytes of it that an input method is still composing.
    pub composing: Range<usize>,
}

#[derive(Debug)]
pub struct CandidateRow<'a> {
    pub candidate: &'a Candidate,
    /// Its place among those that match, to choose it by.
    pub number: u64,
    /// The candidate's text, on one line.
    pub name: String,
    /// The bytes of `name` that the input matches.
    pub found: Vec<Range<usize>>,
    pub chosen: bool,
    /// Whether there is room for its description.
    pub noted: bool,
}

/// What there is to say of the selected candidate, beside the list.
#[derive(Debug)]
pub struct Preview<'a> {
    pub text: &'a str,
    /// The part of the width that the list takes.
    pub list: f32,
    /// How many of the list's rows high it is, however few choices there are.
    pub rows: usize,
}

fn input(prompt: &Prompt, composing: &str, room: usize) -> Input {
    let mut input = prompt.input.clone();
    let mut at =
        usize::try_from(prompt.cursor).map_or(input.len(), |at| input.floor_char_boundary(at));
    input.insert_str(at, composing);
    let composed = at..at + composing.len();
    at = composed.end;
    let (mut text, end) = menu::tail(&input, at, room);
    // What is composed ends at the cursor, and may begin before what is shown.
    let composing = end.saturating_sub(at - composed.start)..end;
    let under = text[end..].chars().next().map_or(0, char::len_utf8);
    if under == 0 {
        text.push(' ');
    }
    Input {
        text,
        cursor: end..end + under.max(1),
        composing,
    }
}

fn prompt<'a>(prompt: &'a Prompt, composing: &str, space: Space) -> PromptPanel<'a> {
    let count = status::count(prompt);
    // What is left of the line for the input.
    let taken = count.chars().count() + prompt.label.chars().count() + 1;
    let across = (space.inside as usize).saturating_sub(taken);
    // A preview takes the right of a window wide enough for both.
    let wide = space.columns >= PREVIEWED;
    let preview = (wide && !prompt.preview.is_empty()).then_some(Preview {
        text: &prompt.preview,
        list: LIST,
        rows: PREVIEW_ROWS,
    });
    let list = space.columns * preview.as_ref().map_or(1., |preview| preview.list);
    let names = prompt.candidates.iter();
    let names = names.map(|candidate| (candidate.text.as_str(), candidate.key.as_str()));
    // Never so wide that nothing else fits.
    let room = (list * 0.6) as usize;
    let name_columns = menu::name_columns(names).min(room.max(NOTE));
    let noted = list - (space.icon + name_columns as f32) >= NOTE as f32;
    let candidates = (prompt.first..)
        .zip(&prompt.candidates)
        .map(|(number, candidate)| {
            let name = one_line(&candidate.text);
            let files = matches!(candidate.kind.as_str(), "file" | "directory");
            CandidateRow {
                candidate,
                number,
                found: menu::matched(&prompt.input, &name, files),
                name,
                chosen: prompt.selected == Some(number),
                noted,
            }
        })
        .collect();
    PromptPanel {
        count,
        label: one_line(&prompt.label),
        input: input(prompt, composing, across),
        candidates,
        name_columns,
        preview,
    }
}

impl Frontend {
    /// The text of the window of this [`TextWindow::id`], which a renderer may ask
    /// for apart from the rest.
    pub fn text(&self, id: u64) -> Option<TextArea<'_>> {
        let view = self.model().view.as_ref()?;
        let window = find(&view.root, id)?;
        Some(self.area(window))
    }

    fn area<'a>(&'a self, window: &'a TextWindow) -> TextArea<'a> {
        let view = self.model().view.as_ref();
        let style = &self.model().style;
        let metrics = Palette::new(style, false).metrics();
        let numbers = metrics.in_window(&window.settings).line_numbers;
        let (digits, after) = match numbers {
            LineNumbers::Off => (0, 0),
            _ => {
                let digits = window.line_count.to_string().len();
                (digits.max(NUMBER), AFTER_NUMBER)
            }
        };
        // A composition for a prompt or a search is drawn there instead.
        let elsewhere = view.is_some_and(|view| view.prompt.is_some() || view.search.is_some());
        let composing = (window.focused && !elsewhere)
            .then(|| self.composing())
            .filter(|composing| !composing.is_empty());
        TextArea {
            window,
            marks: MARKS,
            digits,
            gutter: MARKS + digits + after,
            numbers,
            composing,
        }
    }

    /// The windows of an element and those inside it. Of a node of a kind not known,
    /// which the server was not told may be sent, the first window there is.
    fn panes<'a>(&'a self, element: &'a Element) -> Option<Panes<'a>> {
        let node = match element {
            Element::Window(window) => {
                return Some(Panes::Window(Box::new(Pane {
                    text: self.area(window),
                    status: StatusLine {
                        focused: window.focused,
                        name: &window.name,
                        modified: window.modified,
                        position: status::position(window),
                        modes: status::modes(window),
                    },
                })));
            }
            Element::Node(node) => node,
        };
        match &node.children[..] {
            [first, second] if node.kind == SPLIT => {
                let right = Value::Text(RIGHT.to_owned());
                let share = percent(node.attributes.get(SHARE));
                Some(Panes::Split {
                    share,
                    right: node.attributes.get(DIVIDE) == Some(&right),
                    first: Box::new(self.panes(first)?),
                    second: Box::new(self.panes(second)?),
                })
            }
            children => children.iter().find_map(|child| self.panes(child)),
        }
    }

    /// The window that floats over those of an element, if one does.
    fn float<'a>(&'a self, element: &'a Element) -> Option<Float<'a>> {
        let Element::Node(node) = element else {
            return None;
        };
        match &node.children[..] {
            [_, over] if node.kind == FLOAT => match self.panes(over)? {
                Panes::Window(pane) => Some(Float {
                    pane,
                    share: percent(node.attributes.get(SHARE)),
                }),
                Panes::Split { .. } => None,
            },
            _ => None,
        }
    }

    /// What to draw in the room there is. `notices` are the renderer's own words for
    /// the message area, such as of a font it lacks.
    pub fn frame(&self, space: Space, notices: Vec<Words>) -> Frame<'_> {
        let model = self.model();
        let view = model.view.as_ref();
        let asked = view.and_then(|view| view.prompt.as_ref());
        // The sizes are the same in either appearance.
        let metrics = Palette::new(&model.style, false).metrics();
        let which_key = metrics.which_key;
        let hints = view
            .filter(|_| self.hinting() && asked.is_none() && which_key.is_some())
            .map(|view| &view.hints[..])
            .filter(|hints| !hints.is_empty())
            .map(|hints| {
                let high = space.hint_rows.min(HINT_ROWS);
                menu::grid(hints, space.inside as usize, high)
            });
        let mut words = view.map_or_else(Vec::new, |view| {
            // Composing goes into a prompt if there is one, which comes first.
            let composing = match view.prompt {
                Some(_) => "",
                None => self.composing(),
            };
            status::message_area(view, model.error.as_deref(), composing)
        });
        words.extend(notices);
        // A prompt below the windows with nothing to say beneath it reaches the bottom
        // of the window.
        let reaches = asked.is_some() && !metrics.prompt_on_top;
        let messages = (!reaches || !words.is_empty()).then_some(words);
        Frame {
            panes: view.and_then(|view| self.panes(&view.root)),
            float: view.and_then(|view| self.float(&view.root)),
            menu: view
                .and_then(|view| view.menu.as_ref())
                .filter(|_| asked.is_none()),
            prompt: asked.map(|asked| prompt(asked, self.composing(), space)),
            hints,
            messages,
        }
    }
}

/// A share said as a percent, or half.
fn percent(said: Option<&Value>) -> u8 {
    match said {
        Some(&Value::Integer(share)) => share.clamp(1, 99) as u8,
        _ => 50,
    }
}

/// The window of a number among an element and those inside it.
fn find(element: &Element, id: u64) -> Option<&TextWindow> {
    match element {
        Element::Window(window) => (window.id == id).then_some(window),
        Element::Node(node) => node.children.iter().find_map(|child| find(child, id)),
    }
}

#[cfg(test)]
mod tests {
    use vyne_protocol::{Position, TextWindow};

    use super::*;

    #[test]
    fn the_gutter_numbers_lines_as_the_setting_says() {
        let window = TextWindow {
            id: 0,
            rows: 0,
            buffer: 0,
            name: "a".to_owned(),
            modified: false,
            revision: 0,
            first_line: 8,
            line_count: 20,
            lines: Vec::new(),
            cursor: Position { line: 9, column: 0 },
            selections: Vec::new(),
            focused: true,
            offset: 0,
            highlights: Vec::new(),
            modes: Vec::new(),
            font_lock: Vec::new(),
            settings: Default::default(),
        };
        let shown = |numbers| {
            let area = TextArea {
                window: &window,
                marks: MARKS,
                digits: 3,
                gutter: 0,
                numbers,
                composing: None,
            };
            [8, 9, 12].map(|number| {
                area.number(&Row {
                    continues: false,
                    blanks: Vec::new(),
                    number,
                    text: String::new(),
                    marks: Vec::new(),
                    cursors: Vec::new(),
                    current: number == 9,
                })
            })
        };
        assert_eq!(shown(LineNumbers::Absolute), ["  9", " 10", " 13"]);
        assert_eq!(shown(LineNumbers::Relative), ["  1", " 10", "  3"]);
        assert_eq!(shown(LineNumbers::Off), ["", "", ""]);
    }
}
