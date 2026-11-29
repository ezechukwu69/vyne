//! The GPUI renderer: the title bar, the text's place, the status line, a prompt with
//! its candidates, a menu, what can follow a prefix, and the message area.
//!
//! The plan has Scheme lay these out (M18, M24, and section 1.9). Until the server
//! describes them, what goes where is `vyne-client`'s, and their colours and sizes
//! come from the theme and settings.

use std::ops::Range;

use gpui::{
    AnyElement, Div, Entity, Font, MouseButton, MouseDownEvent, Pixels, SharedString, StyledText,
    div, prelude::*, px, relative, rgb, rgba, svg,
};
use vyne_client::icons::Icon;
use vyne_client::look::{Metrics, Palette};
use vyne_client::menu::Grid;
use vyne_client::status::Words;
use vyne_client::{
    CandidateRow, Event, Float, Frame, Frontend, Input, Pane, Panes, Preview, PromptPanel,
    Renderer, Space, StatusLine, layout, status,
};
use vyne_protocol::Menu;

use super::{Editor, TITLE, TextArea, one_line, text_run};

/// Which edges of the room for text some windows reach.
#[derive(Clone, Copy)]
struct Edges {
    /// Whether they start beneath the title bar, which text is set off from.
    top: bool,
    /// Whether the status line at their bottom is the bottom of that room.
    bottom: bool,
}

/// The part of the width a floating window takes.
const FLOAT_WIDTH: f32 = 0.8;

/// How wide a scrollbar's mark is.
const SCROLLBAR: f32 = 4.;

const TOP_AND_BOTTOM: Edges = Edges {
    top: true,
    bottom: true,
};

/// Room left of the title for the window's buttons, and as much right of it.
const BUTTONS: f32 = 78.;

/// What panels are drawn with.
#[derive(Clone, Copy)]
pub(super) struct Drawing<'a> {
    pub palette: Palette<'a>,
    pub metrics: &'a Metrics,
    pub font: &'a Font,
    /// The width of one column of the interface font.
    pub cell: Pixels,
    /// The window's size.
    pub width: Pixels,
    pub height: Pixels,
}

/// How many lines of text a window of a height has room for.
pub(super) fn rows_that_fit(metrics: &Metrics, height: Pixels) -> u32 {
    let below = metrics.status_line + metrics.message_area + metrics.border;
    let title = if metrics.title_bar { TITLE } else { 0. };
    let around = title + metrics.padding + below;
    let room = height.as_f32() - around;
    (room / metrics.line_height).floor().max(1.) as u32
}

/// The window as a renderer of the client's frames.
pub(super) struct Painter<'a> {
    pub drawing: Drawing<'a>,
    /// Whose text the text area draws, and whose input it takes.
    pub editor: Entity<Editor>,
    /// The fonts asked for that are not installed.
    pub missing: Vec<String>,
    /// The themes asked for that there are none of.
    pub themes: Vec<String>,
}

impl Renderer for Painter<'_> {
    /// GPUI draws the window itself, from a description of it.
    type Drawn = Div;

    fn space(&self) -> Space {
        let Drawing {
            metrics,
            cell,
            width,
            height,
            ..
        } = self.drawing;
        let side = px(self.drawing.icon());
        Space {
            columns: width / cell,
            inside: (width - px(4. * metrics.spacing)) / cell,
            // The icon and the space after it, and the row's margins.
            icon: (side + px(4. * metrics.spacing)) / cell,
            hint_rows: (height.as_f32() * 0.4 / metrics.menu_row) as usize,
        }
    }

    fn rows(&self) -> u32 {
        rows_that_fit(self.drawing.metrics, self.drawing.height)
    }

    fn notices(&self) -> Vec<Words> {
        let fonts = self.missing.iter();
        let fonts = fonts.map(|family| format!("No font named “{family}”"));
        let themes = self.themes.iter();
        let themes = themes.map(|name| format!("No theme named “{name}”"));
        let words = fonts.chain(themes).map(|text| Words {
            text,
            face: "warning",
        });
        words.collect()
    }

    fn draw(&mut self, _: &Frontend, frame: Frame<'_>) -> Div {
        let drawing = self.drawing;
        let Drawing {
            palette,
            metrics,
            font,
            ..
        } = drawing;
        let floating = frame.float.as_ref();
        let floating = floating.filter(|float| float.pane.text.window.focused);
        let name = floating.map(|float| float.pane.status.name).or_else(|| {
            let panes = frame.panes.as_ref();
            panes.map(|panes| panes.focused().status.name)
        });
        let alpha = (metrics.opacity * 255.).round() as u32;
        let prompt = frame
            .prompt
            .map(|prompt| drawing.prompt(prompt, &self.editor));
        let (above, below) = match metrics.prompt_on_top {
            true => (prompt, None),
            false => (None, prompt),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgba(palette.base() << 8 | alpha))
            .text_color(rgb(palette.text()))
            .font(font.clone())
            .text_size(px(metrics.interface_size))
            .line_height(px((metrics.interface_size * 1.4).round()))
            .children(metrics.title_bar.then(|| drawing.title_bar(name)))
            .children(above)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .relative()
                    .children(frame.panes.map(|panes| self.panes(panes, TOP_AND_BOTTOM)))
                    .children(frame.float.map(|float| self.float(float))),
            )
            .children(below)
            .children(frame.menu.map(|menu| drawing.menu(menu)))
            .children(frame.hints.map(|hints| drawing.hints(hints)))
            .children(frame.messages.map(|words| drawing.message_area(words)))
    }
}

impl Painter<'_> {
    /// Windows as they are laid out, filling what holds them.
    fn panes(&self, panes: Panes<'_>, edges: Edges) -> AnyElement {
        let metrics = self.drawing.metrics;
        match panes {
            Panes::Window(pane) => self.pane(*pane, edges),
            Panes::Split {
                right: true,
                share,
                first,
                second,
            } => {
                let half = || div().flex_1().min_w(px(0.)).flex().flex_col();
                let border = rgb(self.drawing.palette.foreground("border"));
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .child(half().child(self.panes(*first, edges)))
                    .child(
                        half()
                            // Equal halves share what there is; another share is
                            // that part of the width.
                            .when(share != 50, |second| {
                                second.flex_none().w(relative(f32::from(share) / 100.))
                            })
                            .border_l(px(metrics.border))
                            .border_color(border)
                            .child(self.panes(*second, edges)),
                    )
                    .into_any_element()
            }
            Panes::Split {
                right: false,
                first,
                second,
                ..
            } => {
                // As high as its lines, of which the status lines between windows are
                // one each, as the server counts them.
                let top = if edges.top { metrics.padding } else { 0. };
                let high = top + (first.rows() + 1) as f32 * metrics.line_height;
                let above = Edges {
                    bottom: false,
                    ..edges
                };
                let below = Edges {
                    top: false,
                    ..edges
                };
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .h(px(high))
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(self.panes(*first, above)),
                    )
                    .child(self.panes(*second, below))
                    .into_any_element()
            }
        }
    }

    /// A window over the others, in the middle of their room and as high as its
    /// lines.
    fn float(&self, float: Float<'_>) -> Div {
        let metrics = self.drawing.metrics;
        let palette = self.drawing.palette;
        let lines = (float.pane.text.window.rows + 1) as f32;
        // What is inside has square corners, which this keeps within the round ones.
        let inset = (metrics.popup_radius * (1. - std::f32::consts::FRAC_1_SQRT_2)).ceil();
        let text = metrics.padding + lines * metrics.line_height;
        let high = text + 2. * (metrics.border + inset);
        let inside = Edges {
            top: true,
            bottom: false,
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    // What is under it is not clicked or scrolled through it.
                    .occlude()
                    .w(relative(FLOAT_WIDTH))
                    .h(px(high))
                    .max_h(relative(1.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .bg(rgb(palette.base()))
                    .border(px(metrics.border.max(1.)))
                    .border_color(rgb(palette.foreground("accent")))
                    .rounded(px(metrics.popup_radius))
                    .p(px(inset))
                    .shadow_lg()
                    .child(self.pane(*float.pane, inside)),
            )
    }

    /// One window: its text, then its status line. A click in it gives it the focus.
    fn pane(&self, pane: Pane<'_>, edges: Edges) -> AnyElement {
        let metrics = self.drawing.metrics;
        let id = pane.text.window.id;
        let high = if edges.bottom {
            metrics.status_line
        } else {
            metrics.line_height
        };
        let window = pane.text.window;
        let mark = status::scrollbar(window.first_line, window.rows, window.line_count);
        let mark = mark.filter(|_| metrics.scrollbar).map(|(start, long)| {
            div()
                .absolute()
                .right_0()
                .top(relative(start))
                .h(relative(long))
                .w(px(SCROLLBAR))
                .bg(rgb(self.drawing.palette.foreground("subtle")))
        });
        let (clicked, scrolled) = (self.editor.clone(), self.editor.clone());
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                clicked.update(cx, |editor, cx| {
                    editor.happened(Event::Focus(id), cx);
                });
            })
            .on_scroll(move |event, window, cx| {
                scrolled.update(cx, |editor, cx| {
                    editor.scroll(Some(id), event, window, cx);
                });
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .relative()
                    .when(edges.top, |text| text.pt(px(metrics.padding)))
                    // It asks the client for the text itself, once it knows its size.
                    .child(TextArea(self.editor.clone(), id))
                    .children(mark),
            )
            .child(self.drawing.status_line(pane.status, high))
            .into_any_element()
    }
}

impl Drawing<'_> {
    /// A row of a list.
    fn row(&self) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(self.metrics.menu_row))
            .px(px(2. * self.metrics.spacing))
            .whitespace_nowrap()
            .overflow_hidden()
    }

    /// A panel above the bottom of the window.
    fn panel(&self) -> gpui::Div {
        let palette = self.palette;
        div()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(palette.either_background("menu", "raised")))
            .border_t(px(self.metrics.border))
            .border_color(rgb(palette.foreground("border")))
    }

    /// Text with some stretches of it in the accent face.
    fn marked(&self, text: SharedString, found: &[Range<usize>]) -> StyledText {
        let mut cuts = vec![0, text.len()];
        cuts.extend(found.iter().flat_map(|range| [range.start, range.end]));
        cuts.sort_unstable();
        cuts.dedup();
        let runs = cuts
            .windows(2)
            .map(|pair| {
                let here = found.iter().any(|range| range.contains(&pair[0]));
                let mut look = self.palette.look(here.then_some("accent"));
                look.bold |= here;
                text_run(pair[1] - pair[0], self.font, look)
            })
            .collect();
        StyledText::new(text).with_runs(runs)
    }

    /// The input of a prompt, with what is being composed in it, and its cursor.
    fn input(&self, input: Input) -> StyledText {
        let Input {
            text,
            cursor,
            composing,
        } = input;
        let mut cuts = vec![0, composing.start, composing.end, cursor.end, text.len()];
        cuts.sort_unstable();
        cuts.dedup();
        let runs = cuts
            .windows(2)
            .map(|pair| {
                let on_cursor = cursor.contains(&pair[0]);
                let mut look = self.palette.look(on_cursor.then_some(layout::CURSOR));
                if on_cursor {
                    // The cursor of a question is in the colour of the question.
                    look.background = Some(self.asked());
                }
                look.underline |= composing.contains(&pair[0]);
                let mut run = text_run(pair[1] - pair[0], self.font, look);
                run.background_color = look.background.map(|colour| rgb(colour).into());
                run
            })
            .collect();
        StyledText::new(text).with_runs(runs)
    }

    /// The colour of what a prompt asks.
    fn asked(&self) -> u32 {
        self.palette.either_foreground("prompt", "accent")
    }

    /// How wide and high a candidate's icon is.
    fn icon(&self) -> f32 {
        (self.metrics.interface_size * 1.15).round()
    }

    /// One candidate: an icon for its kind, its name and keys, then its note. A
    /// click on it chooses it.
    fn candidate(
        &self,
        row: CandidateRow<'_>,
        columns: usize,
        editor: &Entity<Editor>,
    ) -> gpui::Div {
        let palette = self.palette;
        let candidate = row.candidate;
        let icon = Icon::of(&candidate.kind, &candidate.text);
        let key = (!candidate.key.is_empty()).then(|| {
            div()
                .pl(self.cell)
                .text_color(rgb(palette.either_foreground("key", "number")))
                .child(one_line(&format!("({})", candidate.key)))
        });
        let faint = if row.chosen { "muted" } else { "subtle" };
        let note = row.noted.then(|| {
            div()
                .min_w(px(0.))
                .truncate()
                .text_color(rgb(palette.foreground(faint)))
                .child(one_line(&candidate.note))
        });
        let (editor, number) = (editor.clone(), row.number);
        let text = candidate.text.clone();
        self.row()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let text = text.clone();
                editor.update(cx, |editor, cx| {
                    editor.happened(Event::Choose { number, text }, cx);
                });
                cx.stop_propagation();
            })
            .when(row.chosen, |shown| {
                shown.bg(rgb(palette.either_background("menu-selected", "selection")))
            })
            .child(
                svg()
                    .path(icon.path())
                    .flex_none()
                    .size(px(self.icon()))
                    .mr(px(2. * self.metrics.spacing))
                    .text_color(rgb(palette.foreground(icon.face()))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .min_w(self.cell * columns as f32)
                    .pr(self.cell)
                    .child(self.marked(row.name.into(), &row.found))
                    .children(key),
            )
            .children(note)
    }

    /// A prompt: which candidate of how many, what is asked and what has been typed,
    /// then the candidates.
    fn prompt(&self, prompt: PromptPanel<'_>, editor: &Entity<Editor>) -> AnyElement {
        let asked = rgb(self.asked());
        let list = prompt
            .preview
            .as_ref()
            .map_or(self.width, |preview| self.width * preview.list);
        let columns = prompt.name_columns;
        let candidates = prompt.candidates.into_iter();
        let candidates = candidates.map(|row| self.candidate(row, columns, editor));
        let rows = div().flex().flex_col().children(candidates);
        let rows = match prompt.preview {
            Some(preview) => div()
                .flex()
                .flex_none()
                // As high however few match, so that it does not jump while typing.
                .h(px(self.metrics.menu_row * preview.rows as f32))
                .overflow_hidden()
                .child(rows.flex_none().w(list))
                .child(self.preview(preview))
                .into_any_element(),
            None => rows.into_any_element(),
        };
        self.panel()
            // Above the windows, it is set off from them below.
            .when(self.metrics.prompt_on_top, |panel| {
                panel.border_t(px(0.)).border_b(px(self.metrics.border))
            })
            .child(
                self.row()
                    .child(
                        div()
                            .flex_none()
                            .pr(self.cell)
                            .text_color(asked)
                            .child(prompt.count),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(asked)
                            .child(SharedString::from(prompt.label)),
                    )
                    .child(self.input(prompt.input)),
            )
            .child(rows)
            .into_any_element()
    }

    /// What there is to say of the selected candidate, beside the list.
    fn preview(&self, preview: Preview<'_>) -> gpui::Div {
        let palette = self.palette;
        div()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .border_l(px(self.metrics.border))
            .border_color(rgb(palette.foreground("border")))
            .px(self.cell)
            .py(px(self.metrics.spacing))
            .text_color(rgb(palette.foreground("muted")))
            .child(SharedString::from(preview.text.replace('\r', "")))
    }

    /// What can follow a prefix, in columns.
    fn hints(&self, grid: Grid<'_>) -> AnyElement {
        let palette = self.palette;
        let columns = grid.columns.iter().map(|column| {
            let entries = column.iter().map(|hint| {
                let (name, colour) = match &hint.command {
                    Some(command) => (one_line(command), palette.text()),
                    None => ("+prefix".into(), palette.foreground("keyword")),
                };
                div()
                    .flex()
                    .items_center()
                    .h(px(self.metrics.menu_row))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_end()
                            .w(self.cell * grid.keys as f32)
                            .text_color(rgb(palette.either_foreground("key", "number")))
                            .child(one_line(&hint.key)),
                    )
                    .child(
                        div()
                            .px(self.cell)
                            .text_color(rgb(palette.foreground("subtle")))
                            .child("→"),
                    )
                    .child(div().text_color(rgb(colour)).child(name))
            });
            div().flex().flex_col().flex_none().children(entries)
        });
        let more = (grid.hidden > 0).then(|| {
            self.row()
                .text_color(rgb(palette.foreground("subtle")))
                .child(format!("{} more", grid.hidden))
        });
        self.panel()
            .py(px(self.metrics.spacing))
            .child(
                div()
                    .flex()
                    .items_start()
                    .px(px(2. * self.metrics.spacing))
                    .gap(self.cell * 3.)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .children(columns),
            )
            .children(more)
            .into_any_element()
    }

    /// A menu: its title, then its groups side by side, as many to a row as fit.
    fn menu(&self, menu: &Menu) -> AnyElement {
        let palette = self.palette;
        let row = |keys: String, colour: u32| {
            div()
                .flex()
                .items_center()
                .h(px(self.metrics.menu_row))
                .child(
                    div()
                        .flex_none()
                        .min_w(self.cell * 4.)
                        .pr(self.cell)
                        .text_color(rgb(colour))
                        .child(keys),
                )
        };
        let groups = menu
            .entries
            .chunk_by(|a, b| a.group == b.group)
            .map(|group| {
                let heading = div()
                    .flex()
                    .items_center()
                    .h(px(self.metrics.menu_row))
                    .text_color(rgb(palette.foreground("keyword")))
                    .child(one_line(&group[0].group));
                let entries = group.iter().map(|entry| {
                    let key = palette.either_foreground("key", "number");
                    let value = (!entry.value.is_empty()).then(|| {
                        let colour = if entry.active {
                            self.asked()
                        } else {
                            palette.foreground("subtle")
                        };
                        div()
                            .pl(self.cell)
                            .text_color(rgb(colour))
                            .child(one_line(&format!("({})", entry.value)))
                    });
                    row(one_line(&entry.keys).to_string(), key)
                        .child(div().child(one_line(&entry.description)))
                        .children(value)
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .child(heading)
                    .children(entries)
            });
        self.panel()
            .py(px(self.metrics.spacing))
            .child(
                self.row()
                    .text_color(rgb(self.asked()))
                    .child(one_line(&menu.title)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .px(px(2. * self.metrics.spacing))
                    .gap_x(self.cell * 4.)
                    .gap_y(px(2. * self.metrics.spacing))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .children(groups),
            )
            .into_any_element()
    }

    fn message_area(&self, words: Vec<Words>) -> AnyElement {
        let metrics = self.metrics;
        div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(metrics.message_area + metrics.border))
            .border_t(px(metrics.border))
            .border_color(rgb(self.palette.foreground("border")))
            .px(px(2. * metrics.spacing))
            .gap(px(4. * metrics.spacing))
            .whitespace_nowrap()
            .overflow_hidden()
            .children(words.into_iter().map(|words| {
                div()
                    .text_color(rgb(self.palette.foreground(words.face)))
                    .child(one_line(&words.text))
            }))
            .into_any_element()
    }

    /// The window's own bar, in the theme's colours, by which it is moved.
    fn title_bar(&self, name: Option<&str>) -> AnyElement {
        let palette = self.palette;
        let title = name.map_or_else(|| SharedString::from("Vyne"), one_line);
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(px(TITLE))
            .px(px(BUTTONS))
            .bg(rgb(palette.background("surface")))
            .text_color(rgb(palette.foreground("muted")))
            .whitespace_nowrap()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .child(title)
            .into_any_element()
    }

    fn status_line(&self, status: StatusLine<'_>, high: f32) -> AnyElement {
        let Self {
            palette, metrics, ..
        } = *self;
        let name = div()
            .overflow_hidden()
            .text_ellipsis()
            .child(one_line(status.name));
        let modified = status.modified.then(|| {
            div()
                .flex_none()
                .text_color(rgb(palette.foreground("warning")))
                .child("●")
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .h(px(high))
            // A window without the focus says so quietly.
            .when(!status.focused, |line| {
                line.text_color(rgb(palette.foreground("muted")))
            })
            .px(px(2. * metrics.spacing))
            .gap(px(4. * metrics.spacing))
            .bg(rgb(palette.background("surface")))
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .min_w(px(0.))
                    .gap(px(2. * metrics.spacing))
                    .child(name)
                    .children(modified),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(4. * metrics.spacing))
                    .text_color(rgb(palette.foreground("muted")))
                    .child(status.position)
                    .children(status.modes.map(|modes| div().child(modes))),
            )
            .into_any_element()
    }
}
