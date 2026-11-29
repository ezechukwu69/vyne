//! The words of the lines below the text: the status line, the message area and the
//! count of a prompt.
//!
//! The status line is a stand-in: the plan has Scheme lay it out (M18, M24), and
//! the server describes none yet.

use vyne_protocol::{Prompt, Search, TextWindow, View};

/// Text that stays on one line.
pub fn one_line(text: &str) -> String {
    text.replace(['\n', '\r', '\u{2028}', '\u{2029}'], " ")
}

/// Words, and the face to show them in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    pub face: &'static str,
}

fn words(text: impl Into<String>, face: &'static str) -> Words {
    Words {
        text: text.into(),
        face,
    }
}

/// Where the cursor is, as `line:column`, both counting from one, and how many
/// selections there are if more than one. The column counts characters; of a line
/// that is not shown whole it cannot be known, and bytes are counted.
pub fn position(window: &TextWindow) -> String {
    let cursor = window.cursor;
    let column = cursor
        .line
        .checked_sub(window.first_line)
        .and_then(|index| window.lines.get(usize::try_from(index).ok()?))
        .filter(|line| line.start == 0)
        .and_then(|line| line.text.get(..usize::try_from(cursor.column).ok()?))
        .map_or(cursor.column, |before| before.chars().count() as u64);
    let mut shown = format!("{}:{}", cursor.line + 1, column + 1);
    if window.selections.len() > 1 {
        shown.push_str(&format!("  {} sel", window.selections.len()));
    }
    shown
}

/// A search: what is looked for and what has come of it.
fn search(search: &Search, composing: &str) -> Words {
    let mut shown = String::new();
    for (so, word) in [
        (search.failing, "Failing "),
        (search.wrapped, "Wrapped "),
        (search.regex, "Regexp "),
    ] {
        if so {
            shown.push_str(word);
        }
    }
    let backward = if search.forward { "" } else { " backward" };
    shown.push_str(&format!("I-search{backward}: {}{composing}", search.query));
    if let Some(error) = &search.error {
        shown.push_str(&format!("  [{error}]"));
    }
    if let Some(total) = search.total {
        let more = if search.more { "+" } else { "" };
        let number = search
            .number
            .map_or_else(|| "-".to_owned(), |number| number.to_string());
        shown.push_str(&format!("  [{number}/{total}{more}]"));
    }
    if !search.folds {
        shown.push_str("  [exact case]");
    }
    if search.pending {
        shown.push('…');
    }
    let wrong = search.failing || search.error.is_some();
    words(shown, if wrong { "error" } else { "text" })
}

/// What the message area shows, in order. `error` is a request the server could not
/// carry out, and `composing` what an input method is composing into a search.
pub fn message_area(view: &View, error: Option<&str>, composing: &str) -> Vec<Words> {
    let mut shown = Vec::new();
    if let Some(found) = &view.search {
        shown.push(search(found, composing));
    }
    match error {
        Some(error) => shown.push(words(error, "error")),
        None => shown.extend(view.message.as_ref().map(|text| words(text, "text"))),
    }
    if !view.keys.is_empty() {
        shown.push(words(format!("{}-", view.keys), "text"));
    }
    if let Some(command) = &view.running {
        shown.push(words(format!("waiting for {command}"), "muted"));
    }
    if let Some(path) = &view.opening {
        shown.push(words(format!("opening {path}"), "muted"));
    }
    // Only when there is nothing else to say.
    if shown.is_empty() {
        let documentation = view.documentation.as_deref();
        shown.extend(documentation.map(|line| words(line.replace(['\r', '\n'], " "), "muted")));
    }
    shown
}

/// The least of a window's height a scrollbar's mark takes, so that it can be seen.
const LEAST_MARK: f32 = 0.05;

/// Where a scrollbar's mark starts and how long it is, as shares of the window's
/// height, for a window of so many rows starting at a line of a buffer of so many.
/// None when all of the buffer is shown.
pub fn scrollbar(first: u64, rows: u32, lines: u64) -> Option<(f32, f32)> {
    let rows = u64::from(rows);
    if rows == 0 || (first == 0 && lines <= rows) {
        return None;
    }
    // A window scrolled past the end shows lines there are none of.
    let whole = lines.max(first.saturating_add(rows)) as f64;
    let long = ((rows as f64 / whole) as f32).max(LEAST_MARK);
    let start = ((first as f64 / whole) as f32).min(1. - long);
    Some((start, long))
}

/// Which candidate of how many is chosen.
pub fn count(prompt: &Prompt) -> String {
    if prompt.loading {
        return "reading…".to_owned();
    }
    let at = prompt.selected.map_or(0, |selected| selected + 1);
    format!("{at}/{}", prompt.matches)
}

/// What the buffer's modes are called, on one line, if it has any.
pub fn modes(window: &TextWindow) -> Option<String> {
    let modes = window.modes.join("  ");
    (!modes.is_empty()).then(|| modes.replace(['\r', '\n'], " "))
}

#[cfg(test)]
mod tests {
    use vyne_protocol::{Element, Line, Position, Selected};

    use super::*;

    fn window() -> TextWindow {
        TextWindow {
            id: 0,
            rows: 0,
            buffer: 0,
            name: "a".to_owned(),
            modified: false,
            revision: 0,
            first_line: 2,
            line_count: 3,
            lines: vec![Line {
                start: 0,
                text: "héllo".to_owned(),
                cut: false,
                continues: false,
            }],
            cursor: Position { line: 2, column: 3 },
            selections: Vec::new(),
            focused: true,
            offset: 0,
            highlights: Vec::new(),
            font_lock: Vec::new(),
            settings: Default::default(),
            modes: Vec::new(),
        }
    }

    #[test]
    fn the_position_counts_characters_from_one() {
        let mut window = window();
        assert_eq!(position(&window), "3:3");
        let at = window.cursor;
        let selected = Selected {
            anchor: at,
            head: at,
            primary: true,
        };
        window.selections = vec![selected, selected];
        assert_eq!(position(&window), "3:3  2 sel");
        // Off the lines shown there is only the byte to go by.
        window.cursor = Position { line: 0, column: 3 };
        window.selections.clear();
        assert_eq!(position(&window), "1:4");
    }

    #[test]
    fn a_scrollbar_marks_the_lines_shown() {
        assert_eq!(scrollbar(0, 10, 10), None);
        assert_eq!(scrollbar(0, 0, 100), None);
        assert_eq!(scrollbar(0, 10, 40), Some((0., 0.25)));
        assert_eq!(scrollbar(30, 10, 40), Some((0.75, 0.25)));
        assert_eq!(scrollbar(30, 10, 31), Some((0.75, 0.25)));
        assert_eq!(scrollbar(999, 1, 1000), Some((0.95, LEAST_MARK)));
    }

    #[test]
    fn the_message_area_says_what_is_going_on() {
        let mut view = View {
            seen: 1,
            root: Element::Window(window()),
            running: None,
            keys: String::new(),
            message: None,
            opening: None,
            prompt: None,
            search: None,
            hints: Vec::new(),
            menu: None,
            documentation: None,
        };
        assert_eq!(message_area(&view, None, ""), []);
        view.documentation = Some("(f x): Do.".to_owned());
        assert_eq!(message_area(&view, None, "")[0].text, "(f x): Do.");
        view.message = Some("saved".to_owned());
        view.keys = "C-x".to_owned();
        assert_eq!(
            message_area(&view, None, ""),
            [words("saved", "text"), words("C-x-", "text")]
        );
        assert_eq!(message_area(&view, Some("no"), "")[0], words("no", "error"));
        view.message = None;
        view.keys.clear();
        view.running = Some("undo".to_owned());
        view.search = Some(Search {
            query: "ab".to_owned(),
            forward: false,
            regex: true,
            folds: false,
            wrapped: true,
            failing: true,
            pending: false,
            error: None,
            number: Some(2),
            total: Some(9),
            more: true,
        });
        assert_eq!(
            message_area(&view, None, "c"),
            [
                words(
                    "Failing Wrapped Regexp I-search backward: abc  [2/9+]  [exact case]",
                    "error"
                ),
                words("waiting for undo", "muted"),
            ]
        );
    }

    #[test]
    fn a_prompt_counts_its_candidates() {
        let mut prompt = Prompt {
            label: String::new(),
            input: String::new(),
            cursor: 0,
            candidates: Vec::new(),
            first: 0,
            selected: Some(2),
            matches: 128,
            loading: false,
            preview: String::new(),
        };
        assert_eq!(count(&prompt), "3/128");
        prompt.selected = None;
        assert_eq!(count(&prompt), "0/128");
        prompt.loading = true;
        assert_eq!(count(&prompt), "reading…");
    }
}
