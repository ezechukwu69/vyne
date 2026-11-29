//! What a session's client is to show, taken from the editor's state, and what of it
//! a client can be sent.

use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};

use vyne_core::{
    DARK_THEME, Divide, Editor, LIGHT_THEME, LOCAL_NAMES, Layout, MATCH_FACE, Rows, SEARCH_FACE,
    SearchStatus, Session, SessionId, Setting, Text, WRAPPED_BYTES, Window,
};
use vyne_protocol::{
    BELOW, Candidate, Capabilities, DIVIDE, Element, FLOAT, Face, Highlight, KeyHint, Line,
    MAX_ELEMENT_DEPTH, MAX_VALUE_DEPTH, Menu, MenuEntry, Node, Position, Prompt, RIGHT, SHARE,
    SPLIT, Search, Selected, Style, TextWindow, Theme, Value, View,
};

/// The most bytes of one line sent. A longer line is sent in part, around the
/// cursor if that is on it.
pub const LINE_BYTES: usize = 4096;
/// The most selections sent, shared among the windows.
pub const SELECTIONS: usize = 10_000;
/// The most stretches of font lock sent, shared among the windows.
const LOCKED: usize = 5_000;
/// The most text looked through for font lock, in bytes counted once for each rule
/// and line, shared among the windows. Past it, the later rules are left out.
const LOOKED: usize = 2 << 20;
/// How many lines a view may hold, over all its windows, before each is sent in
/// shorter parts than [`LINE_BYTES`], so that the view still fits in one message.
const LINES: usize = 1001;
/// How many of a prompt's candidates are sent at a time, unless the setting
/// [`PAGE_SETTING`] says otherwise.
pub const PAGE: usize = 10;
/// The setting for how many of a prompt's candidates are shown at a time.
pub const PAGE_SETTING: &str = "candidate-rows";
/// The most candidates sent at a time, whatever the setting says.
pub const PAGE_MOST: usize = 100;
/// The most keys said to follow a prefix.
pub const HINTS: usize = 200;

/// How many candidates a page of a prompt holds.
fn page(editor: &Editor) -> usize {
    match editor.style().setting(PAGE_SETTING) {
        Some(&Setting::Integer(rows)) => {
            usize::try_from(rows.max(1)).map_or(PAGE_MOST, |rows| rows.min(PAGE_MOST))
        }
        _ => PAGE,
    }
}

/// The themes and settings in force, as a client is told of them.
pub fn style(editor: &Editor) -> Style {
    let style = editor.style();
    let theme = |setting| {
        style.chosen(setting).map(|theme| Theme {
            name: theme.name.clone(),
            faces: theme
                .faces
                .iter()
                .map(|(name, face)| {
                    let face = Face {
                        foreground: face.foreground,
                        background: face.background,
                        bold: face.bold,
                        italic: face.italic,
                        weight: face.weight,
                        underline: face.underline,
                    };
                    (name.clone(), face)
                })
                .collect(),
        })
    };
    Style {
        light: theme(LIGHT_THEME),
        dark: theme(DARK_THEME),
        settings: style
            .settings()
            .map(|(name, value)| (name.to_owned(), setting(value)))
            .collect(),
    }
}

/// A setting's value as a client is told of it.
fn setting(value: &Setting) -> Value {
    match value {
        Setting::Bool(value) => Value::Bool(*value),
        Setting::Integer(value) => Value::Integer(*value),
        Setting::Text(value) => Value::Text(value.clone()),
    }
}

/// What each window of a view may hold.
#[derive(Clone, Copy)]
struct Share {
    line_bytes: usize,
    selections: usize,
    locked: usize,
    looked: usize,
}

impl Share {
    fn of(session: &Session) -> Self {
        // A window may show one line more than it has rows.
        let lines: usize = session.windows().map(|window| window.rows + 1).sum();
        Self {
            line_bytes: LINE_BYTES * LINES / lines.max(LINES),
            selections: SELECTIONS / session.windows().count(),
            locked: LOCKED / session.windows().count(),
            looked: LOOKED / session.windows().count(),
        }
    }
}

/// The lines in sight that rules of font lock which are procedures have yet to be
/// asked about, by the rules' names.
pub type Wanted = BTreeMap<String, Vec<String>>;

/// A session's windows as they are laid out, from this part of the layout down.
fn tree(
    editor: &Editor,
    session: SessionId,
    layout: &Layout,
    share: Share,
    wanted: &mut Wanted,
) -> Option<Element> {
    Some(match layout {
        Layout::Window(id) => {
            let state = editor.session(session)?;
            let window = state.windows().find(|window| window.id == *id)?;
            Element::Window(text_window(editor, session, window, share, wanted)?)
        }
        Layout::Split {
            divide,
            share: second_share,
            first,
            second,
        } => {
            let divide = match divide {
                Divide::Below => BELOW,
                Divide::Right => RIGHT,
            };
            Element::Node(Node {
                kind: SPLIT.to_owned(),
                version: 1,
                attributes: BTreeMap::from([
                    (DIVIDE.to_owned(), Value::Text(divide.to_owned())),
                    (SHARE.to_owned(), Value::Integer(i64::from(*second_share))),
                ]),
                children: vec![
                    tree(editor, session, first, share, wanted)?,
                    tree(editor, session, second, share, wanted)?,
                ],
            })
        }
    })
}

/// What one of a session's windows shows.
fn text_window(
    editor: &Editor,
    session: SessionId,
    window: &Window,
    share: Share,
    wanted: &mut Wanted,
) -> Option<TextWindow> {
    let focused = editor.session(session)?.window().id == window.id;
    let open = editor.buffer(window.buffer)?;
    let buffer = open.buffer();
    let text = buffer.text();
    let selection = buffer.selection(window.view)?;
    let head = selection.primary().head;
    let first = editor.first_line_of(window)?;
    let offset = window.offset();
    // A window that starts partway into a line reaches into one more.
    let last = (first + window.rows + usize::from(offset > 0)).min(text.line_count());

    // A window that wraps its lines is filled with rows of them instead.
    let (lines, whole) = match editor.wrapping(window) {
        Some(columns) => {
            let rows = Rows { text, columns };
            let top = rows.start(editor.top_of(window)?);
            let most = window.rows + usize::from(offset > 0);
            let (lines, whole) = wrapped(rows, top, most, head, share.line_bytes);
            (lines, Some(whole))
        }
        None => {
            let lines = (first..last).map(|line| part(text, line, head, share.line_bytes));
            (lines.collect::<Vec<Line>>(), None)
        }
    };
    let last = whole.as_ref().map_or(last, |whole| first + whole.len());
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
        .take(share.selections)
        .map(|(index, range)| Selected {
            anchor: at(range.anchor),
            head: at(range.head),
            primary: from + index == selection.primary_index(),
        })
        .collect();

    // A search is the focused window's alone.
    let search = editor.search(session).filter(|_| focused);
    // What a search found is marked instead of links, which it may overlap.
    let links = open.links().iter().filter(|_| search.is_none());
    let links = links
        .filter(|link| link.start <= *shown.end() && link.end >= *shown.start())
        .map(|link| (link.clone(), LINK_FACE));
    let highlights = search
        .iter()
        .flat_map(|search| matches(search, &shown))
        .chain(links)
        .map(|(found, face)| Highlight {
            start: at(found.start),
            end: at(found.end),
            face: face.to_owned(),
        })
        .collect();

    // Each rule over all the lines in turn, so that a later one is drawn over.
    let mut left = share.looked;
    let font_lock = editor
        .locks_of(open)
        .flat_map(|lock| {
            let lines = (first..).zip(whole.as_deref().unwrap_or(&lines));
            lines.map(move |(number, line)| (lock, number, line))
        })
        .take_while(|(_, _, line)| {
            // One more for the line itself, so that empty ones count too.
            let rest = left.checked_sub(line.text.len() + 1);
            rest.inspect(|&rest| left = rest).is_some()
        })
        .flat_map(|(lock, number, line)| {
            let at = move |column: usize| Position {
                line: number as u64,
                column: line.start + column as u64,
            };
            let said = lock.asks().then(|| {
                let said = editor.font_lock_said(&lock.name, &line.text);
                if said.is_none() {
                    let lines = wanted.entry(lock.name.clone()).or_default();
                    lines.push(line.text.clone());
                }
                said.unwrap_or_default()
            });
            let said = said.unwrap_or_default().iter().cloned();
            lock.found(&line.text)
                .chain(said)
                .map(move |found| Highlight {
                    start: at(found.start),
                    end: at(found.end),
                    face: lock.face.clone(),
                })
        })
        .take(share.locked)
        .collect();

    Some(TextWindow {
        id: window.id.0,
        rows: u32::try_from(window.rows).unwrap_or(u32::MAX),
        buffer: window.buffer.0,
        name: open.name().to_owned(),
        modified: buffer.is_modified(),
        revision: buffer.version().number(),
        first_line: first as u64,
        line_count: text.line_count() as u64,
        lines,
        cursor: at(head),
        selections,
        focused,
        offset,
        highlights,
        font_lock,
        settings: editor
            .local_settings(open)
            .into_iter()
            // Clients draw with none of a script's own.
            .filter(|(name, _)| LOCAL_NAMES.contains(name))
            .map(|(name, value)| (name.to_owned(), setting(value)))
            .collect(),
        modes: open
            .modes()
            .major
            .iter()
            .chain(&open.modes().minor)
            .filter_map(|name| editor.modes().get(name))
            .map(|mode| mode.title.clone())
            .collect(),
    })
}

/// `seen` is the number of the last request taken from the client. What procedures of
/// font lock are wanted for is added to `wanted`.
pub fn view(editor: &Editor, session: SessionId, seen: u64, wanted: &mut Wanted) -> Option<View> {
    let state = editor.session(session)?;
    let share = Share::of(state);
    let mut root = tree(editor, session, &state.layout(), share, wanted)?;
    if let Some((window, size)) = state.floating() {
        let layout = Layout::Window(window);
        let over = tree(editor, session, &layout, share, wanted)?;
        let share = Value::Integer(i64::from(size));
        root = Element::Node(Node {
            kind: FLOAT.to_owned(),
            version: 1,
            attributes: BTreeMap::from([(SHARE.to_owned(), share)]),
            children: vec![root, over],
        });
    }

    // The argument typed for the next command comes before the keys of its name.
    let argument = state.argument().map(|argument| argument.to_string());
    let keys: Vec<String> = argument
        .into_iter()
        .chain(state.pending_keys().iter().map(ToString::to_string))
        .collect();
    let search = editor.search(session);
    Some(View {
        seen,
        root,
        running: state.running_command().map(str::to_owned),
        keys: keys.join(" "),
        message: state.echo().map(str::to_owned),
        prompt: state
            .prompt()
            .map(|prompt| prompt_view(prompt, page(editor))),
        opening: editor
            .opening(session)
            .map(|path| path.display().to_string()),
        search: search.as_ref().map(search_view),
        hints: editor
            .continuations(session)
            .into_iter()
            .take(HINTS)
            .map(|(key, command)| KeyHint {
                key: key.to_string(),
                command: command.map(str::to_owned),
            })
            .collect(),
        menu: state.menu().map(menu_view),
        documentation: editor
            .hint(session)
            .map(|(_, line)| line[..line.floor_char_boundary(LINE_BYTES)].to_owned()),
    })
}

fn menu_view(menu: &vyne_core::Menu) -> Menu {
    let cut = |text: &str| text[..text.floor_char_boundary(LINE_BYTES)].to_owned();
    Menu {
        title: cut(&menu.title),
        entries: menu
            .entries
            .iter()
            .take(HINTS)
            .map(|entry| {
                let keys: Vec<String> = entry.keys.iter().map(ToString::to_string).collect();
                MenuEntry {
                    group: cut(&entry.group),
                    keys: keys.join(" "),
                    description: cut(&entry.description),
                    value: cut(&entry.value),
                    active: entry.active,
                }
            })
            .collect(),
    }
}

/// The face of what leads somewhere.
const LINK_FACE: &str = "link";

/// A search's matches that reach into what is shown, in order, each with its face.
/// The current one takes the place of any it overlaps.
fn matches(
    search: &SearchStatus,
    shown: &RangeInclusive<usize>,
) -> Vec<(Range<usize>, &'static str)> {
    let reaches = |found: &Range<usize>| found.start <= *shown.end() && found.end >= *shown.start();
    // Marks are in order and do not overlap, so their ends are in order too.
    let from = search.marked.partition_point(|m| m.end < *shown.start());
    let current = search.current.as_ref();
    let apart =
        |found: &Range<usize>| current.is_none_or(|c| found.end <= c.start || found.start >= c.end);
    let mut matches: Vec<_> = search.marked[from..]
        .iter()
        .take_while(|found| found.start <= *shown.end())
        .filter(|found| apart(found) && current != Some(*found))
        .map(|found| (found.clone(), MATCH_FACE))
        .collect();
    if let Some(current) = current.filter(|current| reaches(current)) {
        let place = matches.partition_point(|(found, _)| found.start < current.start);
        matches.insert(place, (current.clone(), SEARCH_FACE));
    }
    matches
}

fn search_view(search: &SearchStatus) -> Search {
    let cut = |text: &str| text[..text.floor_char_boundary(LINE_BYTES)].to_owned();
    Search {
        query: cut(search.query),
        forward: search.forward,
        regex: search.regex,
        folds: search.folds,
        wrapped: search.wrapped,
        failing: search.failing,
        pending: search.pending,
        error: search.error.map(cut),
        number: search.number.map(|number| number as u64),
        total: search.total.map(|total| total as u64),
        more: search.more,
    }
}

/// What of a tree of elements can be sent to a client that declared `capabilities`:
/// an element that cannot is left out with all that is inside it. If that would leave
/// out the window with the focus, the window alone is sent instead.
///
/// `None` if nothing can be sent, which takes a tree without a window.
pub fn fit(root: Element, capabilities: &Capabilities) -> Option<Element> {
    match root.focused_window() {
        Some(focus) if !keeps(&root, focus, capabilities, 1) => {
            Some(Element::Window(focus.clone()))
        }
        _ => prune(root, capabilities, 1),
    }
}

/// Whether an element, `depth` elements down counting itself, can be sent, leaving
/// aside what is inside it.
fn sendable(element: &Element, capabilities: &Capabilities, depth: usize) -> bool {
    depth <= MAX_ELEMENT_DEPTH
        && match element {
            Element::Window(_) => true,
            Element::Node(node) => {
                capabilities.draws(&node.kind, node.version)
                    && node
                        .attributes
                        .values()
                        .all(|value| nests_within(value, MAX_VALUE_DEPTH))
            }
        }
}

/// Whether no more than `lists` lists are one inside another.
fn nests_within(value: &Value, lists: usize) -> bool {
    match value {
        Value::List(items) => lists > 0 && items.iter().all(|item| nests_within(item, lists - 1)),
        Value::Bool(_) | Value::Integer(_) | Value::Text(_) => true,
    }
}

/// Whether `window` is still there once what cannot be sent is gone.
fn keeps(
    element: &Element,
    window: &TextWindow,
    capabilities: &Capabilities,
    depth: usize,
) -> bool {
    sendable(element, capabilities, depth)
        && match element {
            Element::Window(found) => std::ptr::eq(found, window),
            Element::Node(node) => node
                .children
                .iter()
                .any(|child| keeps(child, window, capabilities, depth + 1)),
        }
}

/// Moves what can be sent out of a tree, so that no line of a window is copied.
fn prune(element: Element, capabilities: &Capabilities, depth: usize) -> Option<Element> {
    if !sendable(&element, capabilities, depth) {
        return None;
    }
    Some(match element {
        Element::Node(mut node) => {
            node.children = node
                .children
                .into_iter()
                .filter_map(|child| prune(child, capabilities, depth + 1))
                .collect();
            Element::Node(node)
        }
        window @ Element::Window(_) => window,
    })
}

/// A prompt, with the page of candidates that holds the selected one.
fn prompt_view(prompt: &vyne_core::Prompt, page: usize) -> Prompt {
    let cut = |text: &str| text[..text.floor_char_boundary(LINE_BYTES)].to_owned();
    let input = prompt.input();
    // Of a very long input, the part ending where the cursor is.
    let cursor = prompt.cursor();
    let start = input.ceil_char_boundary(cursor.saturating_sub(LINE_BYTES / 2));
    let first = prompt
        .selected()
        .map_or(0, |selected| selected / page * page);
    Prompt {
        label: cut(prompt.label()),
        input: cut(&input[start..]),
        cursor: (cursor - start) as u64,
        candidates: prompt
            .candidates_from(first)
            .take(page)
            .map(|candidate| Candidate {
                text: cut(&candidate.text),
                note: cut(&candidate.note),
                kind: cut(&candidate.kind),
                key: cut(&candidate.key),
            })
            .collect(),
        first: first as u64,
        selected: prompt.selected().map(|selected| selected as u64),
        matches: prompt.matches() as u64,
        loading: prompt.is_loading(),
        preview: prompt
            .selected()
            .and_then(|selected| prompt.candidates_from(selected).next())
            .map(|candidate| cut(&candidate.preview))
            .unwrap_or_default(),
    }
}

/// A line, or if it is very long a part of it: the one holding `head`, or else its
/// beginning.
fn part(text: &Text, line: usize, head: usize, most: usize) -> Line {
    let range = text.line_range(line);
    let far = range.contains(&head) || head == range.end;
    let start = if far && head - range.start >= most {
        text.floor_char_boundary(head - most / 2)
    } else {
        range.start
    };
    let end = if range.end - start > most {
        text.floor_char_boundary(start + most)
    } else {
        range.end
    };
    Line {
        start: (start - range.start) as u64,
        text: text.slice(start..end).expect("within the line"),
        cut: end < range.end,
        continues: false,
    }
}

/// The rows of a window that wraps its lines, from the one at `top`, and the part of
/// each line they are of, which is what rules of font lock are matched against.
fn wrapped(
    rows: Rows<'_>,
    top: usize,
    most: usize,
    head: usize,
    line_bytes: usize,
) -> (Vec<Line>, Vec<Line>) {
    let text = rows.text;
    let (mut shown, mut whole) = (Vec::new(), Vec::new());
    let mut line = text.line_of(top);
    while shown.len() < most && line < text.line_count() {
        let range = text.line_range(line);
        let starts = rows.of(line);
        // A line too long to be parted is shown as it is where none are wrapped.
        if range.len() > WRAPPED_BYTES {
            shown.push(part(text, line, head, line_bytes));
        } else {
            let ends = starts.iter().skip(1).copied().chain([range.end]);
            let found = starts.iter().zip(ends).enumerate();
            let found = found
                .filter(|&(_, (_, end))| end > top || end == range.end)
                .take(most - shown.len())
                .map(|(index, (&start, end))| Line {
                    start: (start - range.start) as u64,
                    text: text.slice(start..end).expect("a row of the line"),
                    cut: false,
                    continues: index > 0,
                });
            shown.extend(found);
        }
        whole.push(part(text, line, head, line_bytes));
        line += 1;
    }
    (shown, whole)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use vyne_protocol::{Node, ServerMessage, decode, encode};

    use super::*;

    fn window(name: &str, focused: bool) -> Element {
        Element::Window(TextWindow {
            id: 0,
            rows: 0,
            buffer: 0,
            name: name.to_owned(),
            modified: false,
            revision: 0,
            first_line: 0,
            line_count: 1,
            lines: Vec::new(),
            cursor: Position::default(),
            selections: Vec::new(),
            focused,
            offset: 0,
            highlights: Vec::new(),
            font_lock: Vec::new(),
            settings: Default::default(),
            modes: Vec::new(),
        })
    }

    fn node(kind: &str, version: u32, children: Vec<Element>) -> Element {
        Element::Node(Node {
            kind: kind.to_owned(),
            version,
            attributes: BTreeMap::new(),
            children,
        })
    }

    fn declaring(kinds: &[(&str, u32)]) -> Capabilities {
        Capabilities {
            elements: Vec::new(),
            versions: kinds
                .iter()
                .map(|&(kind, version)| (kind.to_owned(), version))
                .collect(),
            style: false,
            clipboard: false,
        }
    }

    #[test]
    fn what_was_not_declared_is_left_out_with_all_inside_it() {
        let can = declaring(&[("split", 1), ("label", 2)]);
        let tree = node(
            "split",
            1,
            vec![
                node("label", 1, Vec::new()),
                node("label", 2, Vec::new()),
                // Too new, so the label inside it goes too.
                node("label", 3, vec![node("label", 1, Vec::new())]),
                // Not declared, so the split inside it goes too.
                node("panel", 1, vec![node("split", 1, Vec::new())]),
                window("a", true),
            ],
        );
        let left = node(
            "split",
            1,
            vec![
                node("label", 1, Vec::new()),
                node("label", 2, Vec::new()),
                window("a", true),
            ],
        );
        assert_eq!(fit(tree, &can), Some(left));
    }

    #[test]
    fn a_kind_named_without_a_version_is_drawn_at_the_first() {
        let mut can = Capabilities {
            elements: vec!["label".to_owned()],
            versions: BTreeMap::new(),
            style: false,
            clipboard: false,
        };
        assert!(can.draws("label", 1));
        assert!(!can.draws("label", 2));
        assert!(!can.draws("panel", 1));
        // A version given for it counts instead.
        can.versions.insert("label".to_owned(), 3);
        assert!(can.draws("label", 3));
        assert!(!can.draws("label", 4));
    }

    #[test]
    fn the_window_with_the_focus_is_always_sent() {
        let split = |version| {
            node(
                "split",
                version,
                vec![window("a", false), window("b", true)],
            )
        };
        let alone = Some(window("b", true));
        // The container is not declared, or is too new.
        assert_eq!(fit(split(1), &Capabilities::default()), alone);
        assert_eq!(fit(split(2), &declaring(&[("split", 1)])), alone);
        assert_eq!(fit(split(1), &declaring(&[("split", 1)])), Some(split(1)));
        // Only the part holding it cannot be sent.
        let tree = node(
            "split",
            1,
            vec![
                window("a", false),
                node("panel", 1, vec![window("b", true)]),
            ],
        );
        assert_eq!(fit(tree, &declaring(&[("split", 1)])), alone);
        // With none marked, it is the first.
        let unmarked = node("split", 1, vec![window("c", false), window("d", false)]);
        assert_eq!(
            fit(unmarked, &Capabilities::default()),
            Some(window("c", false))
        );
        // A window is sent to every client.
        let one = window("a", true);
        assert_eq!(fit(one.clone(), &Capabilities::default()), Some(one));
    }

    #[test]
    fn a_tree_without_a_window_is_sent_as_far_as_it_can_be() {
        let tree = || node("split", 1, vec![node("panel", 1, Vec::new())]);
        assert_eq!(fit(tree(), &Capabilities::default()), None);
        assert_eq!(
            fit(tree(), &declaring(&[("split", 1)])),
            Some(node("split", 1, Vec::new()))
        );
    }

    /// An element with nodes around it, `depth` elements in all.
    fn wrapped(mut element: Element, depth: usize) -> Element {
        for _ in 1..depth {
            element = node("box", 1, vec![element]);
        }
        element
    }

    /// A node with an attribute of `lists` lists, one inside another.
    fn listing(lists: usize) -> Element {
        let mut value = Value::Integer(0);
        for _ in 0..lists {
            value = Value::List(vec![value]);
        }
        Element::Node(Node {
            kind: "box".to_owned(),
            version: 1,
            attributes: BTreeMap::from([("value".to_owned(), value)]),
            children: Vec::new(),
        })
    }

    fn arrives(root: Element) {
        let message = ServerMessage::View(Box::new(View {
            seen: 1,
            root,
            running: None,
            keys: String::new(),
            message: None,
            opening: None,
            prompt: None,
            search: None,
            hints: Vec::new(),
            menu: None,
            documentation: None,
        }));
        let bytes = encode(&message).unwrap();
        assert_eq!(decode::<ServerMessage>(&bytes).unwrap(), message);
    }

    #[test]
    fn what_nests_too_deeply_to_be_read_is_left_out() {
        let can = declaring(&[("box", 1)]);
        // The deepest tree and value allowed are sent whole, and can be read.
        let deepest = wrapped(listing(MAX_VALUE_DEPTH), MAX_ELEMENT_DEPTH);
        assert_eq!(fit(deepest.clone(), &can), Some(deepest.clone()));
        arrives(deepest);

        // A list too many takes its node with it.
        let around = |inner| node("box", 1, vec![window("a", true), inner]);
        assert_eq!(
            fit(around(listing(MAX_VALUE_DEPTH + 1)), &can),
            Some(node("box", 1, vec![window("a", true)]))
        );

        // So does an element too many.
        let deeper = around(wrapped(listing(0), MAX_ELEMENT_DEPTH));
        let cut = around(wrapped(node("box", 1, Vec::new()), MAX_ELEMENT_DEPTH - 1));
        assert_eq!(fit(deeper, &can), Some(cut));

        // A window with the focus that is too deep is sent alone.
        let deep = wrapped(window("a", true), MAX_ELEMENT_DEPTH);
        assert_eq!(fit(deep.clone(), &can), Some(deep));
        let deep = wrapped(window("a", true), MAX_ELEMENT_DEPTH + 1);
        assert_eq!(fit(deep, &can), Some(window("a", true)));
    }
}
