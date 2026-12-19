//! A frame laid out in the cells of the terminal.
//!
//! [`paint`] turns what the client says to draw into a [`Grid`], the places that
//! clicks go to, and where the terminal's cursor is to be. [`Screen`] is the
//! [`Renderer`] that does that against a terminal.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use unicode_width::UnicodeWidthChar;
use vyne_client::icons::Icon;
use vyne_client::layout::{self, CURSOR, HEADING, LENS, PLACE};
use vyne_client::look::{CursorLine, CursorShape, LineLook, Look, Metrics, Palette};
use vyne_client::status::{Shown, Words, one_line};
use vyne_client::surface::{self, Border, Paint};
use vyne_client::{
    Clipboard, Event, Float, Frame, Frontend, Pane, Panes, PromptPanel, Renderer, Space,
    StatusLine, TabLine, TextArea,
};
use vyne_protocol::{Menu, Popup, TAB_ROWS};

use crate::canvas::{self, Image, Mode};
use crate::colour::Depth;
use crate::grid::{Cursor, Grid, Style};
use crate::mouse::{Action, Hits, Rect, Shared};

/// The widest a tab's label is drawn, in columns.
const TAB_LABEL: usize = 24;

/// The columns and rows a surface shown at the cursor is given, at most.
const SURFACE_POPUP: (usize, usize) = (60, 12);

/// What decides how a frame looks apart from the frame.
#[derive(Clone, Debug)]
pub struct Options {
    /// Whether the terminal's background is dark, which decides which of a theme's
    /// two appearances to use.
    pub dark: bool,
    /// Whether to paint the theme's background. By default the terminal's own shows,
    /// with whatever transparency it has.
    pub theme_background: bool,
    /// How a canvas is drawn: see [`crate::canvas`].
    pub canvas: Mode,
}

/// A frame, drawn.
pub struct Painted {
    pub grid: Grid,
    pub hits: Hits,
    pub cursor: Option<Cursor>,
    /// Each window's columns of text and the columns beside them, as the server is
    /// to be told.
    pub measures: Vec<(u64, u32, u32)>,
    /// Whether a bar of workspaces takes the top row.
    pub bar: bool,
    /// How many lines the message area takes: more than one for a grid of keys.
    pub lines: usize,
    /// Whether windows have status lines, one of which takes a row of text.
    pub status: bool,
    /// The pictures to put under the cells, where the terminal draws them.
    pub images: Vec<Image>,
}

/// How many columns a text takes.
pub fn width(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// The text shortened to fit in `room` columns, ending in an ellipsis if it was cut.
fn shortened(text: &str, room: usize) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        if width(&out) + c.width().unwrap_or(0) + 1 > room {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// The spans of a line with the padding of key caps taken off where one stands beside another: the chip
/// is padded for a window, and in cells two would read as "C-x   C-f".
fn tight(spans: &[surface::Span]) -> Vec<surface::Span> {
    let cap = |n: Option<&surface::Span>| n.is_some_and(|span| span.face.contains("keycap"));
    let gap = |n: Option<&surface::Span>| n.is_some_and(|span| span.text == " ");
    spans
        .iter()
        .enumerate()
        .map(|(n, span)| {
            let mut text = span.text.as_str();
            if cap(Some(span)) {
                if n >= 2 && gap(spans.get(n - 1)) && cap(spans.get(n - 2)) {
                    text = text.trim_start();
                }
                if gap(spans.get(n + 1)) && cap(spans.get(n + 2)) {
                    text = text.trim_end();
                }
            }
            surface::Span {
                text: text.to_owned(),
                ..span.clone()
            }
        })
        .collect()
}

/// Lays out `frame` on a screen of `size` columns and rows.
pub fn paint(
    frontend: &Frontend,
    frame: &Frame<'_>,
    size: (usize, usize),
    options: &Options,
) -> Painted {
    let palette = Palette::new(&frontend.model().style, options.dark);
    let mut painter = Painter {
        grid: Grid::new(size.0, size.1),
        hits: Hits::default(),
        cursor: None,
        measures: Vec::new(),
        palette,
        metrics: palette.metrics(),
        base: options.theme_background.then(|| palette.base()),
        width: size.0,
        height: size.1,
        surfaces: &frontend.model().surfaces,
        mode: options.canvas,
        images: Vec::new(),
    };
    painter.frame(frame);
    let status = painter.metrics.status_line > 0.;
    let bar = !frame.workspaces.is_empty() || !frame.workspace_segments.is_empty();
    Painted {
        grid: painter.grid,
        hits: painter.hits,
        cursor: painter.cursor,
        measures: painter.measures,
        bar,
        lines: bottom_lines(frame),
        status,
        images: painter.images,
    }
}

/// The lines under the text: the buffer's keys, and above them a message when there is one.
fn bottom_lines(frame: &Frame<'_>) -> usize {
    let keys = vyne_client::status::key_grid(frame.keys.len()).1;
    let said = frame.prompt.is_none()
        && frame
            .messages
            .as_deref()
            .is_some_and(|words| !words.is_empty());
    (keys + usize::from(said && keys > 0)).max(1)
}

struct Painter<'a> {
    grid: Grid,
    hits: Hits,
    cursor: Option<Cursor>,
    measures: Vec<(u64, u32, u32)>,
    palette: Palette<'a>,
    metrics: Metrics,
    /// The colour behind everything, if the theme's is to show.
    base: Option<u32>,
    width: usize,
    height: usize,
    /// What plugins have made, by number, for the windows that show them.
    surfaces: &'a BTreeMap<u64, vyne_protocol::Surface>,
    mode: Mode,
    images: Vec<Image>,
}

impl Painter<'_> {
    fn look(&self, look: Look) -> Style {
        // Text in the theme's plain colour is left to the terminal's own, which
        // shows on its background whichever it is.
        let plain = look.foreground == self.palette.text() && self.base.is_none();
        Style {
            foreground: (!plain).then_some(look.foreground),
            background: look.background.or(self.base),
            bold: look.bold || look.weight.is_some_and(|weight| weight >= 600),
            italic: look.italic,
            underline: look.underline,
            strikethrough: look.strikethrough,
            reverse: false,
        }
    }

    /// The style of text in these faces, the last on top.
    fn style(&self, faces: &[&str]) -> Style {
        self.look(self.palette.look(faces.iter().copied()))
    }

    fn colours(&self, foreground: u32, background: Option<u32>) -> Style {
        Style {
            foreground: Some(foreground),
            background: background.or(self.base),
            ..Style::default()
        }
    }

    fn muted(&self) -> Style {
        self.colours(self.palette.foreground("muted"), None)
    }

    fn border(&self) -> Style {
        self.colours(self.palette.foreground("border"), None)
    }

    /// The colour of the lines of an interface a plugin draws.
    fn ui_border(&self) -> Style {
        self.colours(self.palette.foreground("ui-border"), None)
    }

    /// What lists and menus are drawn on.
    fn raised(&self) -> Option<u32> {
        Some(self.palette.either_background("menu", "raised"))
    }

    fn rect(&self, x: usize, y: usize, width: usize, height: usize) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn frame(&mut self, frame: &Frame<'_>) {
        if self.base.is_some() {
            let style = self.colours(self.palette.text(), None);
            self.grid.fill(0, 0, self.width, self.height, style);
        }
        let mut top = 0;
        if !frame.workspaces.is_empty() || !frame.workspace_segments.is_empty() {
            self.workspace_bar(frame, 0);
            top = 1;
        }
        let lines = bottom_lines(frame);
        let high = self.height.saturating_sub(top + lines);
        let room = self.rect(0, top, self.width, high);
        if let Some(panes) = &frame.panes {
            self.panes(panes, room);
        }
        if let Some(float) = &frame.float {
            self.float(float, room);
        }
        let message = self.height.saturating_sub(lines);
        let above = message.saturating_sub(top);
        if let Some(menu) = frame.menu {
            self.menu(menu, message, above);
        } else if let Some(hints) = &frame.hints {
            self.hints(hints, message, above);
        }
        match &frame.prompt {
            Some(prompt) => {
                let said = frame.messages.as_deref().unwrap_or_default();
                self.prompt(prompt, said, message, above)
            }
            None => match frame.messages.as_deref() {
                Some(words) if !words.is_empty() => {
                    self.messages(words, message);
                    // A message does not hide the buffer's keys: they stay below it.
                    if !frame.keys.is_empty() {
                        self.keys(frame.keys, message + 1);
                    }
                }
                _ => self.keys(frame.keys, message),
            },
        }
    }

    /// The buffer's keys as the design lays them out: a cap for each, then what it
    /// does, in columns that fill across.
    fn keys(&mut self, keys: &[vyne_protocol::KeyAction], y: usize) {
        let columns = vyne_client::status::key_columns(keys, self.width.saturating_sub(2));
        let key = Style {
            foreground: Some(self.palette.either_foreground("key", "number")),
            background: Some(self.palette.either_background("key", "selection")),
            ..self.style(&["text"])
        };
        let label = self.style(&["muted"]);
        let across = (self.width.saturating_sub(2)) / columns.max(1);
        for (n, one) in keys.iter().enumerate() {
            let (row, column) = (n / columns.max(1), n % columns.max(1));
            let (left, right) = (1 + column * across, 1 + (column + 1) * across);
            let mut x = left;
            for cap in vyne_client::status::caps(&one.key) {
                x = self
                    .grid
                    .put(x, y + row, &format!(" {} ", one_line(cap)), key, 0, right)
                    + 1;
            }
            let end = right.saturating_sub(1);
            // A label that does not fit ends in an ellipsis, not mid-word.
            let said = shortened(&one_line(&one.label), end.saturating_sub(x));
            self.grid.put(x, y + row, &said, label, 0, end);
        }
    }

    fn workspace_bar(&mut self, frame: &Frame<'_>, y: usize) {
        let back = self.palette.own_background("workspace-line");
        let back = back.unwrap_or_else(|| self.palette.background("surface"));
        let line = self.colours(self.palette.foreground("muted"), Some(back));
        self.grid.fill(0, y, self.width, 1, line);
        let label = self.metrics.workspace_label.clone();
        let mut x = 1;
        for (place, workspace) in frame.workspaces.iter().enumerate() {
            // Counted from 1 by position, as the window and the design count them.
            let text = label
                .replace("{number}", &(place + 1).to_string())
                .replace("{name}", &one_line(&workspace.name));
            let text = format!(" {text} ");
            let faces: &[&str] = if workspace.current {
                &["workspace-current"]
            } else {
                &["workspace"]
            };
            let mut style = self.style(faces);
            style.background = style.background.or(Some(back));
            if workspace.current && self.palette.own_background("workspace-current").is_none() {
                style.reverse = true;
                style.bold = true;
            } else if !workspace.current && self.palette.own_foreground("workspace").is_none() {
                style.foreground = Some(self.palette.foreground("muted"));
            }
            let end = self.grid.put(x, y, &text, style, 0, self.width);
            let id = workspace.id;
            self.hits
                .hits
                .push((self.rect(x, y, end - x, 1), Action::Workspace(id)));
            x = end + 1;
        }
        let quiet = self.palette.foreground("muted");
        let look = LineLook {
            text: quiet,
            quiet,
            behind: back,
            coloured: true,
            nano: false,
        };
        self.segments(&frame.workspace_segments, y, self.width, 0, look, true);
    }

    /// Writes a line's segments: those of the left end from `x`, those of the right
    /// end against `x + room`.
    fn segments(
        &mut self,
        shown: &[Shown],
        y: usize,
        room: usize,
        x: usize,
        line: LineLook,
        skip_left: bool,
    ) {
        let size = |one: &Shown| {
            let label = if one.label { 2 } else { 0 };
            let mark = if one.modified { 2 } else { 0 };
            width(&one_line(&one.text)) + label + mark
        };
        // In the nano style the badge is flush with the line's start, and one column
        // parts what stands after it.
        let (start, gap) = if line.nano { (0, 1) } else { (1, 2) };
        let (right, left): (Vec<&Shown>, Vec<&Shown>) = shown.iter().partition(|one| one.right);
        let taken = right.iter().map(|one| size(one) + 2).sum::<usize>();
        let right_x = (x + room).saturating_sub(taken.saturating_sub(1)).max(x);
        let limit = if right.is_empty() {
            x + room
        } else {
            right_x.saturating_sub(1)
        };
        let left = if skip_left { Vec::new() } else { left };
        let ends = [(right, right_x, x + room, 2), (left, x + start, limit, gap)];
        for (ones, mut place, limit, gap) in ends {
            for one in ones {
                let size = size(one);
                self.segment(one, place, y, line, limit);
                // Where a segment that can be clicked is, from the width written.
                if one.action {
                    let rect = self.rect(place, y, size.min(limit.saturating_sub(place)), 1);
                    self.hits
                        .hits
                        .push((rect, Action::Segment(one.name.clone())));
                }
                place += size + gap;
            }
        }
    }

    fn segment(&mut self, one: &Shown, mut x: usize, y: usize, line: LineLook, limit: usize) {
        if one.label {
            x += 1;
        }
        // The theme's own background is left to the terminal.
        let back = (line.behind != self.palette.base()).then_some(line.behind);
        let back = back.or(self.base);
        for (text, look) in self.palette.segment(one, &line) {
            let style = Style {
                foreground: Some(look.foreground),
                background: look.background.or(back),
                ..self.look(look)
            };
            x = self.grid.put(x, y, &one_line(&text), style, 0, limit);
        }
        if one.modified {
            let mark = self.colours(self.palette.foreground("warning"), back);
            self.grid.put(x + 1, y, "●", mark, 0, limit);
        }
    }

    fn panes(&mut self, panes: &Panes<'_>, room: Rect) {
        match panes {
            Panes::Window(pane) => self.window(pane, room),
            Panes::Split {
                right,
                share,
                first,
                second,
            } => {
                let window = second.windows()[0].text.window.id;
                if *right {
                    let second_w = room.width * usize::from(*share) / 10_000;
                    let first_w = room.width - second_w;
                    // The division is the last column of the first window's room.
                    let divide = room.x + first_w.saturating_sub(1);
                    let style = self.border();
                    for y in room.y..room.y + room.height {
                        self.grid.put(divide, y, "│", style, 0, divide + 1);
                    }
                    let (x, span) = (room.x, room.width);
                    let at = self.rect(divide, room.y, 1, room.height);
                    self.hits.hits.push((
                        at,
                        Action::Divide {
                            window,
                            across: true,
                            from: x,
                            span,
                        },
                    ));
                    let inner = self.rect(room.x, room.y, first_w.saturating_sub(1), room.height);
                    self.panes(first, inner);
                    let rest = self.rect(room.x + first_w, room.y, second_w, room.height);
                    self.panes(second, rest);
                } else {
                    let high = (first.rows() as usize + 1).min(room.height.saturating_sub(1));
                    let (from, span) = (room.y, room.height);
                    // The line between the two: the status line of the window above,
                    // or, where status lines are above their text, of the one below,
                    // under its tabs.
                    let between = if self.metrics.status_top && self.metrics.status_line > 0. {
                        let tabbed = second.windows()[0].tabs.is_some();
                        room.y + high + if tabbed { TAB_ROWS as usize } else { 0 }
                    } else {
                        room.y + high.saturating_sub(1)
                    };
                    let status = self.rect(room.x, between, room.width, 1);
                    self.hits.hits.push((
                        status,
                        Action::Divide {
                            window,
                            across: false,
                            from,
                            span,
                        },
                    ));
                    self.panes(first, self.rect(room.x, room.y, room.width, high));
                    let rest = self.rect(room.x, room.y + high, room.width, room.height - high);
                    self.panes(second, rest);
                }
            }
        }
    }

    fn float(&mut self, float: &Float<'_>, room: Rect) {
        let high =
            (room.height * usize::from(float.share) / 100).clamp(4.min(room.height), room.height);
        let wide =
            (room.width * usize::from(float.wide) / 10_000).clamp(10.min(room.width), room.width);
        let (x, y) = (
            room.x + (room.width - wide) / 2,
            room.y + (room.height - high) / 2,
        );
        let back = self.colours(self.palette.text(), Some(self.palette.base()));
        self.grid.fill(x, y, wide, high, back);
        let border = Style {
            background: Some(self.palette.base()),
            ..self.border()
        };
        let line = "─".repeat(wide.saturating_sub(2));
        if wide >= 2 && high >= 2 {
            self.grid
                .put(x, y, &format!("┌{line}┐"), border, 0, x + wide);
            self.grid
                .put(x, y + high - 1, &format!("└{line}┘"), border, 0, x + wide);
            for row in y + 1..y + high - 1 {
                self.grid.put(x, row, "│", border, 0, x + 1);
                self.grid.put(x + wide - 1, row, "│", border, 0, x + wide);
            }
        }
        let inner = self.rect(x + 1, y + 1, wide.saturating_sub(2), high.saturating_sub(2));
        self.window(&float.pane, inner);
    }

    fn window(&mut self, pane: &Pane<'_>, room: Rect) {
        let id = pane.text.window.id;
        let mut y = room.y;
        if let Some(tabs) = &pane.tabs {
            self.tab_line(
                tabs,
                id,
                self.rect(room.x, y, room.width, 2.min(room.height)),
            );
            y += 2;
        }
        let status = self.metrics.status_line > 0.;
        let left = (room.y + room.height).saturating_sub(y);
        let high = match status {
            true => left.saturating_sub(1),
            false => left.min(pane.text.window.rows as usize),
        };
        let top = status && self.metrics.status_top;
        let text = self.rect(room.x, y + usize::from(top), room.width, high);
        self.text_area(&pane.text, text);
        self.hits.windows.push((text, id));
        if status {
            let row = if top { y } else { y + high };
            self.status_line(&pane.status, self.rect(room.x, row, room.width, 1));
        } else if high < left {
            // The server leaves a line between windows one above the other.
            let (rule, style) = ("─".repeat(room.width), self.border());
            self.grid
                .put(room.x, y + high, &rule, style, 0, room.x + room.width);
        }
    }

    fn tab_line(&mut self, tabs: &TabLine<'_>, window: u64, room: Rect) {
        let back = self.palette.own_background("tab-line");
        let line = self.colours(self.palette.foreground("muted"), back);
        self.grid.fill(room.x, room.y, room.width, 1, line);
        let rule = "─".repeat(room.width);
        self.grid.put(
            room.x,
            room.y + 1,
            &rule,
            self.border(),
            0,
            room.x + room.width,
        );
        let limit = room.x + room.width;
        let mut x = room.x;
        if let Some(buffer) = tabs.before {
            let end = self.grid.put(x, room.y, "‹", line, 0, limit);
            self.hits.hits.push((
                self.rect(x, room.y, 1, 1),
                Action::Tab {
                    window,
                    buffer,
                    close: false,
                },
            ));
            x = end;
        }
        let own = self.palette.own_background("tab-current").is_some();
        for tab in tabs.shown {
            let mut style = line;
            if tab.active {
                style = self.style(&["tab-current"]);
                style.foreground = style.foreground.or(Some(self.palette.text()));
                style.reverse = !own;
                style.bold = true;
            }
            style.italic = tab.preview;
            let label = format!(" {} ", shortened(&one_line(&tab.label), TAB_LABEL));
            let end = self.grid.put(x, room.y, &label, style, 0, limit);
            let buffer = tab.buffer;
            self.hits.hits.push((
                self.rect(x, room.y, end - x, 1),
                Action::Tab {
                    window,
                    buffer,
                    close: false,
                },
            ));
            let mark = if tab.modified { "● " } else { "× " };
            let closed = self.grid.put(end, room.y, mark, style, 0, limit);
            self.hits.hits.push((
                self.rect(end, room.y, closed - end, 1),
                Action::Tab {
                    window,
                    buffer,
                    close: true,
                },
            ));
            x = closed + 1;
        }
        if let Some(buffer) = tabs.after {
            let at = x.min(limit.saturating_sub(1));
            self.grid.put(at, room.y, "›", line, 0, limit);
            self.hits.hits.push((
                self.rect(at, room.y, 1, 1),
                Action::Tab {
                    window,
                    buffer,
                    close: false,
                },
            ));
        }
        let right: Vec<Shown> = tabs
            .segments
            .iter()
            .filter(|one| one.right)
            .cloned()
            .collect();
        let quiet = self.palette.foreground("muted");
        let look = LineLook {
            text: quiet,
            quiet,
            behind: back.unwrap_or_else(|| self.palette.base()),
            coloured: tabs.focused,
            nano: false,
        };
        self.segments(&right, room.y, room.width, room.x, look, true);
    }

    fn status_line(&mut self, status: &StatusLine<'_>, room: Rect) {
        let face = if status.focused {
            "status-line"
        } else {
            "status-line-inactive"
        };
        let text = self.palette.own_foreground(face);
        let plain = if status.focused { "text" } else { "muted" };
        let foreground = text.unwrap_or_else(|| self.palette.foreground(plain));
        let back = self.palette.own_background(face);
        let back = back.or_else(|| self.palette.own_background("status-line"));
        let shade = if self.metrics.status_nano {
            "raised"
        } else {
            "surface"
        };
        let back = back.unwrap_or_else(|| self.palette.background(shade));
        let style = Style {
            foreground: Some(foreground),
            background: Some(back),
            reverse: false,
            ..Style::default()
        };
        self.grid.fill(room.x, room.y, room.width, 1, style);
        let look = LineLook {
            text: foreground,
            quiet: text.unwrap_or_else(|| self.palette.foreground("muted")),
            behind: back,
            coloured: status.focused,
            nano: self.metrics.status_nano,
        };
        self.segments(&status.segments, room.y, room.width, room.x, look, false);
    }

    fn text_area(&mut self, text: &TextArea<'_>, room: Rect) {
        let window = text.window;
        if let Some(screen) = &window.terminal {
            self.terminal(screen, window.focused, window.id, room);
            return;
        }
        // A window that shows a surface that has come shows it in place of text.
        if let Some(surface) = window.surface.and_then(|id| self.surfaces.get(&id)) {
            self.measures.push((window.id, room.width as u32, 0));
            self.surface(surface, room, true);
            return;
        }
        let metrics = self.metrics.clone().in_window(&window.settings);
        let gutter = text.gutter.min(room.width.saturating_sub(1));
        let across = room.width - gutter;
        // One column is left for a cursor after the last character of a row.
        let columns = across.saturating_sub(1).max(1) as u32;
        self.measures.push((window.id, columns, gutter as u32 + 1));
        let rows = text.rows(metrics.cursor_line_unfocused);
        let primary = rows.iter().enumerate().find_map(|(index, row)| {
            let cursor = row.cursors.iter().find(|cursor| cursor.primary)?;
            let start = cursor.range.start.min(row.text.len());
            Some((index, width(&row.text[..start])))
        });
        // Moved sideways, as far as it takes to keep the cursor in sight.
        let shift = primary.map_or(0, |(_, column)| (column + 1).saturating_sub(across));
        let text_x = room.x + gutter;
        let limit = room.x + room.width;
        let line_back = self.palette.own_background("current-line");
        for (index, row) in rows.iter().enumerate().take(room.height) {
            let y = room.y + index;
            let current = line_back.filter(|_| row.current);
            let wash = |style: Style| Style {
                background: current.or(style.background),
                ..style
            };
            let shown = metrics.cursor_line;
            if let Some(back) = current {
                let across_row = match shown {
                    CursorLine::Row => Some((room.x, room.width)),
                    CursorLine::Text => Some((text_x, across)),
                    CursorLine::Number => Some((room.x, gutter)),
                    CursorLine::Off => None,
                };
                if let Some((x, wide)) = across_row {
                    let style = Style {
                        background: Some(back),
                        ..Style::default()
                    };
                    self.grid.fill(x, y, wide, 1, style);
                }
            }
            if let Some(face) = row.filled() {
                let style = self.style(&[face]);
                // A card starts a cell before its text, not at the window's side.
                let lead = if layout::is_card(face) {
                    (row.text.len() - row.text.trim_start().len()).saturating_sub(1)
                } else {
                    0
                };
                self.grid.fill(
                    text_x + lead,
                    y,
                    across.saturating_sub(lead),
                    1,
                    Style {
                        foreground: None,
                        ..style
                    },
                );
            }
            self.gutter(
                text,
                row,
                room.x,
                y,
                &metrics,
                gutter,
                current.is_some() && shown != CursorLine::Text,
            );
            // Without a cursor of the primary selection, which the terminal shows.
            let mut drawn = row.clone();
            drawn.cursors.retain(|cursor| !cursor.primary);
            let mut at = 0;
            let mut byte = 0;
            for segment in layout::segments(&drawn) {
                let piece = &row.text[byte..byte + segment.len];
                byte += segment.len;
                let under = segment.faces.contains(&CURSOR);
                let faces: Vec<&str> = segment
                    .faces
                    .iter()
                    .copied()
                    .filter(|face| *face != CURSOR)
                    .collect();
                // What is selected shows on the cursor's line too.
                let mut style = if faces.contains(&layout::SELECTION) {
                    self.style(&faces)
                } else {
                    wash(self.style(&faces))
                };
                style.reverse = under;
                let spelled = if metrics.whitespace {
                    self.blanks(row, byte - segment.len, piece)
                } else {
                    piece.to_owned()
                };
                let skip = shift.saturating_sub(at);
                let x = text_x + at.saturating_sub(shift);
                self.grid.put(x, y, &spelled, style, skip, limit);
                at += width(piece);
            }
            let end =
                |cursor: &layout::Cursor| cursor.range.start == cursor.range.end && !cursor.primary;
            for cursor in row.cursors.iter().filter(|cursor| end(cursor)) {
                let column = width(&row.text[..cursor.range.start.min(row.text.len())]);
                let x = text_x + column.saturating_sub(shift);
                self.grid.put(
                    x,
                    y,
                    " ",
                    Style {
                        reverse: true,
                        ..Style::default()
                    },
                    0,
                    limit,
                );
            }
            if across > 0 {
                let place = Action::Place {
                    window: window.id,
                    line: row.number,
                    left: text_x,
                    shift,
                    row: Box::new(row.clone()),
                };
                let at = self.rect(text_x, y, across, 1);
                self.hits.hits.push((at, place));
            }
            self.places(row, text_x, y, shift, across, window.id);
        }
        if let (true, Some((index, column))) = (window.focused, primary) {
            let (x, y) = (text_x + column - shift, room.y + index);
            if y < room.y + room.height {
                let shape = match metrics.cursor {
                    CursorShape::Block => 2,
                    CursorShape::Bar => 6,
                    CursorShape::Underline => 4,
                };
                self.cursor = Some(Cursor { x, y, shape });
                if let Some(popup) = &window.popup {
                    self.popup(popup, x, y, room);
                }
            }
        }
    }

    /// A terminal's screen, as its runs say, in the faces the theme gives its colours.
    /// Its size is told to the server by the window's columns and rows.
    fn terminal(&mut self, screen: &vyne_protocol::TermScreen, focused: bool, id: u64, room: Rect) {
        let plain = Style {
            foreground: None,
            ..self.style(&[])
        };
        let back = self.palette.own_background("term-background");
        let plain = Style {
            background: back.or(plain.background),
            ..plain
        };
        self.grid
            .fill(room.x, room.y, room.width, room.height, plain);
        self.measures.push((id, room.width as u32, 0));
        // The line saying the program ended takes the last row, and the rows move up.
        let lift = vyne_client::term::lifted(screen);
        self.hits.hits.push((
            room,
            Action::Cells {
                window: id,
                x: room.x,
                y: room.y,
                lift,
            },
        ));
        for piece in vyne_client::term::pieces(screen) {
            let run = &piece.run;
            let (row, col) = (usize::from(run.row), usize::from(run.col));
            if row < lift || row - lift >= room.height || col >= room.width {
                continue;
            }
            let looked = vyne_client::term::looks(&self.palette, run);
            let style = Style {
                foreground: (!looked.hidden).then_some(looked.foreground),
                background: looked.background.or(plain.background),
                bold: looked.bold,
                italic: looked.italic,
                underline: looked.underline || piece.link,
                strikethrough: looked.strike,
                reverse: false,
            };
            let text = if looked.hidden {
                " ".repeat(run.text.chars().count())
            } else {
                run.text.clone()
            };
            self.grid.put(
                room.x + col,
                room.y + row - lift,
                &text,
                style,
                0,
                room.x + room.width,
            );
        }
        // What copy mode has selected is shown reversed, where it is as well as where
        // there is no text.
        for row in 0..screen.rows {
            let y = room.y + usize::from(row);
            if let (Some((from, to)), true) = (
                vyne_client::term::selected(screen, row),
                usize::from(row) >= lift,
            ) && y - lift < room.y + room.height
            {
                let x = room.x + usize::from(from);
                let width = usize::from(to - from).min((room.x + room.width).saturating_sub(x));
                self.grid.paint(x, y - lift, width, |style| Style {
                    reverse: !style.reverse,
                    ..style
                });
            }
        }
        let muted = Style {
            foreground: self.palette.own_foreground("muted").or(plain.foreground),
            ..plain
        };
        if let Some(why) = &screen.ended {
            let y = room.y + room.height.saturating_sub(1);
            self.grid.fill(room.x, y, room.width, 1, plain);
            let line = format!("{why} — q closes, r runs it again");
            let tone = Style {
                foreground: self
                    .palette
                    .own_foreground(if screen.failed { "error" } else { "success" })
                    .or(muted.foreground),
                ..muted
            };
            self.grid
                .put(room.x, y, &line, tone, 0, room.x + room.width);
        }
        if let Some(label) = vyne_client::term::state(screen) {
            let width = label.chars().count();
            if width < room.width {
                self.grid.put(
                    room.x + room.width - width,
                    room.y,
                    &label,
                    muted,
                    0,
                    room.x + room.width,
                );
            }
        }
        if let (true, Some((col, row))) = (focused, screen.cursor) {
            let (x, y) = (
                room.x + usize::from(col),
                (room.y + usize::from(row)).saturating_sub(lift),
            );
            if x < room.x + room.width && y < room.y + room.height {
                let shape = match screen.shape {
                    1 => 6,
                    2 => 4,
                    _ => 2,
                };
                self.cursor = Some(Cursor { x, y, shape });
            }
        }
    }

    /// The text of a row with the spaces and tabs marked, as a segment's piece of it.
    /// A surface, as `vyne_client::surface` lays it out.
    fn surface(&mut self, surface: &vyne_protocol::Surface, room: Rect, keys: bool) {
        // A popup takes no keys, so nothing in it has the keyboard.
        let focus = if keys { surface.focus } else { None };
        let plain = self.style(&[]);
        self.grid
            .fill(room.x, room.y, room.width, room.height, plain);
        let placed = surface::layout(&surface.root, room.width as u32, room.height as u32, width);
        for one in placed {
            let (x, y) = (room.x + one.x as usize, room.y + one.y as usize);
            let (w, h) = (one.width as usize, one.height as usize);
            match one.paint {
                Paint::Text(spans) => self.surface_text(&spans, (x, y, w, h)),
                Paint::Frame {
                    title,
                    border,
                    face,
                    background,
                } => {
                    if !background.is_empty() {
                        let style = self.style(&[background.as_str()]);
                        self.grid.fill(x, y, w, h, style);
                    }
                    self.surface_frame(&title, border, &face, (x, y, w, h));
                }
                Paint::Rule { across } => {
                    let style = self.ui_border();
                    if across {
                        self.grid.put(x, y, &"─".repeat(w), style, 0, x + w);
                    } else {
                        for row in y..y + h {
                            self.grid.put(x, row, "│", style, 0, x + 1);
                        }
                    }
                }
                Paint::Canvas(Ok(drawing)) => {
                    // The cells and the style of each face are borrowed together, so the
                    // grid is taken out for the time.
                    let mut grid = std::mem::replace(&mut self.grid, Grid::new(0, 0));
                    let faces = |face: &str| {
                        let faces = [face];
                        self.style(if face.is_empty() { &[] } else { &faces })
                    };
                    let image = canvas::paint(&mut grid, (x, y, w, h), &drawing, self.mode, &faces);
                    self.grid = grid;
                    self.images.extend(image);
                }
                Paint::Image { path, label, .. } => {
                    let mut grid = std::mem::replace(&mut self.grid, Grid::new(0, 0));
                    let faces = |face: &str| {
                        let faces = [face];
                        self.style(if face.is_empty() { &[] } else { &faces })
                    };
                    let image = canvas::paint_picture(
                        &mut grid,
                        (x, y, w, h),
                        (&path, &label),
                        self.mode,
                        &faces,
                    );
                    self.grid = grid;
                    self.images.extend(image);
                }
                Paint::Browser { url, label, .. } => {
                    let style = self.style(&["ui-muted"]);
                    let line = format!("[web page: {label}] {url}");
                    self.grid.put(x, y, &shortened(&line, w), style, 0, x + w);
                }
                Paint::Control {
                    element,
                    flat: true,
                    left,
                    right,
                    ..
                } => {
                    let (left, right) = (tight(&left), tight(&right));
                    // A row of a list: the chosen one is reversed across the whole width.
                    let mut plain = self.style(&["ui-text"]);
                    if focus == Some(element) {
                        plain.reverse = true;
                        plain.bold = true;
                    }
                    self.grid.fill(x, y, w, 1, plain);
                    if focus == Some(element) && x > room.x {
                        self.grid.put(x - 1, y, "▸", plain, 0, x);
                    }
                    let after = right.iter().map(|span| width(&span.text)).sum::<usize>();
                    let from = x + w.saturating_sub(after);
                    // The chosen row is in one style, so that its reversal shows throughout.
                    let side = |painter: &mut Self,
                                spans: &[surface::Span],
                                at: usize,
                                room: usize| {
                        if focus == Some(element) {
                            let all: String = spans.iter().map(|span| span.text.as_str()).collect();
                            painter
                                .grid
                                .put(at, y, &shortened(&all, room), plain, 0, at + room);
                        } else {
                            painter.surface_text(spans, (at, y, room, 1));
                        }
                    };
                    side(self, &left, x, w.saturating_sub(after + 1));
                    if from > x {
                        side(self, &right, from, after);
                    }
                }
                // A field: its label, then the box its lines are drawn in, and the caret on the
                // cell where the next character goes, as the terminal's cursor and reversed.
                Paint::Control {
                    element,
                    kind,
                    label,
                    value,
                    caret,
                    rows,
                    hint,
                    ..
                } if kind == "field" => {
                    let columns = surface::field_columns(one.width, &label, &hint, width);
                    let empty = value.is_empty() && !hint.is_empty();
                    let (lines, (column, row)) = if empty {
                        (vec![hint.clone()], (0, 0))
                    } else {
                        surface::field_view(&value, caret, columns, rows, width)
                    };
                    let (text, muted) = (self.style(&["ui-text"]), self.style(&["ui-muted"]));
                    let prefix = if hint.is_empty() {
                        format!("{label}: [")
                    } else {
                        "[".to_owned()
                    };
                    let left = self.grid.put(x, y, &prefix, muted, 0, x + w);
                    let end = x + w;
                    for (n, line) in lines.iter().enumerate() {
                        let padded = format!("{line:<columns$}");
                        let style = if empty { muted } else { text };
                        self.grid.put(left, y + n, &padded, style, 0, end);
                    }
                    // The bracket that closes the box is on its last row.
                    let last = rows.max(1) - 1;
                    self.grid.put(left + columns, y + last, "]", muted, 0, end);
                    if focus == Some(element) {
                        let (at, line) = (left + column, y + row);
                        let mut style = text;
                        style.reverse = true;
                        if at < end {
                            self.grid.put(at, line, " ", style, 0, end);
                            self.cursor = Some(Cursor {
                                x: at,
                                y: line,
                                shape: 6,
                            });
                        }
                    }
                }
                Paint::Control {
                    element,
                    text,
                    face,
                    ..
                } => {
                    let mut style = if face.is_empty() {
                        self.style(&["ui-button"])
                    } else {
                        self.style(&["ui-button", &face])
                    };
                    // A primary or danger button is filled with its colour.
                    if matches!(face.as_str(), "ui-button-primary" | "ui-button-danger") {
                        style.background = style.foreground;
                        style.foreground = Some(self.palette.base());
                    }
                    if focus == Some(element) {
                        style.reverse = true;
                        style.bold = true;
                    }
                    self.grid.put(x, y, &shortened(&text, w), style, 0, x + w);
                }
                Paint::Rows {
                    element,
                    label: _,
                    columns,
                } => {
                    let focused = focus == Some(element);
                    if let Some(page) = surface.pages.iter().find(|page| page.element == element) {
                        self.surface_rows(page, &columns, focused, (x, y, w, h));
                    }
                }
                Paint::Canvas(Err(why)) => {
                    let style = self.muted();
                    self.grid.put(
                        x,
                        y,
                        &shortened(&format!("[graph: {why}]"), w),
                        style,
                        0,
                        x + w,
                    );
                }
            }
        }
    }

    /// Spans written along a row, cut with an ellipsis where the room ends, or, in a
    /// box of several rows, wrapped.
    fn surface_text(
        &mut self,
        spans: &[surface::Span],
        (x, y, w, h): (usize, usize, usize, usize),
    ) {
        let faced = |painter: &Self, span: &surface::Span| {
            let face = [span.face.as_str()];
            painter.style(if span.face.is_empty() { &[] } else { &face })
        };
        if h > 1 {
            let all: String = spans.iter().map(|span| span.text.as_str()).collect();
            let style = spans
                .first()
                .map_or_else(|| self.style(&[]), |span| faced(self, span));
            for (row, line) in surface::wrapped(&all, w, width).iter().enumerate() {
                if row >= h {
                    break;
                }
                self.grid.put(x, y + row, line, style, 0, x + w);
            }
            return;
        }
        let (mut at, mut left) = (x, w);
        for span in &tight(spans) {
            let style = faced(self, span);
            let room = width(&span.text);
            let text = if room <= left {
                span.text.clone()
            } else {
                shortened(&span.text, left)
            };
            let wrote = width(&text);
            self.grid.put(at, y, &text, style, 0, x + w);
            at += wrote;
            left = left.saturating_sub(wrote);
            if room > wrote || left == 0 {
                break;
            }
        }
    }

    /// The rows of a list or tree: an indent, a mark for what has children, the icon and
    /// the text, the cursor's row in the selected face, which is also reversed so that it
    /// shows without colour.
    fn surface_rows(
        &mut self,
        page: &vyne_protocol::ModelPage,
        columns: &[String],
        focused: bool,
        (x, y, w, h): (usize, usize, usize, usize),
    ) {
        // A table's first line names its columns.
        let table = !columns.is_empty();
        let headed = surface::headed(columns);
        let (y, h) = if headed {
            (y + 1, h.saturating_sub(1))
        } else {
            (y, h)
        };
        let (rows, cursor) = surface::visible(page, h);
        let widths = surface::widths(columns, rows, w);
        if headed {
            let style = self.style(&["ui-muted"]);
            let head = surface::header(columns, page, &widths);
            self.grid
                .put(x, y - 1, &shortened(&head, w), style, 0, x + w);
        }
        for (n, row) in rows.iter().enumerate() {
            let mark = match (row.children, row.open) {
                // The chosen row of a list that has not the keys is marked, since it is not reversed.
                (false, _) if cursor == Some(n) && !focused && !table => "▸ ",
                (false, _) => "  ",
                (true, false) => "▸ ",
                (true, true) => "▾ ",
            };
            let icon = if row.icon.is_empty() {
                String::new()
            } else {
                format!("{} ", row.icon)
            };
            let cell = row.cells.first();
            let text = cell.map_or("", |cell| cell.text.as_str());
            let line = if table {
                let cells: Vec<&str> = row.cells.iter().map(|cell| cell.text.as_str()).collect();
                surface::line(&cells, &widths)
            } else {
                format!("{}{mark}{icon}{text}", "  ".repeat(row.depth as usize))
            };
            let face = cell.map_or("", |cell| cell.face.as_str());
            let mut style = if face.is_empty() {
                self.style(&["ui-text"])
            } else {
                self.style(&[face])
            };
            if cursor == Some(n) {
                style = self.style(&["ui-selected"]);
                style.reverse = focused;
                style.bold = true;
                self.grid.fill(x, y + n, w, 1, style);
            } else if table {
                // Each cell in its own face.
                let mut at = x;
                for (text, face) in surface::runs(&row.cells, &widths) {
                    let own = if face.is_empty() {
                        self.style(&["ui-text"])
                    } else {
                        self.style(&[face])
                    };
                    let room = (x + w).saturating_sub(at);
                    self.grid
                        .put(at, y + n, &shortened(&text, room), own, 0, x + w);
                    at += width(&text);
                }
                continue;
            }
            self.grid
                .put(x, y + n, &shortened(&line, w), style, 0, x + w);
            // What a narrowed list matched stands out.
            if !table && let Some(cell) = cell {
                let mut at = x + width(&line) - width(&cell.text);
                for (part, face) in &cell.spans {
                    if face == "accent" {
                        let mut stands = style;
                        stands.foreground = Some(self.palette.foreground("ui-accent"));
                        stands.bold = true;
                        self.grid.put(at, y + n, part, stands, 0, x + w);
                    }
                    at += width(part);
                }
            }
        }
        if rows.is_empty() {
            let style = self.muted();
            self.grid
                .put(x, y, &shortened("(empty)", w), style, 0, x + w);
        }
    }

    fn surface_frame(
        &mut self,
        title: &str,
        border: Border,
        face: &str,
        (x, y, w, h): (usize, usize, usize, usize),
    ) {
        if border == Border::None || w < 2 || h < 2 {
            return;
        }
        let mut style = self.ui_border();
        if !face.is_empty() {
            style.foreground = Some(self.palette.foreground(face));
        }
        // A rounded frame is a card, as the window draws it: its inside is filled.
        if border == Border::Rounded {
            let mut card = style;
            card.background = Some(self.palette.background("ui-card"));
            self.grid.fill(x, y, w, h, card);
            style = card;
        }
        let [tl, tr, bl, br] = match border {
            Border::Rounded => ["╭", "╮", "╰", "╯"],
            _ => ["┌", "┐", "└", "┘"],
        };
        let (right, bottom) = (x + w - 1, y + h - 1);
        let across = "─".repeat(w - 2);
        self.grid
            .put(x, y, &format!("{tl}{across}{tr}"), style, 0, x + w);
        self.grid
            .put(x, bottom, &format!("{bl}{across}{br}"), style, 0, x + w);
        for row in y + 1..bottom {
            self.grid.put(x, row, "│", style, 0, x + 1);
            self.grid.put(right, row, "│", style, 0, right + 1);
        }
        if !title.is_empty() && w > 6 {
            let title = shortened(title, w - 6);
            // A title is read, so it is in the title's colour, not the border's.
            let mut named = style;
            named.foreground = Some(self.palette.foreground("ui-title"));
            self.grid
                .put(x + 2, y, &format!(" {title} "), named, 0, right);
        }
    }

    fn blanks(&self, row: &layout::Row, start: usize, piece: &str) -> String {
        piece
            .char_indices()
            .map(|(offset, c)| {
                match row
                    .blanks
                    .binary_search_by_key(&(start + offset), |&(at, _)| at)
                {
                    Ok(found) if row.blanks[found].1 => '→',
                    Ok(_) => '·',
                    Err(_) => c,
                }
            })
            .collect()
    }

    /// The signs, line numbers and marks of changes before a row's text.
    #[allow(clippy::too_many_arguments)]
    fn gutter(
        &mut self,
        text: &TextArea<'_>,
        row: &layout::Row,
        x: usize,
        y: usize,
        metrics: &Metrics,
        gutter: usize,
        washed: bool,
    ) {
        if gutter == 0 {
            return;
        }
        let limit = x + gutter;
        let back = washed
            .then(|| self.palette.own_background("current-line"))
            .flatten();
        let with_back = |style: Style| Style {
            background: back.or(style.background),
            ..style
        };
        if let Some(sign) = text.sign(row) {
            let style = with_back(self.style(&[&sign.face]));
            self.grid.put(
                x,
                y,
                &one_line(&sign.text),
                style,
                0,
                x + text.marks.max(1).min(gutter),
            );
            if sign.face == layout::FOLD_MARKER {
                let place = self.rect(x, y, text.marks.max(1).min(gutter), 1);
                self.hits.hits.push((
                    place,
                    Action::Fold {
                        window: text.window.id,
                        line: row.number,
                    },
                ));
            }
        }
        let number = text.number(row);
        if !number.is_empty() {
            let face = if row.current && !row.continues {
                "text"
            } else {
                "subtle"
            };
            let foreground = self.palette.foreground(face);
            let style = with_back(self.colours(foreground, None));
            self.grid.put(x + text.marks, y, &number, style, 0, limit);
        }
        let numbered = metrics.line_numbers != vyne_client::look::LineNumbers::Off;
        if let Some(change) = text.change(row).filter(|_| numbered) {
            {
                let mark = match change.kind.as_str() {
                    "removed" => "▔",
                    "removed-after" => "▁",
                    _ => "▎",
                };
                let style = with_back(self.colours(self.palette.foreground(&change.face), None));
                self.grid
                    .put(x + text.marks + text.digits, y, mark, style, 0, limit);
            }
        }
    }

    /// Records where a row's lenses, headings and places are, which a click runs.
    fn places(
        &mut self,
        row: &layout::Row,
        text_x: usize,
        y: usize,
        shift: usize,
        across: usize,
        window: u64,
    ) {
        let marks = row.marks.iter();
        let marks = marks.filter(|mark| [LENS, HEADING, PLACE].contains(&mark.face.as_str()));
        for range in marks.map(|mark| &mark.range).chain(&row.clicks) {
            let at = |byte: usize| width(&row.text[..byte.min(row.text.len())]);
            let (from, to) = (at(range.start), at(range.end));
            let (from, to) = (
                from.saturating_sub(shift),
                to.saturating_sub(shift).min(across),
            );
            if to > from {
                let place = self.rect(text_x + from, y, to - from, 1);
                self.hits.hits.push((
                    place,
                    Action::Lens {
                        window,
                        line: row.number,
                    },
                ));
            }
        }
    }

    /// The rows over a window's text, beside the cursor at (`x`, `y`), or the surface
    /// that takes their place.
    fn popup(&mut self, popup: &Popup, x: usize, y: usize, room: Rect) {
        if let Some(id) = popup.surface {
            // A surface in a box of a fixed size, below the cursor or above it where
            // there is no room below. It takes no keys.
            let Some(surface) = self.surfaces.get(&id) else {
                return;
            };
            let across = SURFACE_POPUP.0.min(room.width.saturating_sub(1)).max(6);
            // The box's border takes a column at each side and a row above and below.
            let wanted = surface::used_rows(
                &surface.root,
                across as u32 - 2,
                SURFACE_POPUP.1 as u32,
                width,
            ) as usize
                + 2;
            let below = (room.y + room.height).saturating_sub(y + 1);
            // The side asked for where it fits, else the one that does, else the larger.
            let fits_above = y - room.y >= wanted;
            let above = (popup.above && fits_above)
                || (below < wanted && (fits_above || y - room.y > below));
            let high = wanted.min(if above { y - room.y } else { below });
            if high < 3 {
                return;
            }
            let left = x
                .saturating_sub(popup.back as usize)
                .min((room.x + room.width).saturating_sub(across))
                .max(room.x);
            let top = if above { y - high } else { y + 1 };
            self.hits
                .hits
                .push((self.rect(left, top, across, high), Action::Nothing));
            let plain = self.style(&[]);
            self.grid.fill(left, top, across, high, plain);
            self.surface_frame("", Border::Rounded, "", (left, top, across, high));
            let inside = self.rect(left + 1, top + 1, across - 2, high - 2);
            self.surface(surface, inside, false);
            return;
        }
        if popup.rows.is_empty() {
            return;
        }
        let icons = popup
            .rows
            .iter()
            .map(|row| width(&row.icon))
            .max()
            .unwrap_or(0);
        let wide = |row: &vyne_protocol::PopupRow| {
            let detail = if row.detail.is_empty() {
                0
            } else {
                2 + width(&row.detail)
            };
            width(&one_line(&row.text)) + detail
        };
        let most = popup.rows.iter().map(wide).max().unwrap_or(0);
        let across = (icons + usize::from(icons > 0) + most + 2)
            .min(room.width.saturating_sub(1))
            .max(4);
        let high = popup.rows.len().min(10);
        let left = x
            .saturating_sub(popup.back as usize)
            .min((room.x + room.width).saturating_sub(across))
            .max(room.x);
        let room_below = (room.y + room.height).saturating_sub(y + 1);
        let above = popup.above && y >= room.y + high || room_below < high && y >= room.y + high;
        let top = if above { y - high } else { y + 1 };
        let high = high.min(if above { y - room.y } else { room_below });
        let back = self.raised();
        let plain = self.colours(self.palette.text(), back);
        let selected = Some(self.palette.either_background("menu-selected", "selection"));
        let first = popup
            .selected
            .map_or(0, |at| (at as usize + 1).saturating_sub(high));
        for (line, row) in popup.rows.iter().skip(first).take(high).enumerate() {
            let chosen = popup.selected == Some((first + line) as u64);
            let row_style = Style {
                background: if chosen { selected } else { back },
                ..plain
            };
            let y = top + line;
            self.grid.fill(left, y, across, 1, row_style);
            let mut at = left + 1;
            if icons > 0 {
                let icon = Style {
                    foreground: Some(self.palette.foreground(&row.icon_face)),
                    ..row_style
                };
                self.grid.put(at, y, &row.icon, icon, 0, left + across);
                at += icons + 1;
            }
            let text = one_line(&row.text);
            let style = if row.quiet {
                Style {
                    foreground: Some(self.palette.foreground("muted")),
                    ..row_style
                }
            } else {
                row_style
            };
            let end = self.grid.put(at, y, &text, style, 0, left + across);
            if let Some((from, to)) = row.mark {
                let (from, to) = (from as usize, (to as usize).min(text.len()));
                if from < to && text.is_char_boundary(from) && text.is_char_boundary(to) {
                    let start = at + width(&text[..from]);
                    let accent = self.palette.foreground("accent");
                    let marked = |style: Style| Style {
                        foreground: Some(accent),
                        bold: true,
                        ..style
                    };
                    self.grid.paint(start, y, width(&text[from..to]), marked);
                }
            }
            if !row.detail.is_empty() {
                let detail = Style {
                    foreground: Some(self.palette.foreground("muted")),
                    ..row_style
                };
                self.grid
                    .put(end + 2, y, &one_line(&row.detail), detail, 0, left + across);
            }
        }
        self.hits
            .hits
            .push((self.rect(left, top, across, high), Action::Nothing));
    }

    /// The message area's words, or what is typed to a prompt in place of them.
    fn messages(&mut self, words: &[Words], y: usize) {
        let mut x = 1;
        for said in words {
            let style = self.style(&[said.face]);
            let style = Style {
                foreground: style.foreground.or(Some(self.palette.text())),
                ..style
            };
            x = self
                .grid
                .put(x, y, &one_line(&said.text), style, 0, self.width)
                + 2;
        }
    }

    /// A panel across the screen that ends above the message area's row, as high as
    /// it can be of `rows` with `above` to spare: the rectangle for its rows, below
    /// a rule drawn with `title`.
    fn panel(&mut self, title: &str, rows: usize, message: usize, above: usize) -> Rect {
        let high = rows.min(above.saturating_sub(1));
        let top = message - high - 1;
        let back = self.raised();
        let style = self.colours(self.palette.text(), back);
        self.grid.fill(0, top, self.width, high + 1, style);
        let rule = Style {
            foreground: Some(self.palette.foreground("border")),
            ..style
        };
        self.grid
            .put(0, top, &"─".repeat(self.width), rule, 0, self.width);
        if !title.is_empty() {
            let heading = Style {
                foreground: Some(self.palette.foreground("accent")),
                bold: true,
                ..style
            };
            self.grid.put(
                1,
                top,
                &format!(" {} ", one_line(title)),
                heading,
                0,
                self.width,
            );
        }
        let panel = self.rect(0, top + 1, self.width, high);
        self.hits
            .hits
            .push((self.rect(0, top, self.width, high + 1), Action::Nothing));
        panel
    }

    /// A menu as a card: a rounded box, right of the screen and above the message area, with
    /// its title in the top edge, its chosen row highlighted and destructive entries in the
    /// error colour with their note.
    fn menu(&mut self, menu: &Menu, message: usize, above: usize) {
        type Line<'a> = (
            Option<&'a str>,
            Option<(usize, &'a vyne_protocol::MenuEntry)>,
        );
        let mut lines: Vec<Line> = Vec::new();
        let mut group = "";
        for (n, entry) in menu.entries.iter().enumerate() {
            if entry.group != group {
                group = &entry.group;
                if !group.is_empty() {
                    lines.push((Some(group), None));
                }
            }
            lines.push((None, Some((n, entry))));
        }
        let keys = menu
            .entries
            .iter()
            .map(|entry| width(&entry.keys))
            .max()
            .unwrap_or(0);
        let wide = |entry: &vyne_protocol::MenuEntry| {
            let said = |text: &str| if text.is_empty() { 0 } else { width(text) + 2 };
            keys + 2 + width(&entry.description) + said(&entry.value) + said(&entry.danger)
        };
        let inside = menu.entries.iter().map(wide).max().unwrap_or(0);
        let inside = inside.max(width(&menu.title) + 2) + 2;
        let across = (inside + 2).min(self.width);
        let high = (lines.len() + 2).min(above.max(3));
        // More lines than rows: those about the chosen one, and how many are out of view.
        let room = high - 2;
        let at = lines
            .iter()
            .position(|(_, entry)| entry.is_some_and(|(n, _)| n as u64 == menu.selected))
            .unwrap_or(0);
        let first = vyne_client::menu::first_line(lines.len(), room, at);
        let after = lines.len() - first - room;
        let (left, top) = (self.width - across, message.saturating_sub(high));
        let back = self.raised();
        let plain = self.colours(self.palette.text(), back);
        self.grid.fill(left, top, across, high, plain);
        let edge = Style {
            foreground: Some(self.palette.foreground("border")),
            ..plain
        };
        let bar = "─".repeat(across.saturating_sub(2));
        let put_edge = |this: &mut Self, y: usize, one: &str, two: &str| {
            let line = format!("{one}{bar}{two}");
            this.grid.put(left, y, &line, edge, 0, this.width);
        };
        put_edge(self, top, "╭", "╮");
        put_edge(self, top + high - 1, "╰", "╯");
        for y in top + 1..top + high - 1 {
            self.grid.put(left, y, "│", edge, 0, self.width);
            self.grid
                .put(left + across - 1, y, "│", edge, 0, self.width);
        }
        let heading = Style {
            foreground: Some(self.palette.foreground("accent")),
            bold: true,
            ..plain
        };
        let title = format!(" {} ", one_line(&menu.title));
        self.grid.put(left + 2, top, &title, heading, 0, self.width);
        if let Some(more) = vyne_client::menu::out_of_view(first, after) {
            let more = format!(" {more} ");
            self.grid
                .put(left + 2, top + high - 1, &more, edge, 0, self.width);
        }
        let key = self.palette.either_foreground("key", "number");
        let chosen = self.palette.either_background("menu-selected", "selection");
        for (line, (heading, entry)) in lines.iter().skip(first).take(room).enumerate() {
            let y = top + 1 + line;
            let x = left + 2;
            if let Some(heading) = heading {
                let style = Style {
                    foreground: Some(self.palette.foreground("keyword")),
                    bold: true,
                    ..plain
                };
                self.grid
                    .put(x, y, &one_line(heading), style, 0, self.width);
            }
            let Some((n, entry)) = entry else { continue };
            let row = if *n as u64 == menu.selected {
                self.grid.fill(
                    left + 1,
                    y,
                    across - 2,
                    1,
                    Style {
                        background: Some(chosen),
                        ..plain
                    },
                );
                Style {
                    background: Some(chosen),
                    ..plain
                }
            } else {
                plain
            };
            let off = entry.off.then(|| self.palette.foreground("muted"));
            let key_style = Style {
                foreground: Some(off.unwrap_or(key)),
                ..row
            };
            self.grid
                .put(x, y, &one_line(&entry.keys), key_style, 0, self.width);
            let danger = !entry.danger.is_empty();
            let description = Style {
                bold: entry.active,
                foreground: danger
                    .then(|| self.palette.foreground("error"))
                    .or(off)
                    .or(row.foreground),
                ..row
            };
            let mut end = self.grid.put(
                x + keys + 2,
                y,
                &one_line(&entry.description),
                description,
                0,
                self.width,
            );
            let muted = Style {
                foreground: Some(self.palette.foreground("muted")),
                ..row
            };
            for said in [&entry.value, &entry.danger] {
                if !said.is_empty() {
                    end = self
                        .grid
                        .put(end + 2, y, &one_line(said), muted, 0, self.width);
                }
            }
        }
        self.hits
            .hits
            .push((self.rect(left, top, across, high), Action::Nothing));
    }

    fn hints(&mut self, hints: &vyne_client::menu::Grid<'_>, message: usize, above: usize) {
        let high = hints
            .columns
            .iter()
            .map(|column| column.len())
            .max()
            .unwrap_or(0);
        let panel = self.panel("", high, message, above);
        if hints.hidden > 0 {
            let more = format!(" … {} more ", hints.hidden);
            let at = self.width.saturating_sub(width(&more) + 1);
            let style = Style {
                background: self.raised(),
                ..self.muted()
            };
            self.grid
                .put(at, panel.y.saturating_sub(1), &more, style, 0, self.width);
        }
        let back = self.raised();
        let plain = self.colours(self.palette.text(), back);
        let wide = hints.wide;
        let cap = Style {
            foreground: Some(self.palette.either_foreground("key", "number")),
            background: Some(self.palette.either_background("key", "selection")),
            ..plain
        };
        for (index, column) in hints.columns.iter().enumerate() {
            for (line, hint) in column.iter().take(panel.height).enumerate() {
                let (x, y) = (1 + index * wide, panel.y + line);
                let key = format!(" {:^keys$} ", one_line(&hint.key), keys = hints.keys);
                self.grid.put(x, y, &key, cap, 0, self.width);
                let colour = if vyne_client::menu::prefix(hint) {
                    self.palette.foreground("keyword")
                } else {
                    self.palette.text()
                };
                let style = Style {
                    foreground: Some(colour),
                    ..plain
                };
                let label = one_line(&vyne_client::menu::label(hint));
                // A label stops where its column does.
                let room = (x + wide).saturating_sub(3).min(self.width);
                self.grid.put(x + hints.keys + 3, y, &label, style, 0, room);
            }
        }
    }

    fn prompt(&mut self, prompt: &PromptPanel<'_>, said: &[Words], message: usize, above: usize) {
        let list = prompt.preview.as_ref().map_or(self.width, |preview| {
            (self.width as f32 * preview.list) as usize
        });
        let headings = prompt
            .candidates
            .iter()
            .filter(|row| row.heading.is_some())
            .count();
        let mut rows = prompt.candidates.len() + headings;
        if let Some(preview) = &prompt.preview {
            rows = rows.max(preview.rows);
        }
        if rows > 0 {
            self.candidates(prompt, rows, list, message, above);
        }
        // What is typed goes on the message area's row.
        let count = format!("{} ", prompt.count);
        let muted = self.muted();
        let mut x = self.grid.put(1, message, &count, muted, 0, self.width);
        let accent = self.palette.either_foreground("prompt", "accent");
        let label = Style {
            bold: true,
            ..self.colours(accent, None)
        };
        x = self
            .grid
            .put(x, message, &prompt.label, label, 0, self.width);
        let plain = self.colours(self.palette.text(), None);
        let plain = Style {
            foreground: self.base.map(|_| self.palette.text()),
            ..plain
        };
        let input = &prompt.input;
        let end = self.grid.put(x, message, &input.text, plain, 0, self.width);
        if input.composing.start < input.composing.end && input.composing.end <= input.text.len() {
            let before = width(&input.text[..input.composing.start]);
            let wide = width(&input.text[input.composing.clone()]);
            self.grid.paint(x + before, message, wide, |style| Style {
                underline: true,
                ..style
            });
        }
        // The row is the prompt's: what there is to say, such as that nothing
        // matches, follows the input.
        let mut end = end + 2;
        for said in said {
            let text = format!("[{}]", one_line(&said.text));
            end = self.grid.put(end, message, &text, muted, 0, self.width) + 1;
        }
        let at = input.cursor.start.min(input.text.len());
        let column = x + width(&input.text[..at]);
        self.cursor = Some(Cursor {
            x: column.min(self.width.saturating_sub(1)),
            y: message,
            shape: 6,
        });
    }

    fn candidates(
        &mut self,
        prompt: &PromptPanel<'_>,
        rows: usize,
        list: usize,
        message: usize,
        above: usize,
    ) {
        let panel = self.panel("", rows, message, above);
        let back = self.raised();
        let plain = self.colours(self.palette.text(), back);
        let selected = Some(self.palette.either_background("menu-selected", "selection"));
        let accent = self.palette.foreground("accent");
        let mut y = panel.y;
        let last = panel.y + panel.height;
        for row in &prompt.candidates {
            if let Some(heading) = &row.heading {
                if y >= last {
                    break;
                }
                let style = Style {
                    foreground: Some(self.palette.foreground("keyword")),
                    bold: true,
                    ..plain
                };
                self.grid.put(1, y, &one_line(heading), style, 0, list);
                y += 1;
            }
            if y >= last {
                break;
            }
            let line = Style {
                background: if row.chosen { selected } else { back },
                ..plain
            };
            self.grid.fill(0, y, list, 1, line);
            let mark = if row.chosen { "▸" } else { " " };
            self.grid.put(
                0,
                y,
                mark,
                Style {
                    foreground: Some(accent),
                    ..line
                },
                0,
                list,
            );
            let icon = Icon::of(&row.candidate.kind, &row.candidate.text);
            let kind = Style {
                foreground: Some(self.palette.row_look([icon.face()], row.chosen).foreground),
                ..line
            };
            self.grid.put(2, y, icon.glyph(), kind, 0, list);
            let mut end = self.grid.put(NAME, y, &row.name, line, 0, list);
            for run in row.runs() {
                if run.faces.is_empty() {
                    continue;
                }
                let mut style = self.look(self.palette.row_look(run.faces, row.chosen));
                style.background = line.background;
                style.bold |= run.found;
                let at = NAME + width(&row.name[..run.range.start]);
                let across = width(&row.name[run.range]).min(list.saturating_sub(at));
                self.grid.paint(at, y, across, |_| style);
            }
            let note = &row.candidate.note;
            if row.noted && !note.is_empty() {
                let muted = Style {
                    foreground: Some(self.palette.foreground("muted")),
                    ..line
                };
                end = end.max(NAME + prompt.name_columns);
                let note = one_line(note);
                // The keys are at the right: the note ends before them.
                let keys = &row.candidate.key;
                let limit = match keys.is_empty() {
                    true => list,
                    false => list.saturating_sub(width(keys) + 2),
                };
                let said = shortened(&note, limit.saturating_sub(end + 1));
                self.grid.put(end + 1, y, &said, muted, 0, limit);
                if let Some((length, face)) = row.marked {
                    let across = width(&note[..length]).min(list.saturating_sub(end + 1));
                    let mark = Style {
                        foreground: Some(self.palette.row_look([face], row.chosen).foreground),
                        ..muted
                    };
                    self.grid.paint(end + 1, y, across, |_| mark);
                }
            }
            let key = &row.candidate.key;
            if !key.is_empty() {
                let style = Style {
                    foreground: Some(self.palette.either_foreground("key", "number")),
                    ..line
                };
                let at = list.saturating_sub(width(key) + 1);
                self.grid
                    .put(at.max(end + 2), y, &one_line(key), style, 0, list);
            }
            let (number, text) = (row.number, row.candidate.text.clone());
            self.hits
                .hits
                .push((self.rect(0, y, list, 1), Action::Choose { number, text }));
            y += 1;
        }
        let Some(preview) = &prompt.preview else {
            return;
        };
        let border = Style {
            foreground: Some(self.palette.foreground("border")),
            ..plain
        };
        for line in panel.y..last {
            self.grid.put(list, line, "│", border, 0, list + 1);
        }
        let (x, mut y) = (list + 2, panel.y);
        let mut column = 0;
        let segments = preview.segments();
        let slices: Vec<(&str, Vec<&str>)> = if segments.is_empty() {
            vec![(preview.text, Vec::new())]
        } else {
            let mut at = 0;
            segments
                .iter()
                .map(|segment| {
                    let piece = &preview.text[at..at + segment.len];
                    at += segment.len;
                    (piece, segment.faces.clone())
                })
                .collect()
        };
        for (piece, faces) in slices {
            let style = Style {
                background: back,
                ..self.style(&faces)
            };
            for (index, part) in piece.split('\n').enumerate() {
                if index > 0 {
                    y += 1;
                    column = 0;
                }
                if y >= last {
                    return;
                }
                let at = self.grid.put(x + column, y, part, style, 0, self.width);
                column = at - x;
            }
        }
    }
}

/// The renderer: it draws each frame to a terminal by writing only what changed.
pub struct Screen<W: Write> {
    out: W,
    depth: Depth,
    options: Options,
    shared: Arc<Shared>,
    /// The channel of the client's loop, which this reports what only drawing knows:
    /// how many columns each window has.
    events: Sender<Event>,
    shown: Option<Grid>,
    cursor: Option<Cursor>,
    told: BTreeMap<u64, (u32, u32)>,
    told_width: u32,
    bar: bool,
    lines: usize,
    status: bool,
    /// The pictures put on the screen now, so that they are sent again only when they
    /// change.
    images: Vec<Image>,
}

impl<W: Write> Screen<W> {
    pub fn new(
        out: W,
        depth: Depth,
        options: Options,
        shared: Arc<Shared>,
        events: Sender<Event>,
    ) -> Self {
        Self {
            out,
            depth,
            options,
            shared,
            events,
            shown: None,
            cursor: None,
            told: BTreeMap::new(),
            told_width: 0,
            bar: false,
            lines: 1,
            status: true,
            images: Vec::new(),
        }
    }

    /// What was last drawn.
    pub fn shown(&self) -> Option<&Grid> {
        self.shown.as_ref()
    }
}

/// The column a candidate's name begins in, past the marks of the one chosen and of
/// its kind.
const NAME: usize = 4;

impl<W: Write> Renderer for Screen<W> {
    type Drawn = ();

    fn space(&self) -> Space {
        let (columns, rows) = self.shared.size();
        Space {
            columns: columns as f32,
            inside: columns.saturating_sub(2) as f32,
            icon: NAME as f32,
            hint_rows: rows * 2 / 5,
        }
    }

    fn rows(&self) -> u32 {
        self.shared.rows()
    }

    /// Writes to the terminal's clipboard with OSC 52, which also reaches the user's
    /// own over SSH. It is never read: reading is often disabled and would hand the
    /// clipboard to whatever asks.
    fn clipboard(&mut self, asked: Vec<Clipboard>) -> Vec<Event> {
        let mut answers = Vec::new();
        for ask in asked {
            match ask {
                Clipboard::Write(text) => {
                    let osc = format!("\x1b]52;c;{}\x07", crate::base64(text.as_bytes()));
                    let _ = self
                        .out
                        .write_all(osc.as_bytes())
                        .and_then(|()| self.out.flush());
                }
                Clipboard::Read(id) => answers.push(Event::Clipboard { id, text: None }),
            }
        }
        answers
    }

    fn draw(&mut self, frontend: &Frontend, frame: Frame<'_>) {
        let size = self.shared.size();
        let painted = paint(frontend, &frame, size, &self.options);
        self.shared.set_hits(painted.hits);
        // Said to the loop, which sends it on, once; the bar takes a row of text.
        if (painted.bar, painted.lines, painted.status) != (self.bar, self.lines, self.status) {
            (self.bar, self.lines, self.status) = (painted.bar, painted.lines, painted.status);
            self.shared.set_bar(painted.bar);
            self.shared.set_lines(painted.lines);
            self.shared.set_status(painted.status);
            let _ = self.events.send(Event::Resize(self.shared.rows()));
        }
        for (window, columns, margin) in painted.measures {
            if self.told.insert(window, (columns, margin)) != Some((columns, margin)) {
                let _ = self.events.send(Event::Columns(window, columns, margin));
            }
        }
        if size.0 as u32 != self.told_width {
            self.told_width = size.0 as u32;
            let _ = self.events.send(Event::Width(self.told_width));
        }
        let resized = self
            .shown
            .as_ref()
            .is_some_and(|shown| (shown.width(), shown.height()) != size);
        let mut bytes = String::new();
        // Pictures are put over what the cells hold, so a change in them, or a screen
        // cleared, takes them off and puts them again.
        let pictures = resized || painted.images != self.images;
        if pictures && !self.images.is_empty() {
            bytes.push_str(canvas::kitty_clear());
        }
        if resized {
            // What the terminal does with what was there is its own.
            bytes.push_str("\x1b[2J");
        }
        bytes.push_str(&painted.grid.changes(
            self.shown.as_ref(),
            self.depth,
            painted.cursor,
            self.cursor,
        ));
        if pictures {
            for (number, image) in painted.images.iter().enumerate() {
                bytes.push_str(&canvas::kitty_place(image, number as u32 + 1));
            }
            self.images = painted.images;
        }
        if !bytes.is_empty() {
            // A terminal that has gone is found by the input thread.
            let _ = self
                .out
                .write_all(bytes.as_bytes())
                .and_then(|()| self.out.flush());
        }
        self.shown = Some(painted.grid);
        self.cursor = painted.cursor;
    }
}
