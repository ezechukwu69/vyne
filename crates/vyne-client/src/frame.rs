//! What is to be drawn, laid out in columns and rows of text, which are all a
//! terminal has. A renderer with finer measures says how many columns its own
//! margins and icons take, in parts of a column.

use std::ops::Range;

use vyne_protocol::{
    Candidate, DIVIDE, Element, FINE_SHARE, FLOAT, LineChange, Menu, Prompt, RIGHT, SHARE, SPLIT,
    Sign, Stretch, TAB_ROWS, Tab, TextWindow, Value, WIDE_SHARE, Workspace,
};

use crate::frontend::Frontend;
use crate::layout::{self, Row, Segment};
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
/// The gutter's columns after the line number, and the fewest for it.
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
    /// The workspaces to list in a bar above the windows: none unless there is more
    /// than one, or the bar has segments.
    pub workspaces: &'a [Workspace],
    /// The segments of that bar there is room for, those of each end in order.
    pub workspace_segments: Vec<status::Shown>,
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
    /// The keys of the buffer, drawn as a grid in the message area when it has nothing
    /// to say.
    pub keys: &'a [vyne_protocol::KeyAction],
}

/// The windows, each dividing its room from here down.
#[derive(Debug)]
pub enum Panes<'a> {
    Window(Box<Pane<'a>>),
    Split {
        /// Whether the second is to the right of the first, and not below it.
        right: bool,
        /// The ten-thousandths of the room that the second gets.
        share: u16,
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
    /// The ten-thousandths of the width that it gets.
    pub wide: u16,
}

/// A window of text with the line that says what it shows, which is beneath it.
#[derive(Debug)]
pub struct Pane<'a> {
    /// Its tab line, if it has one, which is above it.
    pub tabs: Option<TabLine<'a>>,
    pub text: TextArea<'a>,
    pub status: StatusLine<'a>,
}

/// The tabs of a window that there is room for.
#[derive(Debug)]
pub struct TabLine<'a> {
    /// Whether its window has the focus.
    pub focused: bool,
    /// Those to draw, the one shown among them.
    pub shown: &'a [Tab],
    /// The buffers of the tabs just before and after those, if there are any.
    pub before: Option<u64>,
    pub after: Option<u64>,
    /// The segments of the line there is room for, those of each end in order.
    pub segments: Vec<status::Shown>,
}

impl<'a> Panes<'a> {
    /// The lines these windows take but for one status line, which stands above their
    /// text or below it as the style has it: those of text, of tab lines, and of the
    /// status lines between windows.
    pub fn rows(&self) -> u32 {
        match self {
            Panes::Window(pane) => {
                let tabs = if pane.tabs.is_some() { TAB_ROWS } else { 0 };
                pane.text.window.rows + tabs
            }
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

    /// The symbol to show beside a row: a line's goes beside its first.
    pub fn sign(&self, row: &Row) -> Option<&Sign> {
        let signs = &self.window.signs;
        let at = signs.binary_search_by_key(&row.number, |sign| sign.line);
        at.ok().filter(|_| !row.continues).map(|at| &signs[at])
    }

    /// How a row's line differs from the last commit. All a line's rows are marked
    /// where it was added or changed, and its first where lines are gone beside it.
    pub fn change(&self, row: &Row) -> Option<&LineChange> {
        let changes = &self.window.changes;
        let at = changes.binary_search_by_key(&row.number, |change| change.line);
        let change = &changes[at.ok()?];
        let gone = change.kind.starts_with("removed");
        (!(gone && row.continues)).then_some(change)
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
    /// Those there is room for, those of each end in order.
    pub segments: Vec<status::Shown>,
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
    /// The heading to put above it: its group's, where a group or the list begins.
    pub heading: Option<String>,
    pub candidate: &'a Candidate,
    /// Its place among those that match, to choose it by.
    pub number: u64,
    /// The candidate's text, on one line.
    pub name: String,
    /// The bytes of `name` that the input matches.
    pub found: Vec<Range<usize>>,
    /// Stretches of `name` in a face, later ones over earlier ones.
    faces: Vec<(Range<usize>, &'a str)>,
    /// The mark its note begins with, such as a Git state: its bytes and its face.
    pub marked: Option<(usize, &'static str)>,
    pub chosen: bool,
    /// Whether there is room for its description.
    pub noted: bool,
}

/// A stretch of a candidate's name that is drawn one way.
#[derive(Debug, PartialEq, Eq)]
pub struct Run<'a> {
    pub range: Range<usize>,
    /// The faces to lay over each other. What matches the input is in "accent",
    /// over whatever else it is in.
    pub faces: Vec<&'a str>,
    /// Whether the input matches it.
    pub found: bool,
}

impl CandidateRow<'_> {
    /// The name cut wherever its faces or what the input matches change, in order.
    pub fn runs(&self) -> Vec<Run<'_>> {
        let mut cuts = vec![0, self.name.len()];
        let ranges = self.faces.iter().map(|(range, _)| range);
        let ranges = ranges.chain(&self.found);
        cuts.extend(ranges.flat_map(|range| [range.start, range.end]));
        cuts.sort_unstable();
        cuts.dedup();
        cuts.windows(2)
            .map(|pair| {
                let found = self.found.iter().any(|range| range.contains(&pair[0]));
                let under = self.faces.iter();
                let under = under.filter(|(range, _)| range.contains(&pair[0]));
                let faces = under.map(|&(_, face)| face);
                Run {
                    range: pair[0]..pair[1],
                    faces: faces.chain(found.then_some("accent")).collect(),
                    found,
                }
            })
            .collect()
    }
}

/// The marks a note may begin with, each with its face: a change that is not saved,
/// and what Git says of a file.
const MARKS: [(&str, &str); 5] = [
    ("● ", "warning"),
    ("modified", "warning"),
    ("untracked", "success"),
    ("added", "success"),
    ("conflicted", "error"),
];

/// The mark a note begins with, if it does: its length and its face. A word is a mark
/// only when it stands alone, or two spaces part it from the rest.
fn mark(note: &str) -> Option<(usize, &'static str)> {
    MARKS.iter().find_map(|&(mark, face)| {
        let after = note.strip_prefix(mark)?;
        let alone = mark.ends_with(' ') || after.is_empty() || after.starts_with("  ");
        alone.then_some((mark.len(), face))
    })
}

/// What there is to say of the selected candidate, beside the list.
#[derive(Debug)]
pub struct Preview<'a> {
    pub text: &'a str,
    /// Stretches of the text in a face, later ones over earlier ones.
    faces: &'a [Stretch],
    /// The part of the width that the list takes.
    pub list: f32,
    /// How many of the list's rows high it is, however few choices there are.
    pub rows: usize,
}

impl Preview<'_> {
    /// The text cut wherever its faces change, in order, or nothing if it has none.
    pub fn segments(&self) -> Vec<Segment<'_>> {
        if self.faces.is_empty() {
            return Vec::new();
        }
        // What is not a place between characters of the text is moved to one.
        let place = |at: u64| {
            let at = usize::try_from(at).unwrap_or(usize::MAX);
            self.text.floor_char_boundary(at)
        };
        let faces: Vec<(Range<usize>, &str)> = self
            .faces
            .iter()
            .map(|found| (place(found.start)..place(found.end), found.face.as_str()))
            .collect();
        let mut cuts = vec![0, self.text.len()];
        cuts.extend(faces.iter().flat_map(|(range, _)| [range.start, range.end]));
        cuts.sort_unstable();
        cuts.dedup();
        cuts.windows(2)
            .map(|pair| Segment {
                len: pair[1] - pair[0],
                faces: faces
                    .iter()
                    .filter(|(range, _)| range.contains(&pair[0]))
                    .map(|&(_, face)| face)
                    .collect(),
            })
            .collect()
    }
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
        faces: &prompt.preview_faces,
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
    let typed = prompt.input.get(prompt.narrowed as usize..);
    let typed = typed.unwrap_or(&prompt.input);
    let mut above = "";
    let candidates: Vec<CandidateRow<'_>> = (prompt.first..)
        .zip(&prompt.candidates)
        .map(|(number, candidate)| {
            let begins = candidate.group != above;
            above = &candidate.group;
            let heading = (begins && !above.is_empty()).then(|| one_line(above));
            let name = one_line(&candidate.text);
            let files = matches!(candidate.kind.as_str(), "file" | "directory");
            let place = |at: u64| {
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                name.floor_char_boundary(at)
            };
            let faces = candidate.faces.iter();
            let faces = faces
                .map(|found| (place(found.start)..place(found.end), found.face.as_str()))
                .collect();
            let marked = mark(&candidate.note);
            CandidateRow {
                faces,
                marked,
                heading,
                candidate,
                number,
                found: menu::matched(typed, &name, files),
                name,
                chosen: prompt.selected == Some(number),
                noted,
            }
        })
        .collect();
    // Headings take rows of the list too, and the preview beside it is as high as
    // what the list may need, if that is more than usual.
    let headings = candidates
        .iter()
        .filter(|row| row.heading.is_some())
        .count();
    let preview = preview.map(|preview| Preview {
        rows: preview.rows.max(candidates.len() + headings),
        ..preview
    });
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
        let margin = metrics.margin;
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
            marks: margin,
            digits,
            gutter: margin + digits + after,
            numbers,
            composing,
        }
    }

    /// The windows of an element and those inside it. Of a node of a kind not known,
    /// which the server was not told may be sent, the first window there is.
    fn panes<'a>(&'a self, element: &'a Element, columns: usize) -> Option<Panes<'a>> {
        let node = match element {
            Element::Window(window) => {
                return Some(Panes::Window(Box::new(Pane {
                    tabs: tab_line(window, columns),
                    text: self.area(window),
                    status: StatusLine {
                        focused: window.focused,
                        name: &window.name,
                        // Less the margins at the line's ends.
                        segments: status::segments(
                            window,
                            columns.saturating_sub(2),
                            Palette::new(&self.model().style, false)
                                .metrics()
                                .status_nano,
                        ),
                    },
                })));
            }
            Element::Node(node) => node,
        };
        match &node.children[..] {
            [first, second] if node.kind == SPLIT => {
                let right = Value::Text(RIGHT.to_owned());
                let share = match node.attributes.get(FINE_SHARE) {
                    Some(&Value::Integer(share)) => share.clamp(0, WHOLE as i64) as u16,
                    _ => u16::from(percent(node.attributes.get(SHARE))) * 100,
                };
                let right = node.attributes.get(DIVIDE) == Some(&right);
                let mut widths = [columns; 2];
                if right {
                    let second = columns * usize::from(share) / WHOLE;
                    widths = [columns.saturating_sub(second), second];
                }
                Some(Panes::Split {
                    share,
                    right,
                    first: Box::new(self.panes(first, widths[0])?),
                    second: Box::new(self.panes(second, widths[1])?),
                })
            }
            children => children.iter().find_map(|child| self.panes(child, columns)),
        }
    }

    /// The window that floats over those of an element, if one does.
    fn float<'a>(&'a self, element: &'a Element, columns: usize) -> Option<Float<'a>> {
        let Element::Node(node) = element else {
            return None;
        };
        match &node.children[..] {
            [_, over] if node.kind == FLOAT => match self.panes(over, columns)? {
                Panes::Window(pane) => Some(Float {
                    pane,
                    share: percent(node.attributes.get(SHARE)),
                    wide: wide(node.attributes.get(WIDE_SHARE)),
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
            status::message_area(view, model.error.as_deref(), composing, self.slow())
        });
        words.extend(notices);
        // A prompt below the windows with nothing to say beneath it reaches the bottom
        // of the window.
        let reaches = asked.is_some() && !metrics.prompt_on_top;
        let messages = (!reaches || !words.is_empty()).then_some(words);
        let columns = space.columns as usize;
        let panes = view.and_then(|view| self.panes(&view.root, columns));
        let float = view.and_then(|view| self.float(&view.root, columns));
        // What Vyne writes in a segment of the bar is of the window with the keyboard.
        let focused = float
            .as_ref()
            .map(|float| float.pane.text.window)
            .filter(|window| window.focused)
            .or_else(|| panes.as_ref().map(|panes| panes.focused().text.window));
        let workspace_segments = view.zip(focused).map_or_else(Vec::new, |(view, window)| {
            status::fitted(&view.workspace_status, window, columns / 2, false)
        });
        Frame {
            workspaces: view.map_or(&[], |view| &view.workspaces),
            workspace_segments,
            panes,
            float,
            menu: view
                .and_then(|view| view.menu.as_ref())
                .filter(|_| asked.is_none()),
            prompt: asked.map(|asked| prompt(asked, self.composing(), space)),
            hints,
            messages,
            keys: view.map_or(&[], |view| &view.key_row),
        }
    }
}

/// The ten-thousandths of a whole room.
const WHOLE: usize = 10_000;

/// The ten-thousandths of the width a floating window gets, as a server says it.
fn wide(said: Option<&Value>) -> u16 {
    match said {
        Some(Value::Integer(said)) => (*said).clamp(100, 10_000) as u16,
        _ => 8_000,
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
pub(crate) fn find(element: &Element, id: u64) -> Option<&TextWindow> {
    match element {
        Element::Window(window) => (window.id == id).then_some(window),
        Element::Node(node) => node.children.iter().find_map(|child| find(child, id)),
    }
}

/// The columns a tab takes besides its label, with the space to the next.
const AROUND_LABEL: usize = 6;
/// The columns the marks of tabs before and after those shown take.
const MORE: usize = 6;
/// The columns left between a tab line's segments and its tabs.
const AROUND_SEGMENTS: usize = 4;

/// The tabs of a window there is room for in so many columns: all of them, or a run
/// with the one shown, as far along as it takes.
fn tab_line(window: &TextWindow, columns: usize) -> Option<TabLine<'_>> {
    let tabs = &window.tabs[..];
    if tabs.is_empty() {
        return None;
    }
    // The segments of the line have at most half of it, and the tabs the rest.
    let segments = status::fitted(&window.tab_status, window, columns / 2, false);
    let taken = match status::width(&segments) {
        0 => 0,
        taken => taken + AROUND_SEGMENTS,
    };
    let columns = columns.saturating_sub(taken);
    let wide = |tab: &Tab| tab.label.chars().count() + AROUND_LABEL;
    let all: usize = tabs.iter().map(wide).sum();
    let room = if all <= columns {
        all
    } else {
        columns.saturating_sub(MORE)
    };
    let active = tabs.iter().position(|tab| tab.active).unwrap_or(0);
    let (mut start, mut end) = (active, active + 1);
    let mut used = wide(&tabs[active]);
    while start > 0 && used + wide(&tabs[start - 1]) <= room {
        start -= 1;
        used += wide(&tabs[start]);
    }
    while end < tabs.len() && used + wide(&tabs[end]) <= room {
        used += wide(&tabs[end]);
        end += 1;
    }
    let buffer = |tab: Option<&Tab>| tab.map(|tab| tab.buffer);
    Some(TabLine {
        focused: window.focused,
        shown: &tabs[start..end],
        before: buffer(tabs[..start].last()),
        after: buffer(tabs.get(end)),
        segments,
    })
}

#[cfg(test)]
mod tests {
    use vyne_protocol::{Position, TextWindow};

    use super::*;

    #[test]
    fn a_note_is_marked_by_the_state_it_begins_with() {
        assert_eq!(mark("modified"), Some((8, "warning")));
        assert_eq!(mark("added  Open a file"), Some((5, "success")));
        assert_eq!(mark("● /a/b"), Some(("● ".len(), "warning")));
        assert_eq!(mark("added by the user"), None);
    }

    #[test]
    fn what_matches_is_laid_over_the_faces_of_a_name() {
        let candidate = Candidate {
            text: "src/lib.rs".into(),
            note: String::new(),
            kind: "file".into(),
            key: String::new(),
            group: String::new(),
            faces: Vec::new(),
        };
        let row = CandidateRow {
            heading: None,
            candidate: &candidate,
            number: 0,
            name: candidate.text.clone(),
            found: std::iter::once(2..6).collect(),
            faces: vec![(0..4, "muted")],
            marked: None,
            chosen: false,
            noted: true,
        };
        let told: Vec<_> = row
            .runs()
            .into_iter()
            .map(|run| (&candidate.text[run.range], run.faces, run.found))
            .collect();
        assert_eq!(
            told,
            [
                ("sr", vec!["muted"], false),
                ("c/", vec!["muted", "accent"], true),
                ("li", vec!["accent"], true),
                ("b.rs", vec![], false),
            ]
        );
    }

    #[test]
    fn a_preview_is_cut_where_its_faces_change() {
        let stretch = |start, end, face: &str| Stretch {
            start,
            end,
            face: face.to_owned(),
        };
        // The latter two end past the text and partway into a character, as no
        // server should send.
        let faces = [
            stretch(0, 2, "keyword"),
            stretch(0, 99, "mine"),
            stretch(4, 5, "x"),
        ];
        let preview = Preview {
            text: "fn é",
            faces: &faces,
            list: LIST,
            rows: PREVIEW_ROWS,
        };
        let found: Vec<_> = preview
            .segments()
            .into_iter()
            .map(|one| (one.len, one.faces))
            .collect();
        let expected = [
            (2, vec!["keyword", "mine"]),
            (1, vec!["mine"]),
            (2, vec!["mine", "x"]),
        ];
        assert_eq!(found, expected);
        let plain = Preview {
            faces: &[],
            ..preview
        };
        assert!(plain.segments().is_empty());
    }

    #[test]
    fn the_tabs_shown_hold_the_one_the_window_shows() {
        let mut window = TextWindow {
            surface: None,
            terminal: None,
            id: 0,
            rows: 0,
            buffer: 0,
            name: String::new(),
            modified: false,
            revision: 0,
            first_line: 0,
            line_count: 1,
            lines: Vec::new(),
            cursor: Position::default(),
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
        };
        // Each takes ten columns.
        window.tabs = (0..5)
            .map(|buffer| Tab {
                buffer,
                label: "abcd".to_owned(),
                modified: false,
                preview: false,
                active: buffer == 3,
            })
            .collect();
        let seen = |columns| {
            let line = tab_line(&window, columns).unwrap();
            let shown: Vec<u64> = line.shown.iter().map(|tab| tab.buffer).collect();
            (line.before, shown, line.after)
        };
        assert_eq!(seen(50), (None, vec![0, 1, 2, 3, 4], None));
        assert_eq!(seen(30), (Some(1), vec![2, 3], Some(4)));
        // The one shown is drawn however little room there is.
        assert_eq!(seen(1), (Some(2), vec![3], Some(4)));
        // Segments take their room, and no more than half the line.
        window.tab_status = vec![vyne_protocol::Segment {
            spans: Vec::new(),
            name: "a".to_owned(),
            text: "abcdef".to_owned(),
            right: true,
            priority: 5,
            action: false,
            label: String::new(),
        }];
        let line = tab_line(&window, 50).unwrap();
        assert_eq!((line.segments.len(), line.shown.len()), (1, 3));
        let line = tab_line(&window, 8).unwrap();
        assert_eq!(line.segments[0].text, "abc…");
    }

    #[test]
    fn the_gutter_numbers_lines_as_the_setting_says() {
        let window = TextWindow {
            surface: None,
            terminal: None,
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
            selected: 0,
            focused: true,
            offset: 0,
            highlights: Vec::new(),
            modes: Vec::new(),
            status: Vec::new(),
            tabs: Vec::new(),
            tab_status: Vec::new(),
            font_lock: Vec::new(),
            signs: Vec::new(),
            changes: Vec::new(),
            notes: Vec::new(),
            conceals: Vec::new(),
            popup: None,
            settings: Default::default(),
        };
        let shown = |numbers| {
            let area = TextArea {
                window: &window,
                marks: 2,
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
                    note: None,
                    clicks: Vec::new(),
                    origin: None,
                })
            })
        };
        // A sign goes beside the first row of its line only.
        let mut marked = window.clone();
        marked.signs = vec![Sign {
            line: 9,
            text: "!".to_owned(),
            face: "diagnostic-error".to_owned(),
        }];
        let area = TextArea {
            window: &marked,
            marks: 2,
            digits: 3,
            gutter: 0,
            numbers: LineNumbers::Off,
            composing: None,
        };
        let row = |number, continues| Row {
            continues,
            blanks: Vec::new(),
            number,
            text: String::new(),
            marks: Vec::new(),
            cursors: Vec::new(),
            current: false,
            note: None,
            clicks: Vec::new(),
            origin: None,
        };
        assert!(area.sign(&row(9, false)).is_some());
        assert!(area.sign(&row(9, true)).is_none());
        assert!(area.sign(&row(8, false)).is_none());
        assert_eq!(shown(LineNumbers::Absolute), ["  9", " 10", " 13"]);
        assert_eq!(shown(LineNumbers::Relative), ["  1", " 10", "  3"]);
        assert_eq!(shown(LineNumbers::Off), ["", "", ""]);
    }
}
