//! What a session's client is to show, taken from the editor's state.

use vyne_core::{Editor, SessionId, Text};
use vyne_protocol::{Candidate, Element, Line, Position, Prompt, Selected, TextWindow, View};

/// The most bytes of one line sent. A longer line is sent in part, around the
/// cursor if that is on it.
pub const LINE_BYTES: usize = 4096;
/// The most selections sent.
pub const SELECTIONS: usize = 10_000;
/// How many of a prompt's candidates are sent at a time.
pub const PAGE: usize = 10;

/// `seen` is the number of the last request taken from the client.
pub fn view(editor: &Editor, session: SessionId, seen: u64) -> Option<View> {
    let state = editor.session(session)?;
    let window = state.window();
    let open = editor.buffer(window.buffer)?;
    let buffer = open.buffer();
    let text = buffer.text();
    let selection = buffer.selection(window.view)?;
    let head = selection.primary().head;
    let first = editor.first_line(session)?;
    let last = (first + window.rows).min(text.line_count());

    let lines: Vec<Line> = (first..last).map(|line| part(text, line, head)).collect();
    let shown = text.line_range(first).start..=text.line_range(last - 1).end;
    let at = |offset: usize| {
        let line = text.line_of(offset);
        Position {
            line: line as u64,
            column: (offset - text.line_range(line).start) as u64,
        }
    };
    // Ranges are in order and do not overlap, so their ends are in order too.
    let ranges = selection.ranges();
    let from = ranges.partition_point(|range| range.end() < *shown.start());
    let selections = ranges[from..]
        .iter()
        .enumerate()
        .take_while(|(_, range)| range.start() <= *shown.end())
        .take(SELECTIONS)
        .map(|(index, range)| Selected {
            anchor: at(range.anchor),
            head: at(range.head),
            primary: from + index == selection.primary_index(),
        })
        .collect();

    let keys: Vec<String> = state
        .pending_keys()
        .iter()
        .map(ToString::to_string)
        .collect();
    Some(View {
        seen,
        root: Element::Window(TextWindow {
            buffer: window.buffer.0,
            name: open.name().to_owned(),
            modified: buffer.is_modified(),
            revision: buffer.version().number(),
            first_line: first as u64,
            line_count: text.line_count() as u64,
            lines,
            cursor: at(head),
            selections,
        }),
        running: state.running_command().map(str::to_owned),
        keys: keys.join(" "),
        message: state.echo().map(str::to_owned),
        prompt: state.prompt().map(prompt_view),
        opening: editor
            .opening(session)
            .map(|path| path.display().to_string()),
    })
}

/// A prompt, with the page of candidates that holds the selected one.
fn prompt_view(prompt: &vyne_core::Prompt) -> Prompt {
    let cut = |text: &str| text[..text.floor_char_boundary(LINE_BYTES)].to_owned();
    let input = prompt.input();
    // Of a very long input, the part ending where the cursor is.
    let cursor = prompt.cursor();
    let start = input.ceil_char_boundary(cursor.saturating_sub(LINE_BYTES / 2));
    let first = prompt
        .selected()
        .map_or(0, |selected| selected / PAGE * PAGE);
    Prompt {
        label: cut(prompt.label()),
        input: cut(&input[start..]),
        cursor: (cursor - start) as u64,
        candidates: prompt
            .candidates_from(first)
            .take(PAGE)
            .map(|candidate| Candidate {
                text: cut(&candidate.text),
                note: cut(&candidate.note),
            })
            .collect(),
        first: first as u64,
        selected: prompt.selected().map(|selected| selected as u64),
        matches: prompt.matches() as u64,
        loading: prompt.is_loading(),
    }
}

/// A line, or if it is very long a part of it: the one holding `head`, or else its
/// beginning.
fn part(text: &Text, line: usize, head: usize) -> Line {
    let range = text.line_range(line);
    let far = range.contains(&head) || head == range.end;
    let start = if far && head - range.start >= LINE_BYTES {
        text.floor_char_boundary(head - LINE_BYTES / 2)
    } else {
        range.start
    };
    let end = if range.end - start > LINE_BYTES {
        text.floor_char_boundary(start + LINE_BYTES)
    } else {
        range.end
    };
    Line {
        start: (start - range.start) as u64,
        text: text.slice(start..end).expect("within the line"),
        cut: end < range.end,
    }
}
