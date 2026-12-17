//! The words of the lines below the text: the status line, the message area and the
//! count of a prompt.

use vyne_protocol::{Prompt, Search, Segment, TextWindow, View};

use crate::layout::numbered;

/// Text that stays on one line.
pub fn one_line(text: &str) -> String {
    text.replace(['\n', '\r', '\u{2028}', '\u{2029}'], " ")
}

/// Text that cannot command the terminal it is printed on.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\t' {
                char::REPLACEMENT_CHARACTER
            } else {
                c
            }
        })
        .collect()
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

/// Where the cursor is, as `line:column`, the line counting from one and the column from
/// `from`, and how many
/// selections there are if more than one. The column counts characters; of a line
/// that is not shown whole it cannot be known, and bytes are counted.
pub fn position(window: &TextWindow, from: u64) -> String {
    let cursor = window.cursor;
    let column = numbered(window)
        .find(|&(number, line)| number == cursor.line && line.start == 0)
        .map(|(_, line)| line)
        .and_then(|line| line.text.get(..usize::try_from(cursor.column).ok()?))
        .map_or(cursor.column, |before| before.chars().count() as u64);
    let mut shown = format!("{}:{}", cursor.line + 1, column + from);
    let selected = window.selected.max(window.selections.len() as u64);
    if selected > 1 {
        shown.push_str(&format!("  {selected} sel"));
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
/// carry out, `composing` what an input method is composing into a search, and
/// `slow` whether a command has been waited for long enough to say so.
pub fn message_area(view: &View, error: Option<&str>, composing: &str, slow: bool) -> Vec<Words> {
    let mut shown = Vec::new();
    if let Some(found) = &view.search {
        shown.push(search(found, composing));
    }
    match error {
        Some(error) => shown.push(words(error, "error")),
        None => shown.extend(view.message.as_ref().map(|text| words(text, "text"))),
    }
    if !view.keys.is_empty() {
        shown.push(words(&view.keys, "text"));
    }
    if let Some(command) = view.running.as_ref().filter(|_| slow) {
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

/// The fewest columns a row of keys is laid out in as the design has them, and how many
/// lines that makes: six to a line, two lines at the most.
pub fn key_grid(count: usize) -> (usize, usize) {
    match count {
        0 => (0, 0),
        1..=6 => (count, 1),
        _ => (count.div_ceil(2).max(1), 2),
    }
}

/// The columns of a row of keys in a width of so many columns of text: six where the
/// words fit in a sixth, else the fewest there are.
pub fn key_columns(keys: &[vyne_protocol::KeyAction], width: usize) -> usize {
    let longest = keys
        .iter()
        .map(|key| key.key.chars().count() + key.label.chars().count() + 4)
        .max()
        .unwrap_or(1);
    key_grid(keys.len())
        .0
        .max((width / longest.max(1)).clamp(1, 6))
}

/// The caps a key sequence is drawn as: one for each key, but a sequence that starts with
/// a chord such as `C-c C-s` or `C-c a f` is one, as the design has it.
pub fn caps(keys: &str) -> Vec<&str> {
    let chord = |key: &str| key.len() > 2 && key.as_bytes()[1] == b'-';
    if keys.split_whitespace().next().is_some_and(chord) {
        vec![keys.trim()]
    } else {
        keys.split_whitespace().collect()
    }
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
    // While more is asked for, the last numbers stay: words in their place at every
    // key would flicker and move what is typed.
    if prompt.loading && prompt.matches == 0 {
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

/// A segment of a status line as it is to be drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    /// The text cut where its face changes, each stretch with its face, which is empty
    /// for the segment's own: see [`Shown::pieces`].
    pub spans: Vec<(String, String)>,
    /// Whether it stands at the right end of the line.
    pub right: bool,
    /// Whether to mark it as having unsaved changes.
    pub modified: bool,
    /// Whether to set it apart as a label.
    pub label: bool,
    /// Its name, and whether a click on it, or `status-items`, runs something.
    pub name: String,
    pub action: bool,
}

impl Shown {
    /// The text cut where its face changes, with the face of each piece, which is empty
    /// for the segment's own. A shortened text has what is left of them.
    pub fn pieces(&self) -> Vec<(String, &str)> {
        let mut rest = self.text.chars();
        let mut pieces: Vec<(String, &str)> = self
            .spans
            .iter()
            .map(|(text, face)| {
                let piece = rest.by_ref().take(text.chars().count()).collect();
                (piece, face.as_str())
            })
            .collect();
        pieces.push((rest.collect(), ""));
        pieces.retain(|(piece, _)| !piece.is_empty());
        pieces
    }

    /// Part of it: the characters of `text`, which begins after `before` of them.
    fn part(&self, text: &str, mut before: usize) -> Self {
        let spans = self.spans.iter().map(|(span, face)| {
            let gone = before.min(span.chars().count());
            before -= gone;
            (span.chars().skip(gone).collect(), face.clone())
        });
        Self {
            text: text.to_owned(),
            spans: spans.collect(),
            ..self.clone()
        }
    }
}

/// The segments drawn as labels, where a renderer has them, and those of the version control
/// package, which are named `vc-...`.
const LABELS: [&str; 3] = ["git", "diagnostics", "agents"];
/// The columns a label's sides take.
const LABEL: usize = 2;
/// What a segment puts between chips it says in one text.
const CHIP_GAP: char = '\u{2063}';
/// The columns left between two segments.
const BETWEEN: usize = 2;
/// The columns the mark of unsaved changes takes after a segment.
const MARK: usize = 2;
/// The fewest columns it is worth shortening a segment to.
const LEAST: usize = 4;

/// The columns segments take, with those between them.
pub fn width(shown: &[Shown]) -> usize {
    let between = BETWEEN * shown.len().saturating_sub(1);
    shown.iter().map(wide).sum::<usize>() + between
}

fn wide(one: &Shown) -> usize {
    let mark = if one.modified { MARK } else { 0 };
    let label = if one.label { LABEL } else { 0 };
    one.text.chars().count() + mark + label
}

/// The segments of a window's status line that there is room for in so many columns,
/// as [`fitted`] chooses them.
pub fn segments(window: &TextWindow, columns: usize, nano: bool) -> Vec<Shown> {
    let usual = |name: &str, right, priority| Segment {
        name: name.to_owned(),
        text: String::new(),
        spans: Vec::new(),
        right,
        priority,
        action: false,
        label: String::new(),
    };
    // What to show of a server that says nothing of the line.
    let own = [
        usual("buffer", false, 1),
        usual("position", true, 2),
        usual("modes", true, 6),
    ];
    let said = if window.status.is_empty() {
        &own[..]
    } else {
        &window.status
    };
    fitted(said, window, columns, nano)
}

/// The segments that are about the editor, not the window they stand in.
const GLOBAL: [&str; 2] = ["agents", "agent-step"];

/// Those of a line's segments that there is room for in so many columns, in order,
/// the ones Vyne writes itself being of this window. Where there is too little, the
/// one of the highest priority number is shortened, or left out once little of it
/// would be left.
/// In the nano style a column counts from zero, as Emacs counts it, nothing is a
/// label, and the position stands at the far end.
pub fn fitted(said: &[Segment], window: &TextWindow, columns: usize, nano: bool) -> Vec<Shown> {
    // A badge says of unsaved changes what the mark would.
    let badged = said.iter().any(|segment| segment.name == "badge");
    let mut shown: Vec<(u8, Shown)> = said
        .iter()
        .filter_map(|segment| {
            let name = segment.name.as_str();
            // What is about the whole editor is said once, on the line of the window with the keyboard.
            if !window.focused && GLOBAL.contains(&name) {
                return None;
            }
            let modified = name == "buffer" && window.modified && !badged;
            let text = match name {
                _ if !segment.text.is_empty() => one_line(&segment.text),
                "buffer" => one_line(&window.name),
                "position" => position(window, u64::from(!nano)),
                "modes" => modes(window)?,
                _ => return None,
            };
            let right = segment.right;
            let one = Shown {
                text,
                spans: segment.spans.clone(),
                right,
                modified,
                label: !nano && (LABELS.contains(&name) || name.starts_with("vc-")),
                name: segment.name.clone(),
                action: segment.action,
            };
            Some((segment.priority, one))
        })
        .collect();
    if nano {
        shown.sort_by_key(|(_, one)| one.name == "position");
    }
    loop {
        let between = BETWEEN * shown.len().saturating_sub(1);
        let used = shown.iter().map(|(_, one)| wide(one)).sum::<usize>() + between;
        let over = used.saturating_sub(columns);
        let least = shown.iter().enumerate().max_by_key(|(_, one)| one.0);
        let Some((at, _)) = least.filter(|_| over > 0) else {
            break;
        };
        let one = &mut shown[at].1;
        let kept = one.text.chars().count().saturating_sub(over);
        if kept < LEAST && shown.len() > 1 {
            shown.remove(at);
            continue;
        }
        let one = &mut shown[at].1;
        let start = one.text.chars().take(kept.saturating_sub(1));
        one.text = start.chain(['…']).collect();
        break;
    }
    // A segment that says several chips has the gap between them: one of each.
    shown
        .into_iter()
        .flat_map(|(_, one)| {
            let mut before = 0;
            let parts: Vec<Shown> = one
                .text
                .split(CHIP_GAP)
                .map(|text| {
                    let part = one.part(text, before);
                    before += text.chars().count() + 1;
                    part
                })
                .collect();
            parts
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vyne_protocol::{Element, Line, Position, Selected};

    use super::*;

    #[test]
    fn control_characters_are_not_printed() {
        assert_eq!(
            printable("a\u{1b}[2J\tb\u{9b}\r"),
            "a\u{fffd}[2J\tb\u{fffd}\u{fffd}"
        );
    }

    fn window() -> TextWindow {
        TextWindow {
            surface: None,
            terminal: None,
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
                folded: 0,
                indent: 0,
            }],
            cursor: Position { line: 2, column: 3 },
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
        }
    }

    #[test]
    fn a_segment_that_can_be_clicked_keeps_its_name_to_say_so() {
        let one = |name: &str, action| Segment {
            name: name.to_owned(),
            text: name.to_owned(),
            spans: Vec::new(),
            right: true,
            priority: 1,
            action,
            label: String::new(),
        };
        let shown = fitted(
            &[one("clock", true), one("plain", false)],
            &window(),
            40,
            false,
        );
        let named: Vec<_> = shown.iter().map(|s| (s.name.as_str(), s.action)).collect();
        assert_eq!(named, [("clock", true), ("plain", false)]);
    }

    #[test]
    fn a_segment_about_the_editor_stands_only_on_the_focused_windows_line() {
        let mut window = window();
        window.status = vec![Segment {
            name: "agents".to_owned(),
            text: "1 agent needs you".to_owned(),
            spans: Vec::new(),
            right: true,
            priority: 6,
            action: false,
            label: String::new(),
        }];
        assert_eq!(fitted(&window.status, &window, 40, false).len(), 1);
        window.focused = false;
        assert!(fitted(&window.status, &window, 40, false).is_empty());
    }

    #[test]
    fn the_least_important_segment_gives_way_first() {
        let segment = |name: &str, text: &str, priority| Segment {
            name: name.to_owned(),
            text: text.to_owned(),
            spans: Vec::new(),
            right: false,
            priority,
            action: false,
            label: String::new(),
        };
        let mut window = window();
        window.status = vec![
            segment("buffer", "", 1),
            segment("long", "abcdefghij", 8),
            segment("position", "", 2),
        ];
        window.modified = true;
        let texts = |columns| {
            let shown = segments(&window, columns, false);
            shown.into_iter().map(|one| one.text).collect::<Vec<_>>()
        };
        // "a" and its mark, ten more and "3:3", with two between each.
        assert_eq!(texts(20), ["a", "abcdefghij", "3:3"]);
        assert_eq!(texts(17), ["a", "abcdef…", "3:3"]);
        assert_eq!(texts(13), ["a", "3:3"]);
        assert_eq!(texts(5), ["a"]);
    }

    #[test]
    fn the_nano_style_has_a_badge_for_the_mark_and_no_labels() {
        let segment = |name: &str, text: &str| Segment {
            name: name.to_owned(),
            text: text.to_owned(),
            spans: Vec::new(),
            right: false,
            priority: 1,
            action: false,
            label: String::new(),
        };
        let mut window = window();
        window.modified = true;
        let said = [
            segment("badge", " ** "),
            segment("buffer", ""),
            segment("position", ""),
            segment("vc-x", "x"),
        ];
        let shown = fitted(&said, &window, 40, true);
        let texts: Vec<_> = shown.iter().map(|one| one.text.as_str()).collect();
        assert_eq!(texts, [" ** ", "a", "x", "3:2"]);
        assert!(shown.iter().all(|one| !one.modified && !one.label));
    }

    #[test]
    fn a_segments_faces_are_cut_with_its_text() {
        let span = |text: &str, face: &str| (text.to_owned(), face.to_owned());
        let said = [Segment {
            name: "vc-é".to_owned(),
            text: "é 1\u{2063}ab 22".to_owned(),
            spans: vec![
                span("é ", "error"),
                span("1\u{2063}a", "info"),
                span("b ", ""),
            ],
            right: false,
            priority: 1,
            action: false,
            label: String::new(),
        }];
        let pieces = |columns| {
            let shown = fitted(&said, &window(), columns, false);
            let faced = |one: &Shown| {
                let pieces = one.pieces().into_iter();
                let pieces = pieces.map(|(text, face)| format!("{face}:{text}"));
                pieces.collect::<Vec<_>>().join("|")
            };
            shown.iter().map(faced).collect::<Vec<_>>()
        };
        assert_eq!(pieces(40), ["error:é |info:1", "info:a|:b |:22"]);
        // Nine characters and a label's sides: two do not fit.
        assert_eq!(pieces(9), ["error:é |info:1", "info:a|:b…"]);
    }

    #[test]
    fn the_position_counts_characters_from_one() {
        let mut window = window();
        assert_eq!(position(&window, 1), "3:3");
        // The nano style counts the column from zero.
        assert_eq!(position(&window, 0), "3:2");
        let at = window.cursor;
        let selected = Selected {
            anchor: at,
            head: at,
            primary: true,
        };
        window.selections = vec![selected, selected];
        assert_eq!(position(&window, 1), "3:3  2 sel");
        // Those out of sight count too.
        window.selected = 7;
        assert_eq!(position(&window, 1), "3:3  7 sel");
        window.selected = 0;
        // Off the lines shown there is only the byte to go by.
        window.cursor = Position { line: 0, column: 3 };
        window.selections.clear();
        assert_eq!(position(&window, 1), "1:4");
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
            workspaces: Vec::new(),
            workspace_status: Vec::new(),
            key_row: Vec::new(),
        };
        assert_eq!(message_area(&view, None, "", false), []);
        assert_eq!(key_grid(3), (3, 1));
        assert_eq!(caps("C-c C-s"), ["C-c C-s"]);
        assert_eq!(caps("C-c a f"), ["C-c a f"]);
        assert_eq!(caps("n C-g"), ["n", "C-g"]);
        assert_eq!(key_grid(12), (6, 2));
        assert_eq!(key_grid(8), (4, 2));
        assert_eq!(key_grid(14), (7, 2));
        view.documentation = Some("(f x): Do.".to_owned());
        assert_eq!(message_area(&view, None, "", false)[0].text, "(f x): Do.");
        // A command not yet waited for long takes nothing's place.
        view.running = Some("run-hooks".to_owned());
        assert_eq!(message_area(&view, None, "", false)[0].text, "(f x): Do.");
        view.running = None;
        view.message = Some("saved".to_owned());
        view.keys = "C-x".to_owned();
        assert_eq!(
            message_area(&view, None, "", false),
            [words("saved", "text"), words("C-x", "text")]
        );
        assert_eq!(
            message_area(&view, Some("no"), "", false)[0],
            words("no", "error")
        );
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
            message_area(&view, None, "c", true),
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
            narrowed: 0,
            candidates: Vec::new(),
            first: 0,
            selected: Some(2),
            matches: 128,
            loading: false,
            preview: String::new(),
            preview_faces: Vec::new(),
        };
        assert_eq!(count(&prompt), "3/128");
        prompt.selected = None;
        assert_eq!(count(&prompt), "0/128");
        prompt.loading = true;
        assert_eq!(count(&prompt), "0/128");
        prompt.matches = 0;
        assert_eq!(count(&prompt), "reading…");
    }
}
