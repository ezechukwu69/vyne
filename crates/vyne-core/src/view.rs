//! What a client draws, described without fonts, colours or pixels.
//!
//! A frame is a grid of rows and columns that the client reports with
//! [`Event::Resize`](crate::Event::Resize). Text is given as spans that name faces,
//! and positions within a line are byte offsets into its text.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::selection::Selection;
use crate::text::Text;
use crate::theme::face;

/// Everything one session sees.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub rows: u16,
    pub columns: u16,
    /// In the order that moving between windows visits them.
    pub windows: Vec<WindowView>,
    pub bottom: Bottom,
    /// Further elements, for plugins. None exist yet.
    #[serde(default)]
    pub elements: Vec<Element>,
}

/// A rectangle of the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub row: u16,
    pub column: u16,
    pub rows: u16,
    pub columns: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowView {
    pub id: u64,
    /// The last row is for the mode line.
    pub area: Area,
    pub focused: bool,
    pub lines: Vec<Line>,
    pub mode_line: Vec<Span>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Counted from one. Zero for the minibuffer.
    pub number: u64,
    pub spans: Vec<Span>,
    /// A face for the whole row, behind the spans.
    #[serde(default)]
    pub face: Option<String>,
    #[serde(default)]
    pub cursors: Vec<Cursor>,
}

impl Line {
    /// The line's text without faces.
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// A byte offset into the line's text; its length means after the last byte.
    pub at: usize,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub face: String,
}

impl Span {
    pub fn new(text: impl Into<String>, face: &str) -> Self {
        Self {
            text: text.into(),
            face: face.to_owned(),
        }
    }
}

/// The rows below the windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bottom {
    #[serde(default)]
    pub prompt: Option<PromptView>,
    /// The message area. Hidden while a prompt is open.
    #[serde(default)]
    pub message: Option<String>,
}

/// A question, with the vertical list of answers to choose from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptView {
    pub label: String,
    pub input: Line,
    /// The entries in sight.
    pub candidates: Vec<CandidateView>,
    /// How many entries match what was typed, and how many there are.
    pub matches: usize,
    pub total: usize,
    /// Which match is chosen, counted from one. `None` means the input itself.
    #[serde(default)]
    pub selected: Option<usize>,
    /// Entries are still on their way.
    #[serde(default)]
    pub loading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateView {
    pub text: String,
    #[serde(default)]
    pub annotation: String,
    pub selected: bool,
}

/// A piece of user interface other than text windows and the minibuffer. Kinds are
/// names, so that new ones can be added; a client says which it can draw and is
/// sent no others. Nothing produces elements yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Element {
    pub kind: String,
    /// The version of this kind's description.
    pub version: u32,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub children: Vec<Element>,
}

impl View {
    /// Drops elements of kinds that are not in `supported`, with what they contain.
    pub fn retain_elements(&mut self, supported: &BTreeSet<String>) {
        fn retain(elements: &mut Vec<Element>, supported: &BTreeSet<String>) {
            elements.retain(|element| supported.contains(&element.kind));
            for element in elements {
                retain(&mut element.children, supported);
            }
        }
        retain(&mut self.elements, supported);
    }
}

/// The number of user-visible characters between the start of the line and `at`.
pub(crate) fn column(text: &Text, at: usize) -> usize {
    let mut position = text.line_range(text.line_of(at)).start;
    let mut column = 0;
    while position < at {
        position = text.next_grapheme_boundary(position);
        column += 1;
    }
    column
}

/// The position `column` characters into a line, or its end if it is shorter.
pub(crate) fn at_column(text: &Text, line: usize, column: usize) -> usize {
    let range = text.line_range(line);
    let mut position = range.start;
    for _ in 0..column {
        let next = text.next_grapheme_boundary(position);
        if next > range.end {
            break;
        }
        position = next;
    }
    position
}

/// One line from its character `left` onwards, at most `width` characters, showing
/// the selections that touch it.
pub(crate) fn line(
    text: &Text,
    number: usize,
    left: usize,
    width: usize,
    selection: Option<&Selection>,
) -> Line {
    let start = at_column(text, number, left);
    let end = at_column(text, number, left.saturating_add(width));
    let ranges = selection.map(Selection::ranges).unwrap_or_default();
    // Cut the text wherever a selection starts or ends.
    let mut cuts = vec![start, end];
    for range in ranges {
        for at in [range.start(), range.end()] {
            if at > start && at < end {
                cuts.push(at);
            }
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let spans = cuts
        .windows(2)
        .map(|piece| {
            let selected = ranges
                .iter()
                .any(|range| range.start() <= piece[0] && range.end() >= piece[1]);
            let face = if selected {
                face::SELECTION
            } else {
                face::TEXT
            };
            let text = text
                .slice(piece[0]..piece[1])
                .expect("cuts are character boundaries");
            Span::new(text, face)
        })
        .collect();
    let primary = selection.map(Selection::primary_index);
    let cursors = ranges
        .iter()
        .enumerate()
        .filter(|(_, range)| range.head >= start && range.head <= end)
        .map(|(index, range)| Cursor {
            at: range.head - start,
            primary: Some(index) == primary,
        })
        .collect();
    Line {
        number: number as u64 + 1,
        spans,
        face: None,
        cursors,
    }
}
