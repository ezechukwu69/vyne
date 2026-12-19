//! What a session's client is to show, taken from the editor's state, and what of it
//! a client can be sent.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};

use vyne_core::USUAL_STYLE;
use vyne_core::change_mark;
use vyne_core::decorate::Kind as DecorationKind;
use vyne_core::markdown::{self, StyledLine};
use vyne_core::ui::UiData;
use vyne_core::{
    BufferId, DARK_THEME, Divide, Editor, FileFormat, LIGHT_THEME, LOCAL_NAMES, Layout, LineEnding,
    MATCH_FACE, OpenBuffer, Rows, SEARCH_FACE, SEMANTIC_SETTING, STYLE_SETTING, SearchStatus,
    SegmentLine, Session, SessionId, Setting, Severity, TAB_WIDTH, TAB_WIDTH_SETTING, Text,
    WRAPPED_BYTES, Window, columns, percent_of, syntax_faces, token_face,
};
use vyne_protocol::{
    BELOW, Candidate, Capabilities, Conceal, DIVIDE, Element, FINE_SHARE, FLOAT, Face, Highlight,
    KeyAction, KeyHint, Line, LineChange, MAX_ELEMENT_DEPTH, MAX_VALUE_DEPTH, Menu, MenuEntry,
    Node, Note, Popup, PopupRow, Position, Prompt, RIGHT, SHARE, SPLIT, Search, Segment, Selected,
    Sign, Stretch, Style, Tab, TextWindow, Theme, Value, View, WIDE_SHARE, Within, Workspace,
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
/// The most stretches that syntax gives faces.
const PARSED: usize = 10_000;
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
                        scale: face.scale,
                        family: face.family.clone(),
                        underline: face.underline,
                        strikethrough: face.strikethrough,
                    };
                    (name.clone(), face)
                })
                .collect(),
        })
    };
    let mut settings: BTreeMap<_, _> = style
        .settings()
        .map(|(name, value)| (name.to_owned(), setting(value)))
        .collect();
    // The margin is never narrower than the widest sign set and a column after it.
    let signs = SIGNS.iter().filter_map(|name| match style.setting(name) {
        Some(Setting::Text(sign)) if !sign.is_empty() => Some(columns(sign) as i64 + 1),
        _ => None,
    });
    let least = signs.max().unwrap_or(0);
    if let Some(Value::Integer(width)) = settings.get_mut(MARGIN) {
        *width = (*width).max(least);
    }
    Style {
        light: theme(LIGHT_THEME),
        dark: theme(DARK_THEME),
        settings,
    }
}

/// The settings a window draws with that are not those of every window.
fn window_settings(editor: &Editor, open: &OpenBuffer, window: &Window) -> BTreeMap<String, Value> {
    let mut settings: BTreeMap<String, Value> = editor
        .local_settings(open)
        .into_iter()
        // Clients draw with none of a script's own.
        .filter(|(name, _)| LOCAL_NAMES.contains(name))
        .map(|(name, value)| (name.to_owned(), setting(value)))
        .collect();
    // A client lays out a window's tabs knowing nothing of its buffer.
    let tab = editor.tab_width(window);
    if tab != TAB_WIDTH {
        let tab = Value::Integer(i64::try_from(tab).unwrap_or_default());
        settings.insert(TAB_WIDTH_SETTING.to_owned(), tab);
    }
    settings
}

/// The setting the status line's state segment reads.
const STATE_SETTING: &str = "editing-state";
/// The setting that says whether the bar of workspaces is shown.
const WORKSPACE_SETTING: &str = "workspace-line";

/// How many columns the margin where signs are shown takes.
const MARGIN: &str = "margin-width";

/// The settings that say what sign is shown for each severity, from the worst.
const SIGNS: [&str; 4] = [
    "diagnostic-error-sign",
    "diagnostic-warning-sign",
    "diagnostic-info-sign",
    "diagnostic-hint-sign",
];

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
    parsed: usize,
    /// Whether the client draws lines at the height of their scaled faces.
    scaled: bool,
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
            parsed: PARSED / session.windows().count(),
            scaled: session.scaled(),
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
            ..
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
                    (
                        SHARE.to_owned(),
                        Value::Integer(i64::from(percent_of(*second_share))),
                    ),
                    (
                        FINE_SHARE.to_owned(),
                        Value::Integer(i64::from(*second_share)),
                    ),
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

    // A window that wraps its lines or folds some away is filled with rows instead.
    // Either way, `whole` is each line they are of, by number.
    // Every line on show is among the window's rows and one more from the first.
    // Text drawn as other text is counted by what it is drawn as, by every client.
    let live = editor.markdown_live(window.buffer).is_some();
    let spans = (share.scaled || live).then(|| {
        let lines = first..first + window.rows + 2;
        editor.line_spans_in(Some(session), window.buffer, lines, Some(window.view))
    });
    let (mut lines, mut whole) = match editor.wrapping(window) {
        Some(columns) => {
            let hidden = editor.hidden(window);
            let rows = Rows {
                text,
                columns,
                hidden: &hidden,
                tab: editor.tab_width(window),
                spans: spans.as_ref(),
                keep: editor.wrap_keeps(window),
            };
            let top = rows.start(editor.top_of(window)?);
            let most = window.rows + usize::from(offset > 0);
            wrapped(rows, top, most, head, share.line_bytes)
        }
        None => {
            let lines = (first..last).map(|line| part(text, line, head, share.line_bytes));
            let lines: Vec<Line> = lines.collect();
            let whole = (first..).zip(lines.iter().cloned()).collect();
            (lines, whole)
        }
    };
    let last = whole.last().map_or(last, |&(number, _)| number + 1);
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
    let highlights: Vec<Highlight> = search
        .iter()
        .flat_map(|search| matches(search, &shown))
        .chain(links)
        .map(|(found, face)| Highlight {
            start: at(found.start),
            end: at(found.end),
            face: face.to_owned(),
        })
        .collect();

    // What syntax says lies under the rules of font lock.
    // Lines that follow one another are asked about together, so that what is folded
    // away between them is not.
    let runs = whole.chunk_by(|(above, _), (below, _)| above + 1 == *below);
    let parsed = runs.clone().flat_map(move |run| {
        // From the first byte sent to the last, as a long line is sent in part.
        let sent = |(number, line): &(usize, Line)| {
            let start = text.line_range(*number).start + line.start as usize;
            start..start + line.text.len()
        };
        let from = run.first().map_or(0, |line| sent(line).start);
        let to = run.last().map_or(0, |line| sent(line).end);
        // A tree not yet parsed again may part a character.
        let floor = |at: usize| text.floor_char_boundary(at);
        // What was asked about for the lines' sizes answers this too, so what is not
        // within what is sent is left out here.
        let found = open.highlights(from..to);
        let within: Vec<_> = found
            .iter()
            .filter(|found| found.range.start < to && found.range.end > from)
            .cloned()
            .collect();
        within.into_iter().flat_map(move |found| {
            let start = floor(found.range.start.max(from));
            let end = floor(found.range.end.min(to));
            let faces = match start < end {
                true => syntax_faces(editor.style(), found.capture, found.face),
                false => Vec::new(),
            };
            faces.into_iter().map(move |face| Highlight {
                start: at(start),
                end: at(end),
                face,
            })
        })
    });

    // What a language server knows of the parts is drawn over what the grammar says.
    let coloring = editor.style().setting(SEMANTIC_SETTING) != Some(&Setting::Bool(false));
    let within = *shown.start()..*shown.end();
    let tokens = coloring.then(|| editor.semantic_tokens(window.buffer, within));
    let tokens = tokens.into_iter().flatten().flat_map(|token| {
        let own = token_face(token.kind, |name| editor.style().has_face(name));
        let faces = syntax_faces(editor.style(), token.kind, own);
        faces.into_iter().map(move |face| Highlight {
            start: at(token.range.start),
            end: at(token.range.end),
            face,
        })
    });

    // Each rule over all the lines in turn, so that a later one is drawn over.
    let mut left = share.looked;
    let locked = editor
        .locks_of(open)
        .flat_map(|lock| {
            let lines = whole.iter();
            lines.map(move |(number, line)| (lock, *number, line))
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
        .take(share.locked);
    // What language servers say lies over all of that.
    let mut said = editor.diagnostics(window.buffer);
    // The worst is drawn last, over the rest.
    said.sort_by_key(|one| Reverse(one.severity));
    let said = said
        .into_iter()
        .filter(|one| one.range.start <= *shown.end() && one.range.end >= *shown.start())
        .take(DIAGNOSTICS)
        .flat_map(|one| {
            let mut range = one.range.clone();
            // One of no length is shown on the character it is at.
            if range.is_empty() {
                range.end = text.next_grapheme_boundary(range.start);
            }
            // What is deprecated is struck through beside how bad it is.
            let faces = [
                Some(diagnostic_face(one.severity, one.unused)),
                one.deprecated.then_some("deprecated"),
            ];
            let (start, end) = (at(range.start), at(range.end));
            faces.into_iter().flatten().map(move |face| Highlight {
                start,
                end,
                face: face.to_owned(),
            })
        });
    let popup = focused
        .then(|| popup(editor, session, (window.rows, window.columns)))
        .flatten();
    // The other uses of what is at the cursor of the window with the keyboard.
    let uses = focused.then(|| editor.symbol_highlights(session));
    // And every place of what a new name is asked for, in any window that shows them.
    let renaming = editor.renaming_highlights(window.buffer);
    let uses = uses
        .unwrap_or_default()
        .iter()
        .chain(renaming)
        .filter(|range| range.start <= *shown.end() && range.end >= *shown.start())
        .take(DIAGNOSTICS)
        .map(|range| Highlight {
            start: at(range.start),
            end: at(range.end),
            face: HIGHLIGHT_FACE.to_owned(),
        });
    // The faces of a text the editor wrote take the place of what syntax says.
    let written = open.faces().iter();
    let written = written
        .filter(|(range, _)| range.start <= *shown.end() && range.end >= *shown.start())
        .map(|(range, face)| Highlight {
            start: at(range.start),
            end: at(range.end),
            face: (*face).to_owned(),
        });
    // What Markdown's structure says is drawn over what its grammar says.
    let structure = editor
        .live_faces(window.buffer, *shown.start()..*shown.end())
        .into_iter()
        .map(|(range, face)| Highlight {
            start: at(range.start),
            end: at(range.end),
            face: face.to_owned(),
        });
    let font_lock: Vec<Highlight> = written
        .chain(parsed)
        .chain(tokens)
        .take(share.parsed)
        .chain(structure)
        .chain(locked)
        .chain(uses)
        .chain(said)
        .chain(
            editor
                .decorations(window.buffer)
                .iter()
                .filter_map(|one| match one.kind {
                    DecorationKind::Range { start, end }
                        if start <= *shown.end() && end >= *shown.start() =>
                    {
                        Some(Highlight {
                            start: at(start),
                            end: at(end),
                            face: one.face.clone(),
                        })
                    }
                    _ => None,
                }),
        )
        .collect();

    // A client that draws lines at their weights is sent the rows that fit.
    if share.scaled {
        let faced = highlights.iter().chain(&font_lock);
        let weights = row_weights(first as u64, &lines, faced, |name| {
            editor.style().scale_of(name)
        });
        let fitted = fitting(&weights, window.rows, offset);
        lines.truncate(fitted);
        let numbers = row_numbers(first as u64, &lines);
        let end = numbers.last().map_or(first as u64, |&number| number + 1);
        whole.retain(|(number, _)| (*number as u64) < end);
    }
    // Left out of lines that hold a cursor or part of a selection, and of those folded
    // away, which the rows do not show.
    let conceals: Vec<Conceal> = match (whole.first(), whole.last()) {
        (Some(&(from, _)), Some(&(to, _))) => {
            editor.conceals_of(window.buffer, Some(window.view), from..to + 1)
        }
        _ => Vec::new(),
    }
    .into_iter()
    .filter(|(line, _)| {
        whole
            .binary_search_by_key(line, |(number, _)| *number)
            .is_ok()
    })
    .map(|(line, one)| Conceal {
        line: line as u64,
        start: one.range.start as u64,
        end: one.range.end as u64,
        text: one.text,
        face: one.face.map(str::to_owned),
    })
    .collect();
    let mut signs = signs(editor, window.buffer, text, first..first + lines.len());
    fold_signs(editor, window, &mut signs, first..last);
    let changes = changes(editor, window.buffer, text, first..first + lines.len());
    let notes = notes(editor, session, window, &whole);

    let segments = status(editor, open, window.buffer, SegmentLine::Status);
    let state = segments.iter().find(|segment| segment.name == "state");
    let state = state.map(|segment| segment.text.clone());

    Some(TextWindow {
        surface: editor.surface_of(window.buffer).map(|surface| surface.id),
        terminal: None,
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
        selected: ranges.len() as u64,
        focused,
        offset,
        highlights,
        font_lock,
        signs,
        changes,
        notes,
        conceals,
        popup,
        settings: window_settings(editor, open, window),
        modes: open
            .modes()
            .major
            .iter()
            .chain(&open.modes().minor)
            .filter_map(|name| editor.modes().get(name))
            .map(|mode| mode.title.clone())
            // A mode the editing state's segment names is not named again.
            .filter(|title| {
                let named = |state: &String| state.eq_ignore_ascii_case(title);
                !state.as_ref().is_some_and(named)
            })
            .collect(),
        status: segments,
        tabs: tabs(editor, window),
        tab_status: match window.tab_line {
            true => status(editor, open, window.buffer, SegmentLine::Tab),
            false => Vec::new(),
        },
    })
}

// What a tab line takes is the same to the editor and to clients.
const _: () = assert!(vyne_core::TAB_ROWS as u32 == vyne_protocol::TAB_ROWS);

/// The tabs of a window that has a tab line.
fn tabs(editor: &Editor, window: &Window) -> Vec<Tab> {
    if !window.tab_line {
        return Vec::new();
    }
    let tabs = editor.tabs(window).into_iter();
    tabs.map(|tab| Tab {
        buffer: tab.buffer.0,
        label: tab.label,
        modified: tab.modified,
        preview: tab.preview,
        active: tab.active,
    })
    .collect()
}

/// The segments of a line for a window on a buffer, without those that read nothing.
fn status(editor: &Editor, open: &OpenBuffer, buffer: BufferId, line: SegmentLine) -> Vec<Segment> {
    // A terminal says what it is and how it stands, not what a file would.
    let terminal = editor.terminal_state(buffer);
    let exit = editor.terminal_exit(buffer);
    // A picture says how big it is shown, where a file says where its cursor is.
    let zoom = editor
        .surface_of(buffer)
        .filter(|surface| surface.owner == "vyne" && surface.component == "image")
        .map(|surface| match surface.tree.attributes.get("zoom") {
            Some(UiData::Integer(percent)) if *percent > 0 => format!("{percent}%"),
            _ => "fit".to_owned(),
        });
    let style = match editor.style().setting(STYLE_SETTING) {
        Some(Setting::Text(style)) => style.as_str(),
        _ => USUAL_STYLE,
    };
    let segments = editor.segments().iter();
    segments
        .filter(|segment| segment.line == line)
        // A terminal's modes say whether it still runs, which every style shows.
        .filter(|segment| {
            (terminal.is_some() && segment.name == "modes")
                || segment.only.as_deref().is_none_or(|only| only == style)
        })
        .filter_map(|segment| {
            let name = segment.name.as_str();
            if terminal.is_some() && name == "encoding" {
                return None;
            }
            let told = terminal.and_then(|((cols, rows), ended)| match name {
                "state" => Some("TERM".to_owned()),
                "position" => Some(format!("{cols}×{rows}")),
                "modes" if ended => {
                    Some(exit.map_or("ended".to_owned(), |(_, chip, _)| format!(" {chip} ")))
                }
                "modes" => Some("⟳ running".to_owned()),
                _ => None,
            });
            let told = told.or_else(|| {
                zoom.as_ref().and_then(|zoom| match name {
                    "state" => Some("IMAGE".to_owned()),
                    "position" => Some(zoom.clone()),
                    _ => None,
                })
            });
            let said = open.segment(name);
            // Vyne's words for the nano style, while nothing else is set on them.
            let written = match name {
                "badge" if said.is_none() => Some(badge(open)),
                "context" if said.is_none() => context(editor, open, buffer),
                _ => None,
            };
            let text = match told.as_deref().or(said) {
                Some(text) => text.to_owned(),
                // A mode's setting, so that it is right as soon as the mode is.
                None if name == "state" => match editor.local_settings(open).get(STATE_SETTING) {
                    Some(Setting::Text(word)) if !word.is_empty() => word.clone(),
                    _ => return None,
                },
                None if name == "encoding" => encoding(open.buffer().format()),
                None if name == "progress" => editor.progress()?.to_owned(),
                None if written.is_some() => {
                    written.iter().flatten().map(|(text, _)| &**text).collect()
                }
                None if ["buffer", "position", "modes"].contains(&name) => String::new(),
                None => return None,
            };
            let spans = match &told {
                Some(said) if said.starts_with('⟳') => vec![(said.clone(), "success".to_owned())],
                Some(said) if name == "modes" && exit.is_some() => {
                    let face = if exit.is_some_and(|(_, _, ok)| *ok) {
                        "chip-success"
                    } else {
                        "chip-error"
                    };
                    vec![(said.clone(), face.to_owned())]
                }
                Some(_) => Vec::new(),
                None => written.unwrap_or_else(|| open.segment_spans(name).to_vec()),
            };
            Some(Segment {
                name: segment.name.clone(),
                text,
                spans,
                right: segment.right,
                priority: segment.priority,
                action: editor.segment_action(&segment.name).is_some(),
                label: editor
                    .segment_action(&segment.name)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

/// The nano style's badge: whether the buffer has changes to save, or may be changed.
fn badge(open: &OpenBuffer) -> Vec<(String, String)> {
    let (text, face) = if open.buffer().is_modified() {
        (" ** ", "status-badge-modified")
    } else if open.is_read_only() {
        (" RO ", "status-badge-read-only")
    } else {
        (" RW ", "status-badge")
    };
    vec![(text.to_owned(), face.to_owned())]
}

/// The nano style's "(Rust, #main)": the major mode and the branch, or either alone.
fn context(editor: &Editor, open: &OpenBuffer, buffer: BufferId) -> Option<Vec<(String, String)>> {
    let major = open.modes().major.as_deref();
    let mode = major.and_then(|name| editor.modes().get(name));
    let mode = mode.map(|mode| mode.title.replace(['\r', '\n'], " "));
    let branch = editor.branch_of(buffer);
    if mode.is_none() && branch.is_none() {
        return None;
    }
    let comma = mode.is_some() && branch.is_some();
    let comma = if comma { ", " } else { "" };
    let opening = format!("({}{comma}", mode.unwrap_or_default());
    let mut spans = vec![(opening, String::new())];
    spans.extend(branch.map(|branch| (format!("#{branch}"), "status-branch".to_owned())));
    spans.push((")".to_owned(), String::new()));
    Some(spans)
}

/// How a buffer's file is written.
fn encoding(format: FileFormat) -> String {
    let charset = format.charset.name();
    let marked = if format.byte_order_mark { " BOM" } else { "" };
    let ending = match format.line_ending {
        LineEnding::Lf => "LF",
        LineEnding::CrLf => "CRLF",
        LineEnding::Cr => "CR",
        LineEnding::Mixed => "mixed",
    };
    format!("{charset}{marked} {ending}")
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
        let share = Value::Integer(i64::from(percent_of(size)));
        let wide = Value::Integer(i64::from(state.float_width()));
        root = Element::Node(Node {
            kind: FLOAT.to_owned(),
            version: 1,
            attributes: BTreeMap::from([(SHARE.to_owned(), share), (WIDE_SHARE.to_owned(), wide)]),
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
    let shown = workspaces(editor, session);
    // The bar says what its segments make of the buffer the keyboard is in.
    let focused = editor.buffer(state.window().buffer);
    let workspace_status = focused
        .filter(|_| !shown.is_empty())
        .map_or_else(Vec::new, |open| {
            status(editor, open, state.window().buffer, SegmentLine::Workspace)
        });
    Some(View {
        seen,
        root,
        running: state.running_command().map(str::to_owned),
        keys: keys.join(" "),
        message: state.echo().map(str::to_owned),
        prompt: state.prompt().map(|prompt| {
            let mut view = prompt_view(editor, prompt, page(editor));
            view.preview_faces = preview_faces(editor, state, prompt, &view.preview);
            view
        }),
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
        // The call being written comes before what is wrong at the cursor, and that
        // before what a server says of it.
        documentation: signature_line(editor, session)
            .or_else(|| diagnostic_at_cursor(editor, session))
            .or_else(|| editor.hovered(session).map(str::to_owned))
            .or_else(|| editor.hint(session).map(|(_, line)| line.to_owned()))
            .map(|line| line[..line.floor_char_boundary(LINE_BYTES)].to_owned()),
        workspaces: shown,
        workspace_status,
        key_row: focused
            .map(|open| open.key_row())
            .unwrap_or_default()
            .iter()
            .map(|(key, label)| KeyAction {
                key: key.clone(),
                label: label.clone(),
            })
            .collect(),
    })
}

fn menu_view(menu: &vyne_core::Menu) -> Menu {
    let cut = |text: &str| text[..text.floor_char_boundary(LINE_BYTES)].to_owned();
    Menu {
        title: cut(&menu.title),
        entries: menu
            .entries
            .iter()
            // The header says what ? does, so a row of it shows only while it is on.
            .filter(|entry| {
                entry.active
                    || entry.group != "Menu"
                    || !matches!(entry.keys.as_slice(), [key] if key.to_string() == "?")
            })
            .take(HINTS)
            .map(|entry| {
                let keys: Vec<String> = entry.keys.iter().map(ToString::to_string).collect();
                MenuEntry {
                    group: cut(&entry.group),
                    keys: keys.join(" "),
                    description: cut(&entry.description),
                    value: cut(&entry.value),
                    active: entry.active,
                    danger: cut(&entry.danger),
                    off: entry.off,
                }
            })
            .collect(),
        selected: menu.selected as u64,
    }
}

/// The most diagnostics marked in a window.
const DIAGNOSTICS: usize = 500;
/// The face a diagnostic is drawn in.
fn diagnostic_face(severity: Severity, unused: bool) -> &'static str {
    match severity {
        // An error or a warning matters more than that nothing uses it.
        Severity::Information | Severity::Hint if unused => "diagnostic-unused",
        Severity::Error => "diagnostic-error",
        Severity::Warning => "diagnostic-warning",
        Severity::Information | Severity::Hint => "diagnostic-info",
    }
}

/// A symbol for each of these lines that something a language server says begins on:
/// that of the worst, as the settings have it. An empty one shows none.
fn signs(editor: &Editor, buffer: BufferId, text: &Text, lines: Range<usize>) -> Vec<Sign> {
    let mut worst = BTreeMap::new();
    for one in editor.diagnostics(buffer) {
        let line = text.line_of(one.range.start);
        if lines.contains(&line) {
            let kept = worst.entry(line).or_insert(one.severity);
            *kept = one.severity.min(*kept);
        }
    }
    let signs = worst.into_iter().filter_map(|(line, severity)| {
        let setting = match severity {
            Severity::Error => SIGNS[0],
            Severity::Warning => SIGNS[1],
            Severity::Information => SIGNS[2],
            Severity::Hint => SIGNS[3],
        };
        let Some(Setting::Text(sign)) = editor.style().setting(setting) else {
            return None;
        };
        (!sign.is_empty()).then(|| Sign {
            line: line as u64,
            text: sign.clone(),
            face: diagnostic_face(severity, false).to_owned(),
        })
    });
    let mut signs: Vec<Sign> = signs.collect();
    // A plugin's mark gives way to a diagnostic's on the same line, and the first put
    // of two marks on a line stays.
    for one in editor.decorations(buffer) {
        if one.kind == DecorationKind::Gutter
            && lines.contains(&one.line)
            && !signs.iter().any(|sign| sign.line == one.line as u64)
        {
            signs.push(Sign {
                line: one.line as u64,
                text: one.text.clone(),
                face: one.face.clone(),
            });
        }
    }
    // Clients find a line's sign by binary search.
    signs.sort_by_key(|sign| sign.line);
    signs
}

/// The marks of lines that start something that may be folded, on those of these lines
/// that have no other sign: `▾` where it is open and `▸` where the window has it folded.
fn fold_signs(editor: &Editor, window: &Window, signs: &mut Vec<Sign>, lines: Range<usize>) {
    if !editor.marks_folds(window.buffer) {
        return;
    }
    let hidden = editor.hidden(window);
    let parts = editor.foldable(window.buffer);
    for &(under, _) in parts.iter().chain(&editor.made_folds(window)) {
        let taken = signs.iter().any(|sign| sign.line == under as u64);
        if !lines.contains(&under) || hidden.holding(under).is_some() || taken {
            continue;
        }
        let folded = hidden.holding(under + 1).is_some();
        signs.push(Sign {
            line: under as u64,
            text: if folded { "▸" } else { "▾" }.to_owned(),
            face: FOLD_MARKER_FACE.to_owned(),
        });
    }
    signs.sort_by_key(|sign| sign.line);
}

/// The face of the marks of folds, which a click on is a toggle of the fold.
pub const FOLD_MARKER_FACE: &str = "fold-marker";

/// How each of these lines differs from the file's last commit, where it does.
fn changes(editor: &Editor, buffer: BufferId, text: &Text, lines: Range<usize>) -> Vec<LineChange> {
    let mut found = Vec::new();
    for change in editor.line_changes(buffer) {
        let (kind, first) = change_mark(change, text);
        let face = match kind {
            "added" => "git-added",
            "changed" => "git-changed",
            _ => "git-removed",
        };
        // Lines that are gone are marked on one line.
        let marked = first..first + change.new.len().max(1);
        let shown = marked.start.max(lines.start)..marked.end.min(lines.end);
        found.extend(shown.map(|line| LineChange {
            line: line as u64,
            kind: kind.to_owned(),
            face: face.to_owned(),
        }));
    }
    found
}

/// What is written in a window of what language servers say of the lines shown: what
/// they offer at the end of its line, and what is wrong, in full under the cursor's line, where the core has rows for it, and otherwise the
/// first line of the worst at the end of each line that has any.
fn notes(
    editor: &Editor,
    session: SessionId,
    window: &Window,
    whole: &[(usize, Line)],
) -> Vec<Note> {
    let Some(open) = editor.buffer(window.buffer) else {
        return Vec::new();
    };
    let text = open.buffer().text();
    let shown = |line: usize| {
        let found = whole.binary_search_by_key(&line, |&(number, _)| number);
        found.is_ok()
    };
    // What is said of the code comes first, and what is offered before what is
    // wrong, which may be long.
    // A hint is written where it belongs, unless the window wraps its lines, whose
    // rows leave no room for more.
    // shortcut: wrapped rows keep hints at their ends; count their width in the
    // wrapping to write them within.
    let within = editor.wrapping(window).is_none();
    let mut hinted: BTreeMap<usize, Vec<Note>> = BTreeMap::new();
    for one in editor.inlay_hints(window.buffer) {
        let line = text.line_of(one.offset);
        if !shown(line) {
            continue;
        }
        let said = |text: &str| text[..text.floor_char_boundary(NOTE_BYTES)].to_owned();
        let column = one.offset.saturating_sub(text.line_range(line).start);
        let notes = hinted.entry(line).or_default();
        match notes.last_mut() {
            // At the end of a line they are one note.
            Some(last) if !within => {
                last.text = said(&format!("{}  {}", last.text, one.text));
            }
            _ => notes.push(Note {
                line: line as u64,
                text: said(&one.text),
                face: HINT_FACE.to_owned(),
                below: false,
                above: false,
                clickable: false,
                within: within.then(|| Within {
                    column: column as u64,
                    text: said(&one.inline),
                }),
            }),
        }
    }
    let hinted = hinted.into_values().flatten();
    let mut offered: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    let lenses = editor.lenses_shown(window.buffer);
    for one in &lenses {
        let line = text.line_of(one.offset);
        if shown(line) {
            offered.entry(line).or_default().push(&one.title);
        }
    }
    let offered = offered.into_iter().map(|(line, titles)| Note {
        line: line as u64,
        text: titles.join(" | "),
        face: LENS_FACE.to_owned(),
        below: false,
        above: true,
        clickable: true,
        within: None,
    });
    let mut notes: Vec<Note> = hinted.chain(offered).collect();
    // What plugins put at the end of a line or above it.
    for one in editor.decorations(window.buffer) {
        let (above, below, margin) = match one.kind {
            DecorationKind::End => (false, false, false),
            DecorationKind::Above => (true, false, false),
            DecorationKind::Below => (false, true, false),
            DecorationKind::Margin => (false, false, true),
            _ => continue,
        };
        // shortcut: a margin is written within the line, which a window that wraps
        // its lines leaves no room for; it shows nothing there until it is widened.
        if shown(one.line) && (!margin || within) {
            let text = one.text[..one.text.floor_char_boundary(NOTE_BYTES)].to_owned();
            notes.push(Note {
                line: one.line as u64,
                face: one.face.clone(),
                below,
                above,
                clickable: above && !one.command.is_empty(),
                within: margin.then(|| Within {
                    column: 0,
                    text: text.clone(),
                }),
                text,
            });
        }
    }
    // The borders of tables drawn as such, as rows of their own.
    if let (Some(&(from, _)), Some(&(to, _))) = (whole.first(), whole.last()) {
        for border in editor.table_borders(window.buffer, Some(window.view), from..to + 1) {
            if shown(border.line) {
                notes.push(Note {
                    line: border.line as u64,
                    text: border.text,
                    face: "markdown-live-table".to_owned(),
                    below: !border.above,
                    above: border.above,
                    clickable: false,
                    within: None,
                });
            }
        }
        notes.sort_by_key(|note| note.line);
    }
    if !editor.writes_diagnostics(window.buffer) {
        return notes;
    }
    let selection = open.buffer().selection(window.view);
    let cursor = selection.map(|all| text.line_of(all.primary().head));
    let under = editor.rows_under(session, window);
    let expanded = cursor.filter(|_| !under.is_empty());
    let note = |line: usize, severity, said: String, below| Note {
        line: line as u64,
        text: said,
        face: diagnostic_face(severity, false).to_owned(),
        below,
        above: false,
        clickable: false,
        within: None,
    };
    let only = editor.writes_diagnostics_at_cursor_only(window.buffer);
    if editor.writes_diagnostics_under(window.buffer) {
        let tab = editor.tab_width(window);
        let kept = |line: usize| shown(line) && (!only || cursor == Some(line));
        notes.extend(rows_pointing(
            editor.diagnostics(window.buffer),
            text,
            tab,
            kept,
        ));
        notes.sort_by_key(|note| note.line);
        return notes;
    }
    let mut ends: BTreeMap<usize, (Severity, &str, usize)> = BTreeMap::new();
    let said = editor.diagnostics(window.buffer);
    for one in &said {
        let line = text.line_of(one.range.start);
        let left_out = only && cursor != Some(line);
        if !shown(line) || expanded == Some(line) || left_out {
            continue;
        }
        let message = one.message.lines().next().unwrap_or_default();
        let found = ends.entry(line).or_insert((one.severity, message, 0));
        found.2 += 1;
        if one.severity < found.0 {
            (found.0, found.1) = (one.severity, message);
        }
    }
    let ends = ends.into_iter().map(|(line, (severity, message, count))| {
        let message = &message[..message.floor_char_boundary(NOTE_BYTES)];
        let more = match count {
            1 => String::new(),
            _ => format!(" (+{})", count - 1),
        };
        note(line, severity, format!("{message}{more}"), false)
    });
    notes.extend(ends);
    if let Some(line) = expanded {
        let under = under.into_iter();
        notes.extend(under.map(|(severity, said)| note(line, severity, said, true)));
    }
    // Those of a line stay in the order they were put.
    notes.sort_by_key(|note| note.line);
    notes
}

/// The rows under each line that has diagnostics, as Neovim's `virtual_lines` has them: one
/// for each, the one furthest right first, a mark at its column, and `│` at the columns of
/// those whose rows come after.
// shortcut: columns count characters and tabs, not wide ones, and a line of wrapped rows has
// them counted from its start; draw wide characters and wrapped columns exactly when asked.
fn rows_pointing(
    mut said: Vec<std::borrow::Cow<'_, vyne_core::Diagnostic>>,
    text: &Text,
    tab: usize,
    kept: impl Fn(usize) -> bool,
) -> Vec<Note> {
    said.sort_by_key(|one| one.range.start);
    let mut notes = Vec::new();
    let mut at = 0;
    while at < said.len() {
        let line = text.line_of(said[at].range.start);
        let end = said[at..]
            .iter()
            .position(|one| text.line_of(one.range.start) != line)
            .map_or(said.len(), |count| at + count);
        let these = &said[at..end];
        at = end;
        if !kept(line) {
            continue;
        }
        let start = text.line_range(line).start;
        let columns: Vec<usize> = these
            .iter()
            .map(|one| {
                let before = text.slice(start..one.range.start).unwrap_or_default();
                before.chars().fold(0, |column, c| match c {
                    '\t' => (column / tab.max(1) + 1) * tab.max(1),
                    _ => column + 1,
                })
            })
            .collect();
        for (index, one) in these.iter().enumerate().rev() {
            let face = diagnostic_face(one.severity, false);
            let named: Vec<&str> = [&one.source, &one.code]
                .into_iter()
                .filter(|word| !word.is_empty())
                .map(String::as_str)
                .collect();
            let mut message = one.message.trim_end().to_owned();
            if !named.is_empty() {
                message = format!("{message} [{}]", named.join(" "));
            }
            for (part, words) in message.lines().take(UNDER_ROWS).enumerate() {
                let words = &words[..words.floor_char_boundary(NOTE_BYTES)];
                // The earlier diagnostics' marks run down past this row.
                let mut row = String::new();
                let mut width = 0;
                for (before, &column) in columns[..index].iter().enumerate() {
                    let face = diagnostic_face(these[before].severity, false);
                    row.push_str(&format!(
                        "\u{1}{face}\u{2}{}",
                        " ".repeat(column.saturating_sub(width))
                    ));
                    row.push_str(&format!("\u{1}{face}\u{2}│"));
                    width = column + 1;
                }
                let gap = columns[index].saturating_sub(width);
                let mark = if part == 0 { "└─ " } else { "   " };
                row.push_str(&format!("\u{1}{face}\u{2}{}{mark}{words}", " ".repeat(gap)));
                notes.push(Note {
                    line: line as u64,
                    text: row,
                    face: face.to_owned(),
                    below: true,
                    above: false,
                    clickable: false,
                    within: None,
                });
            }
        }
    }
    notes
}

/// The most rows of one diagnostic written under a line.
const UNDER_ROWS: usize = 4;

/// What a language server says of the text at the cursor, the worst first, in one
/// line.
fn diagnostic_at_cursor(editor: &Editor, session: SessionId) -> Option<String> {
    let window = editor.session(session)?.window();
    let buffer = editor.buffer(window.buffer)?.buffer();
    let head = buffer.selection(window.view)?.primary().head;
    let here = editor.diagnostics(window.buffer).into_iter();
    let here = here.filter(|one| {
        one.range.contains(&head) || (one.range.is_empty() && one.range.start == head)
    });
    let worst = here.min_by_key(|one| one.severity)?;
    let message = worst.message.lines().next().unwrap_or_default();
    let named: Vec<_> = [&worst.source, &worst.code]
        .into_iter()
        .filter(|word| !word.is_empty())
        .map(String::as_str)
        .collect();
    Some(match named.is_empty() {
        true => message.to_owned(),
        false => format!("{} [{}]", message, named.join(" ")),
    })
}

/// The most bytes of a message written at the end of a line.
const NOTE_BYTES: usize = 300;

/// A signature in one line, naming the argument being written.
fn signature_line(editor: &Editor, session: SessionId) -> Option<String> {
    let help = editor.signature(session)?;
    let active = help.active.clone().and_then(|at| help.label.get(at));
    Some(match active {
        Some(argument) => format!("{}  [{argument}]", help.label),
        None => help.label.clone(),
    })
}

/// The candidates for the word at the cursor, as many as fit in half the window,
/// with the chosen one among them.
fn completion_popup(editor: &Editor, session: SessionId, high: usize) -> Option<Popup> {
    let offered = editor.completion(session)?;
    // What is said of the chosen one takes rows from the candidates.
    let documentation = editor.style().setting("completion-documentation");
    let chosen = offered.items.get(offered.selected);
    let said = chosen.filter(|_| documentation == Some(&Setting::Bool(true)));
    let said = said.map(|(item, _)| markdown::render(&item.documentation));
    let said = said.map_or_else(Vec::new, |said| {
        said.opening(DOCUMENTED.0, DOCUMENTED.1.min(high / 4))
    });
    let room = (high / 2).saturating_sub(said.len() + usize::from(!said.is_empty()));
    let rows = page(editor).min(room).max(1);
    let first = offered.selected.saturating_sub(rows - 1);
    let part = |text: &str, most: usize| text[..text.floor_char_boundary(most)].to_owned();
    let items = offered.items.iter().skip(first).take(rows);
    let setting = editor.style().setting("completion-icons");
    let icons = setting != Some(&Setting::Bool(false));
    let rows = items.map(|&(item, marked)| {
        let text = part(&item.label, 120);
        let marked = marked.min(text.len());
        let (icon, icon_face) = match icons {
            true => icon(item.kind),
            false => ("", ""),
        };
        PopupRow {
            icon: icon.to_owned(),
            icon_face: icon_face.to_owned(),
            mark: (marked > 0).then_some((0, marked as u64)),
            detail: part(&item.detail, 80),
            text,
            quiet: false,
            faces: Vec::new(),
        }
    });
    let mut rows: Vec<_> = rows.collect();
    if !said.is_empty() {
        let rule = StyledLine {
            text: "┄".repeat(8),
            faces: Vec::new(),
        };
        let lines = std::iter::once(&rule).chain(&said);
        rows.extend(lines.map(|line| said_row(line, true)));
    }
    Some(Popup {
        rows,
        above: false,
        back: offered.back as u64,
        selected: Some((offered.selected - first) as u64),
        surface: None,
    })
}

/// How wide, in characters, and how many rows of what is said of a candidate are.
const DOCUMENTED: (usize, usize) = (60, 6);

/// A row of a popup that says something, quietly or not.
fn said_row(line: &StyledLine, quiet: bool) -> PopupRow {
    let faces = line.faces.iter().map(|(at, face)| Stretch {
        start: at.start as u64,
        end: at.end as u64,
        face: (*face).to_owned(),
    });
    PopupRow {
        text: line.text.clone(),
        mark: None,
        detail: String::new(),
        quiet,
        faces: faces.collect(),
        icon: String::new(),
        icon_face: String::new(),
    }
}

/// The symbol and face a completion of a kind is shown with, a blank one for what
/// has no kind.
fn icon(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "function" | "method" | "constructor" => ("ƒ", "function"),
        "variable" | "value" | "unit" => ("▫", "link"),
        "field" | "property" => ("◦", "link"),
        "constant" | "enum member" => ("π", "number"),
        "class" | "struct" | "enum" => ("◆", "type"),
        "interface" | "type parameter" => ("◇", "type"),
        "module" | "folder" => ("▤", "keyword"),
        "keyword" | "operator" => ("§", "keyword"),
        "snippet" => ("…", "string"),
        "reference" => ("→", "link"),
        "event" => ("↯", "number"),
        "color" => ("●", "string"),
        "file" => ("▯", "comment"),
        "text" => ("≡", "comment"),
        _ => (" ", "comment"),
    }
}

/// How wide, in characters, what a command shows beside the cursor is at most.
const BESIDE: usize = 80;

/// How many lines and columns a window has.
type Size = (usize, usize);

/// What a command shows beside the cursor, in as many rows as fit in half the window.
fn shown_popup(editor: &Editor, session: SessionId, (high, wide): Size) -> Option<Popup> {
    said_popup(editor.shown_at_cursor(session)?, (high, wide))
}

/// Text beside the cursor, in as many rows as fit in half the window.
fn said_popup(said: &vyne_core::markdown::Rendered, (high, wide): Size) -> Option<Popup> {
    // A client that has not said how wide its window is has no columns.
    let columns = match wide {
        0 => BESIDE,
        wide => wide.clamp(20, BESIDE),
    };
    let rows = said.rows(columns, (high / 2).max(1));
    Some(Popup {
        rows: rows.iter().map(|line| said_row(line, false)).collect(),
        above: true,
        back: 0,
        selected: None,
        surface: None,
    })
}

/// What is drawn at the cursor of the window a session's keys go to: the candidates
/// of completion, or else what a command shows there, or else a signature.
fn popup(editor: &Editor, session: SessionId, size: Size) -> Option<Popup> {
    // A surface a script put there goes over everything else.
    if let Some(surface) = editor.surfaces().popup() {
        let (above, back) = editor.surfaces().popup_place();
        return Some(Popup {
            rows: Vec::new(),
            above,
            back: u64::from(back),
            selected: None,
            surface: Some(surface),
        });
    }
    let over =
        completion_popup(editor, session, size.0).or_else(|| shown_popup(editor, session, size));
    if over.is_some() {
        return over;
    }
    let Some(help) = editor.signature(session) else {
        // What a plugin says of the cursor's place, when nothing else is there.
        return said_popup(&editor.decoration_hover(session)?, size);
    };
    let mut rows = vec![PopupRow {
        text: help.label.clone(),
        mark: help
            .active
            .as_ref()
            .map(|at| (at.start as u64, at.end as u64)),
        detail: String::new(),
        quiet: false,
        faces: Vec::new(),
        icon: String::new(),
        icon_face: String::new(),
    }];
    // What is said of the argument being written stands out from the rest.
    let argument = help.argument.iter().map(|line| (line, false));
    let about = help.about.iter().map(|line| (line, true));
    rows.extend(
        argument
            .chain(about)
            .map(|(line, quiet)| said_row(line, quiet)),
    );
    Some(Popup {
        rows,
        above: true,
        back: 0,
        selected: None,
        surface: None,
    })
}

/// The face of what a language server offers beside a line.
const LENS_FACE: &str = "code-lens";
const HINT_FACE: &str = "inlay-hint";

/// The face of the other uses of what is at the cursor.
const HIGHLIGHT_FACE: &str = "symbol-highlight";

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
fn prompt_view(editor: &Editor, prompt: &vyne_core::Prompt, page: usize) -> Prompt {
    let cut = |text: &str| text[..text.floor_char_boundary(LINE_BYTES)].to_owned();
    let mut input = prompt.input();
    let mut cursor = prompt.cursor();
    if prompt.is_secret() {
        // A secret leaves the server as one dot for each character.
        cursor = input[..cursor].chars().count() * '•'.len_utf8();
        input = "•".repeat(input.chars().count());
    }
    // Of a very long input, the part ending where the cursor is.
    let start = input.ceil_char_boundary(cursor.saturating_sub(LINE_BYTES / 2));
    let first = prompt
        .selected()
        .map_or(0, |selected| selected / page * page);
    Prompt {
        label: cut(prompt.label()),
        input: cut(&input[start..]),
        cursor: (cursor - start) as u64,
        narrowed: prompt.narrowed().saturating_sub(start) as u64,
        candidates: prompt
            .candidates_from(first)
            .take(page)
            .map(|candidate| {
                let text = cut(&candidate.text);
                let faces = editor.row_faces(&text, &candidate.kind);
                let faces = faces.into_iter().map(|(range, face)| Stretch {
                    start: range.start as u64,
                    end: range.end as u64,
                    face,
                });
                Candidate {
                    faces: faces.collect(),
                    text,
                    note: cut(&candidate.note),
                    kind: cut(&candidate.kind),
                    key: cut(&candidate.key),
                    group: cut(&candidate.group),
                }
            })
            .collect(),
        first: first as u64,
        selected: prompt
            .counted()
            .map_or_else(|| prompt.selected(), |(at, _)| at)
            .map(|selected| selected as u64),
        matches: prompt
            .counted()
            .map_or_else(|| prompt.matches(), |(_, total)| total) as u64,
        loading: prompt.is_loading(),
        preview: prompt
            .selected()
            .and_then(|selected| prompt.candidates_from(selected).next())
            .map(|candidate| cut(&candidate.preview))
            .unwrap_or_default(),
        preview_faces: Vec::new(),
    }
}

/// The faces of a preview that is text of the buffer asked from, by its syntax.
fn preview_faces(
    editor: &Editor,
    session: &Session,
    prompt: &vyne_core::Prompt,
    preview: &str,
) -> Vec<Stretch> {
    let candidate = prompt
        .selected()
        .and_then(|selected| prompt.candidates_from(selected).next());
    let from = candidate.and_then(|candidate| candidate.preview_at);
    let open = editor.buffer(session.window().buffer);
    let (Some(from), Some(open)) = (from, open) else {
        return Vec::new();
    };
    let Some(tree) = open.tree() else {
        return Vec::new();
    };
    let text = open.buffer().text();
    let to = from.saturating_add(preview.len());
    // Only while the buffer still holds what is previewed there.
    if preview.is_empty() || text.slice(from..to).as_deref() != Some(preview) {
        return Vec::new();
    }
    let floor = |at: usize| text.floor_char_boundary(at);
    let read = |range: Range<usize>| {
        let read = text.slice(floor(range.start)..floor(range.end));
        read.unwrap_or_default()
    };
    let found = tree.highlights(from..to, read).into_iter();
    let stretches = found.flat_map(|found| {
        let start = floor(found.range.start.clamp(from, to)) - from;
        let end = floor(found.range.end.clamp(from, to)) - from;
        let faces = match start < end {
            true => syntax_faces(editor.style(), found.capture, found.face),
            false => Vec::new(),
        };
        faces.into_iter().map(move |face| Stretch {
            start: start as u64,
            end: end as u64,
            face,
        })
    });
    stretches.take(PARSED).collect()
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
        folded: 0,
        indent: 0,
    }
}

/// The number of the line each row is of.
pub fn row_numbers(first_line: u64, lines: &[Line]) -> Vec<u64> {
    let mut number = first_line;
    let mut found = Vec::with_capacity(lines.len());
    for (index, row) in lines.iter().enumerate() {
        if index > 0 && !row.continues {
            number += 1 + lines[index - 1].folded;
        }
        found.push(number);
    }
    found
}

/// How tall each row is, in hundredths of a base line: the weight of the line it is
/// of, which is the largest scale of the faces covering any text of that line, never
/// under 100. A client of `scaled_faces` draws by the same figures.
pub fn row_weights<'a>(
    first_line: u64,
    lines: &[Line],
    highlights: impl IntoIterator<Item = &'a Highlight>,
    scale_of: impl Fn(&str) -> Option<u16>,
) -> Vec<u16> {
    let numbers = row_numbers(first_line, lines);
    let mut scales: Vec<Vec<Option<u16>>> = vec![Vec::new(); lines.len()];
    for found in highlights {
        let Some(scale) = scale_of(&found.face) else {
            continue;
        };
        let from = numbers.partition_point(|&number| number < found.start.line);
        for (index, row) in lines.iter().enumerate().skip(from) {
            let number = numbers[index];
            if number > found.end.line {
                break;
            }
            let (start, end) = (row.start, row.start + row.text.len() as u64);
            let covered = match start == end {
                true => found.start.line < number && number < found.end.line,
                false => {
                    (found.start.line, found.start.column) < (number, end)
                        && (found.end.line, found.end.column) > (number, start)
                }
            };
            if covered {
                scales[index].push(Some(scale));
            }
        }
    }
    // Every row of a line is as tall as the line, since it wraps by that.
    let mut weights: Vec<u16> = scales.into_iter().map(vyne_core::line_weight).collect();
    let mut index = 0;
    while index < weights.len() {
        let end = numbers[index..]
            .iter()
            .take_while(|&&n| n == numbers[index])
            .count()
            + index;
        let most = weights[index..end].iter().copied().max().unwrap_or(100);
        weights[index..end].fill(most);
        index = end;
    }
    weights
}

/// How many of rows of these weights a window of `rows` lines holds, scrolled
/// `offset` 65,536ths of a line: whole rows, and with an offset one that runs off the
/// bottom. Never none.
fn fitting(weights: &[u16], rows: usize, offset: u16) -> usize {
    let room = rows * 100 + usize::from(offset) * 100 / 65536;
    let mut start = 0;
    let mut held = 0;
    for &weight in weights {
        let end = start + usize::from(weight);
        let fits = if offset == 0 {
            end <= room
        } else {
            start < room
        };
        if !fits && held > 0 {
            break;
        }
        held += 1;
        start = end;
    }
    held.max(1.min(weights.len()))
}

/// The rows of a window that wraps or folds its lines, from the one at `top`, and
/// the part of each line they are of, which is what rules of font lock are matched
/// against, with the line's number.
fn wrapped(
    rows: Rows<'_>,
    top: usize,
    most: usize,
    head: usize,
    line_bytes: usize,
) -> (Vec<Line>, Vec<(usize, Line)>) {
    let text = rows.text;
    let (mut shown, mut whole) = (Vec::new(), Vec::new());
    let mut line = text.line_of(top);
    while shown.len() < most && line < text.line_count() {
        let range = text.line_range(line);
        let starts = rows.of(line);
        let after = line + 1;
        let after = rows.hidden.holding(after).map_or(after, |held| held.end);
        let lead = rows.lead(line) as u64;
        let folded = (after - line - 1) as u64;
        // A line too long to be parted is shown as it is where none are wrapped, as
        // every line of a window that only folds is.
        if rows.columns == usize::MAX || range.len() > WRAPPED_BYTES {
            let mut row = part(text, line, head, line_bytes);
            row.folded = folded;
            shown.push(row);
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
                    folded: if index + 1 == starts.len() { folded } else { 0 },
                    indent: if index > 0 { lead } else { 0 },
                });
            shown.extend(found);
        }
        whole.push((line, part(text, line, head, line_bytes)));
        line = after;
    }
    (shown, whole)
}

/// The bar of workspaces, which one alone needs none of unless the bar has segments.
fn workspaces(editor: &Editor, session: SessionId) -> Vec<Workspace> {
    let all = editor.workspaces();
    let hidden = editor.style().setting(WORKSPACE_SETTING) == Some(&Setting::Bool(false));
    let mut segments = editor.segments().iter();
    let said = segments.any(|segment| segment.line == SegmentLine::Workspace);
    if (all.len() < 2 && !said) || hidden {
        return Vec::new();
    }
    let here = editor.workspace_of(session);
    all.iter()
        .map(|workspace| Workspace {
            id: workspace.id.0,
            name: workspace.name.clone(),
            current: here == Some(workspace.id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use vyne_protocol::{Node, ServerMessage, decode, encode};

    use super::*;

    fn window(name: &str, focused: bool) -> Element {
        Element::Window(TextWindow {
            surface: None,
            terminal: None,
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
            selected: 0,
            focused,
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
            open_windows: false,
            scaled_faces: false,
        }
    }

    #[test]
    fn a_semantic_token_is_drawn_in_a_face_a_theme_has() {
        let themed = |name: &str| ["function", "comment"].contains(&name);
        assert_eq!(token_face("function.builtin", themed), Some("function"));
        assert_eq!(token_face("comment.documentation", themed), None);
        assert_eq!(token_face("variable", themed), None);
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
            open_windows: false,
            scaled_faces: false,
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
            workspaces: Vec::new(),
            workspace_status: Vec::new(),
            key_row: Vec::new(),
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
