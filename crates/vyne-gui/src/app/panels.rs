//! The GPUI renderer: the title bar, the text's place, the status line, a prompt with
//! its candidates, a menu, what can follow a prefix, and the message area.
//!
//! The plan has Scheme lay these out (M18, M24, and section 1.9). Until the server
//! describes them, what goes where is `vyne-client`'s, and their colours and sizes
//! come from the theme and settings.

use gpui::{
    AnyElement, Div, Entity, Font, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    StyledText, canvas, div, prelude::*, px, relative, rgb, rgba, svg,
};
use vyne_client::icons::Icon;
use vyne_client::look::{LineLook, Metrics, Palette};
use vyne_client::menu::{self, Grid};
use vyne_client::status::Words;
use vyne_client::{
    CandidateRow, Event, Float, Frame, Frontend, Input, Pane, Panes, Preview, PromptPanel,
    Renderer, Space, StatusLine, TabLine, layout, status,
};
use vyne_protocol::{Menu, MenuEntry, TAB_ROWS, Workspace};

use super::{Editor, TITLE, TerminalArea, TextArea, one_line, text_run};

/// The height of the bar of workspaces, where there is one.
const WORKSPACE_BAR: f32 = 26.;

/// The height of a tab, and how round its corners are, as the design scheme has them.
const TAB: f32 = 28.;
const TAB_RADIUS: f32 = 6.;

/// How wide the strip along a division between windows side by side is that a pointer
/// takes hold of. One between windows one above the other is the line between them.
const GRIP: f32 = 7.;

/// A division between windows, or an edge of a floating one, as a pointer drags it.
#[derive(Clone, Copy)]
pub(super) struct Drag {
    /// The first window of what is after the division.
    window: u64,
    /// Whether it runs from top to bottom, and is dragged across.
    across: bool,
    /// What the second part loses for each unit the pointer moves: one for a
    /// division, and two or minus two for an edge of a window kept in the middle,
    /// which is that window.
    pull: f32,
    /// Where the pointer took hold of it, along the way it moves.
    from: f32,
    /// What was after it then, and what the two parts had: in pixels, or in lines
    /// for parts one above the other.
    second: f32,
    span: f32,
    /// The pixels in each of those.
    unit: f32,
    /// The share asked for last.
    asked: u16,
}

impl Drag {
    fn new(window: u64, across: bool, second: f32, span: f32, unit: f32) -> Self {
        Self {
            window,
            across,
            pull: 1.,
            from: 0.,
            second,
            span,
            unit,
            asked: dragged(second, span, 0.),
        }
    }

    fn along(&self, place: Point<Pixels>) -> f32 {
        if self.across { place.x } else { place.y }.as_f32()
    }

    /// The window to move the division before, and the share to give what is after
    /// it, if the pointer at a place asks for another than it last did.
    pub(super) fn to(&mut self, place: Point<Pixels>) -> Option<(u64, u16)> {
        let moved = ((self.along(place) - self.from) / self.unit).round();
        // A window may take the whole room, where a division leaves some of it.
        let most = if self.floats() { 10_000 } else { 9_900 };
        let share = dragged(self.second, self.span, moved * self.pull).min(most);
        (std::mem::replace(&mut self.asked, share) != share).then_some((self.window, share))
    }

    /// The same for an edge of a floating window, which is `far` of its two edges
    /// that way if it is on the right or at the bottom.
    fn of_float(self, far: bool) -> Self {
        Self {
            pull: if far { -2. } else { 2. },
            ..self
        }
    }

    fn floats(&self) -> bool {
        self.pull != 1.
    }

    /// What to tell of a share asked for.
    pub(super) fn event(&self, window: u64, share: u16) -> Event {
        match (self.floats(), self.across) {
            (false, _) => Event::Divide(window, share),
            (true, true) => Event::Float(window, Some(share), None),
            (true, false) => Event::Float(window, None, Some(share)),
        }
    }
}

/// The ten-thousandths of `span` that the second of two parts is to get once the
/// division before it has moved `moved` into it, having had `second`.
fn dragged(second: f32, span: f32, moved: f32) -> u16 {
    // The least that comes to what is wanted, as the server counts lines. The hair
    // taken off keeps an exact part exact.
    let share = (second - moved) * 10_000. / span - 0.001;
    share.ceil().clamp(100., 10_000.) as u16
}

/// Which edges of the room for text some windows reach.
#[derive(Clone, Copy)]
struct Edges {
    /// Whether they start beneath the title bar, which text is set off from.
    top: bool,
    /// Whether the status line at their bottom is the bottom of that room.
    bottom: bool,
    /// Whether the window is a card: a surface in a float, which has no status line.
    card: bool,
}

/// How wide a scrollbar's mark is.
const SCROLLBAR: f32 = 4.;

const TOP_AND_BOTTOM: Edges = Edges {
    top: true,
    bottom: true,
    card: false,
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
pub(super) fn rows_that_fit(
    metrics: &Metrics,
    height: Pixels,
    workspaces: bool,
    keys: usize,
) -> u32 {
    let bar = if workspaces { WORKSPACE_BAR } else { 0. };
    let lines = status::key_grid(keys).1.max(1) as f32;
    let below = metrics.status_line + metrics.message_area * lines + metrics.border;
    let title = if metrics.title_bar { TITLE } else { 0. };
    let around = title + bar + metrics.padding + below;
    let room = height.as_f32() - around;
    (room / metrics.line_height).floor().max(1.) as u32
}

/// The window as a renderer of the client's frames.
pub(super) struct Painter<'a> {
    pub drawing: Drawing<'a>,
    /// Whose text the text area draws, and whose input it takes.
    pub editor: Entity<Editor>,
    /// What the surfaces the server has sent hold.
    pub surfaces: std::collections::BTreeMap<u64, vyne_protocol::Surface>,
    /// The web pages that browser elements of them show.
    pub pages: &'a super::browser::Pages,
    /// Where the text cursor was drawn last, for what stands beside it.
    pub cursor: Option<gpui::Bounds<Pixels>>,
    /// The fonts asked for that are not installed.
    pub missing: Vec<String>,
    /// The themes asked for that there are none of.
    pub themes: Vec<String>,
    /// Whether there is a bar of workspaces, which leaves less room for text.
    pub workspaces: bool,
    /// How many keys the buffer's row of keys has, which sets how high that is.
    pub keys: usize,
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
            // Less the margins of the command menu, the widest of the panels'.
            inside: (width - px(11. * metrics.spacing)) / cell,
            // The icon and the space after it, and the row's margins.
            icon: (side + px(4. * metrics.spacing)) / cell,
            hint_rows: (height.as_f32() * 0.4 / metrics.menu_row) as usize,
        }
    }

    fn rows(&self) -> u32 {
        let metrics = self.drawing.metrics;
        rows_that_fit(metrics, self.drawing.height, self.workspaces, self.keys)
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
        // The lines the windows share, which a floating one takes part of.
        let rows = frame.panes.as_ref().map_or(0, Panes::rows);
        let spaces = frame.workspaces;
        let space_segments = frame.workspace_segments;
        let hinted = frame.hints.is_some();
        let bar = (!spaces.is_empty()).then(|| self.workspace_bar(spaces, &space_segments));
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
            .children(bar)
            .children(above)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .relative()
                    .children(
                        frame
                            .panes
                            .map(|panes| self.panes(panes, TOP_AND_BOTTOM, drawing.width.as_f32())),
                    )
                    .children(
                        frame
                            .float
                            .map(|float| self.float(float, rows, drawing.width.as_f32())),
                    )
                    .children(frame.menu.map(|menu| drawing.menu(menu, rows))),
            )
            .children(below)
            .children(frame.hints.map(|hints| {
                // The keys typed so far head the list of what can follow them.
                let typed = frame.messages.as_ref().map(|words| {
                    words
                        .iter()
                        .map(|one| one.text.as_str())
                        .collect::<Vec<_>>()
                        .join("")
                });
                drawing.hints(hints, typed)
            }))
            .children(
                frame
                    .messages
                    .filter(|_| !hinted)
                    .map(|words| drawing.message_area(words, frame.keys)),
            )
    }
}

/// Sets the rows of each list or table of a tree that has fewer rows than it asks for to as
/// many as it has.
fn short_lists(node: &mut vyne_protocol::Node, pages: &[vyne_protocol::ModelPage]) {
    use vyne_protocol::Value;
    if let Some(Value::Integer(id)) = node.attributes.get("id")
        && let Some(page) = pages.iter().find(|page| page.element == *id as u64)
        && let Some(Value::Integer(wanted)) = node.attributes.get("rows")
        && *wanted > page.total as i64
    {
        let fewer = (page.total as i64).max(1);
        node.attributes
            .insert("rows".to_owned(), Value::Integer(fewer));
    }
    for child in &mut node.children {
        if let vyne_protocol::Element::Node(child) = child {
            short_lists(child, pages);
        }
    }
}

impl Painter<'_> {
    /// Where a pointer takes hold of a division to drag it.
    fn grip(&self, drag: Drag) -> Div {
        let editor = self.editor.clone();
        let taken = move |event: &MouseDownEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
            let from = drag.along(event.position);
            editor.update(cx, |editor, _| editor.drag = Some(Drag { from, ..drag }));
        };
        div().absolute().on_mouse_down(MouseButton::Left, taken)
    }

    /// Windows as they are laid out, filling what holds them, which is `width` pixels
    /// across.
    fn panes(&self, panes: Panes<'_>, edges: Edges, width: f32) -> AnyElement {
        let metrics = self.drawing.metrics;
        match panes {
            Panes::Window(pane) => self.pane(*pane, edges, width),
            Panes::Split {
                right: true,
                share,
                first,
                second,
            } => {
                let half = || div().flex_1().min_w(px(0.)).flex().flex_col();
                let border = rgb(self.drawing.palette.foreground("border"));
                let part = f32::from(share) / 10_000.;
                let after = width * part;
                let before = second.windows()[0].text.window.id;
                // Told a column at a time.
                let cell = self.drawing.cell.as_f32().max(1.);
                let drag = Drag::new(before, true, after / cell, width / cell, cell);
                let grip = self
                    .grip(drag)
                    .top_0()
                    .h_full()
                    .left(relative(1. - part))
                    .ml(px(-GRIP / 2.))
                    .w(px(GRIP))
                    .cursor_col_resize()
                    // Taking hold of it gives no window the keyboard.
                    .occlude();
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .relative()
                    .child(half().child(self.panes(*first, edges, width - after)))
                    .child(
                        half()
                            // Equal halves share what there is; another share is
                            // that part of the width.
                            .when(share != 5_000, |second| {
                                second.flex_none().w(relative(part))
                            })
                            .border_l(px(metrics.border))
                            .border_color(border)
                            .child(self.panes(*second, edges, after)),
                    )
                    .child(grip)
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
                // With status lines above their text, the one at the top edge, of its
                // own height, is in the first window's room.
                let bar = match metrics.status_top && edges.top && metrics.status_line > 0. {
                    true => (metrics.status_line - metrics.line_height).max(0.),
                    false => 0.,
                };
                let high = top + bar + (first.rows() + 1) as f32 * metrics.line_height;
                let (above_rows, below_rows) = (first.rows() as f32, second.rows() as f32);
                let before = second.windows()[0].text.window.id;
                let line = metrics.line_height;
                let drag = Drag::new(before, false, below_rows, above_rows + below_rows, line);
                // Over the line between them, which a click still goes through: the
                // status line of the window above, or, where status lines are above
                // their text, of the one below, under its tabs.
                let between = match metrics.status_top && metrics.status_line > 0. {
                    true if second.windows()[0].tabs.is_some() => high + TAB_ROWS as f32 * line,
                    true => high,
                    false => high - line,
                };
                let grip = self
                    .grip(drag)
                    .left_0()
                    .w_full()
                    .top(px(between))
                    .h(px(line))
                    .cursor_row_resize();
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
                    .relative()
                    .child(
                        div()
                            .flex_none()
                            .h(px(high))
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(self.panes(*first, above, width)),
                    )
                    .child(self.panes(*second, below, width))
                    .child(grip)
                    .into_any_element()
            }
        }
    }

    /// A window over the others, in the middle of their room, which is `rows` lines
    /// and `width` pixels. It is as high as its lines, and its edges can be dragged.
    fn float(&self, float: Float<'_>, rows: u32, width: f32) -> Div {
        let metrics = self.drawing.metrics;
        let palette = self.drawing.palette;
        let lines = (float.pane.text.window.rows + 1) as f32;
        // What is inside has square corners, which this keeps within the round ones.
        let inset = (metrics.popup_radius * (1. - std::f32::consts::FRAC_1_SQRT_2)).ceil();
        // A surface floats as a card, as the design draws one: no status line, a border
        // in the colour of borders and a surface behind it.
        let card = float.pane.text.window.surface.is_some();
        let bar = match !card && metrics.status_top && metrics.status_line > 0. {
            true => (metrics.status_line - metrics.line_height).max(0.),
            false => 0.,
        };
        let text = metrics.padding + bar + lines * metrics.line_height;
        let high = text + 2. * (metrics.border + inset);
        let inside = Edges {
            top: true,
            bottom: false,
            card,
        };
        let part = f32::from(float.wide) / 10_000.;
        let window = float.pane.text.window.id;
        let cell = self.drawing.cell.as_f32().max(1.);
        // Columns across, and lines down, each told one at a time.
        let across = Drag::new(window, true, width * part / cell, width / cell, cell);
        let down = Drag::new(window, false, lines, rows as f32, metrics.line_height);
        let edge = |drag: Drag, far: bool| {
            let grip = self.grip(drag.of_float(far)).occlude();
            match (drag.across, far) {
                (true, false) => grip.left_0().top_0().h_full().w(px(GRIP)),
                (true, true) => grip.right_0().top_0().h_full().w(px(GRIP)),
                (false, false) => grip.top_0().left_0().w_full().h(px(GRIP)),
                (false, true) => grip.bottom_0().left_0().w_full().h(px(GRIP)),
            }
        };
        let edges = [
            edge(across, false).cursor_col_resize(),
            edge(across, true).cursor_col_resize(),
            edge(down, false).cursor_row_resize(),
            edge(down, true).cursor_row_resize(),
        ];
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
                    .relative()
                    .w(relative(part))
                    .h(px(high))
                    .max_h(relative(1.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .bg(rgb(if card {
                        palette.either_background("menu", "surface")
                    } else {
                        palette.base()
                    }))
                    .border(px(metrics.border.max(1.)))
                    .border_color(rgb(palette.foreground(if card {
                        "border"
                    } else {
                        "accent"
                    })))
                    .rounded(px(metrics.popup_radius))
                    .p(px(inset))
                    .shadow_lg()
                    .child(self.pane(*float.pane, inside, width * part))
                    .children(edges),
            )
    }

    /// The workspaces by number and name, the one shown standing out.
    // shortcut: those there is no room for are cut off; scroll them when someone
    // keeps more than fit.
    fn workspace_bar(&self, workspaces: &[Workspace], segments: &[status::Shown]) -> AnyElement {
        let Drawing {
            palette, metrics, ..
        } = self.drawing;
        // The faces `workspace`, `workspace-current` and `workspace-line` colour them.
        let other = palette.own_foreground("workspace");
        let other = other.unwrap_or_else(|| palette.foreground("muted"));
        let other_back = palette.own_background("workspace");
        let current = palette.own_foreground("workspace-current");
        let current = current.unwrap_or_else(|| palette.text());
        let current_back = palette.own_background("workspace-current");
        let current_back = current_back.unwrap_or_else(|| palette.background("raised"));
        let back = palette.own_background("workspace-line");
        let back = back.unwrap_or_else(|| palette.background("surface"));
        let line = LineLook {
            text: other,
            quiet: other,
            behind: back,
            coloured: true,
            nano: false,
        };
        let names = workspaces
            .iter()
            .zip(1..)
            .map(|(workspace, number): (_, usize)| {
                let id = workspace.id;
                let editor = self.editor.clone();
                div()
                    .flex_none()
                    .px(px(3. * metrics.spacing))
                    .rounded(px(TAB_RADIUS))
                    .border(px(metrics.border))
                    .border_color(gpui::transparent_black())
                    .text_color(rgb(other))
                    .when_some(other_back, |drawn, back| drawn.bg(rgb(back)))
                    .when(workspace.current, |drawn| {
                        drawn
                            .bg(rgb(current_back))
                            .border_color(rgb(palette.foreground("accent")))
                            .text_color(rgb(current))
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        editor.update(cx, |editor, cx| {
                            editor.happened(Event::Workspace(id), cx);
                        });
                    })
                    .child(one_line(
                        // The number first, so that a name that has the words is
                        // left as it is.
                        &metrics
                            .workspace_label
                            .replace("{number}", &number.to_string())
                            .replace("{name}", &workspace.name),
                    ))
            });
        div()
            .flex_none()
            .flex()
            .items_center()
            .overflow_hidden()
            .h(px(WORKSPACE_BAR))
            .px(px(2. * metrics.spacing))
            .gap(px(metrics.spacing))
            .bg(rgb(back))
            .border_b(px(metrics.border))
            .border_color(rgb(palette.foreground("border")))
            .whitespace_nowrap()
            .text_color(rgb(other))
            .children(self.drawing.segments(segments, false, line, &self.editor))
            .children(names)
            // Room between the names and the segments at the far end.
            .child(div().flex_1())
            .children(self.drawing.segments(segments, true, line, &self.editor))
            .into_any_element()
    }

    /// A window's tab line, as high as the lines the server keeps for it.
    fn tab_line(&self, line: TabLine<'_>, window: u64) -> AnyElement {
        let Drawing {
            palette, metrics, ..
        } = self.drawing;
        let high = TAB_ROWS as f32 * metrics.line_height;
        let tall = TAB.min(high - metrics.spacing);
        // Everything on the line is a box to click, as high as the tabs.
        let boxed = move || {
            div()
                .flex_none()
                .flex()
                .items_center()
                .h(px(tall))
                .gap(px(2. * metrics.spacing))
                .rounded(px(TAB_RADIUS))
                .border(px(metrics.border))
        };
        let click = |buffer: u64, close: bool| {
            let editor = self.editor.clone();
            move |_: &MouseDownEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                // The window's own click would only give it the focus.
                cx.stop_propagation();
                editor.update(cx, |editor, cx| {
                    let clicked = Event::Tab {
                        window,
                        buffer,
                        close,
                    };
                    editor.happened(clicked, cx);
                });
            }
        };
        let more = |buffer: Option<u64>, mark: &'static str| {
            buffer.map(|buffer| {
                boxed()
                    .px(px(metrics.spacing))
                    .border_color(gpui::transparent_black())
                    .text_color(rgb(palette.foreground("muted")))
                    .on_mouse_down(MouseButton::Left, click(buffer, false))
                    .child(mark)
            })
        };
        // The faces `tab`, `tab-current` and `tab-line` colour them. `tab-current` is
        // for the window with the focus.
        let other = palette.own_foreground("tab");
        let other = other.unwrap_or_else(|| palette.foreground("muted"));
        let other_back = palette.own_background("tab");
        let line_back = palette.own_background("tab-line");
        let look = LineLook {
            text: other,
            quiet: other,
            behind: line_back.unwrap_or_else(|| palette.base()),
            coloured: line.focused,
            nano: false,
        };
        let tabs = line.shown.iter().map(|tab| {
            let buffer = tab.buffer;
            let (mark, face) = if tab.modified {
                ("●", "warning")
            } else {
                ("×", "subtle")
            };
            boxed()
                .px(px(3. * metrics.spacing))
                .border_color(gpui::transparent_black())
                .text_color(rgb(other))
                .when_some(other_back, |drawn, back| drawn.bg(rgb(back)))
                .when(tab.active, |drawn| {
                    // The tab of the window with the focus stands out most.
                    let (back, edge) = match line.focused {
                        true => ("raised", "accent"),
                        false => ("surface", "border"),
                    };
                    let own = |colour: Option<u32>| colour.filter(|_| line.focused);
                    let back = own(palette.own_background("tab-current"))
                        .unwrap_or_else(|| palette.background(back));
                    let text = own(palette.own_foreground("tab-current"))
                        .unwrap_or_else(|| palette.text());
                    drawn
                        .bg(rgb(back))
                        .border_color(rgb(palette.foreground(edge)))
                        .when(line.focused, |drawn| drawn.text_color(rgb(text)))
                })
                .when(tab.preview, |drawn| drawn.italic())
                .on_mouse_down(MouseButton::Left, click(buffer, false))
                .on_mouse_down(MouseButton::Middle, click(buffer, true))
                .child(one_line(&tab.label))
                .child(
                    div()
                        .text_color(rgb(palette.foreground(face)))
                        .on_mouse_down(MouseButton::Left, click(buffer, true))
                        .child(mark),
                )
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .overflow_hidden()
            .h(px(high))
            .px(px(2. * metrics.spacing))
            .gap(px(metrics.spacing))
            .when_some(line_back, |drawn, back| drawn.bg(rgb(back)))
            .border_b(px(metrics.border))
            .border_color(rgb(palette.foreground("border")))
            .whitespace_nowrap()
            .text_color(rgb(other))
            .children(
                self.drawing
                    .segments(&line.segments, false, look, &self.editor),
            )
            .children(more(line.before, "‹"))
            .children(tabs)
            .children(more(line.after, "›"))
            .child(div().flex_1())
            .children(
                self.drawing
                    .segments(&line.segments, true, look, &self.editor),
            )
            .into_any_element()
    }

    /// One window: its text, then its status line. A click in it gives it the focus.
    /// A surface shown at the cursor: below it or above, beginning where asked, and
    /// kept within the window. At the foot of the pane where no cursor has been drawn.
    fn surface_popup(
        &self,
        popup: &vyne_protocol::Popup,
        window: &vyne_protocol::TextWindow,
        width: f32,
    ) -> Option<AnyElement> {
        let shown = self.surfaces.get(&popup.surface?)?;
        let drawing = &self.drawing;
        let columns = (width / drawing.cell.as_f32().max(1.)) as u32;
        let columns = columns.saturating_sub(2).clamp(4, 60);
        // A list is no taller than its rows, so that the box fits what it holds.
        let mut fitted = shown.clone();
        short_lists(&mut fitted.root, &shown.pages);
        let rows =
            vyne_client::surface::used_rows(&fitted.root, columns, 10, |text| text.chars().count());
        let clicks = super::surface::Clicks {
            editor: &self.editor,
            window: window.id,
        };
        // As the popup of the text is drawn: its border, its corners and its colours.
        let drawn = div()
            .bg(rgb(drawing.palette.either_background("menu", "raised")))
            .rounded(px(drawing
                .metrics
                .popup_radius
                .min(drawing.metrics.line_height / 4.)))
            .overflow_hidden()
            .border(px(drawing.metrics.border.max(1.)))
            .border_color(rgb(drawing
                .palette
                .either_foreground("popup-border", "subtle")))
            .child(super::surface::draw(
                drawing, self.pages, &fitted, columns, rows, clicks,
            ));
        let Some(at) = self.cursor.filter(|_| window.focused) else {
            let foot = div()
                .absolute()
                .left(drawing.cell)
                .bottom(px(drawing.metrics.spacing));
            return Some(foot.child(drawn).into_any_element());
        };
        // A gap parts it from the line it is about, which its border would meet.
        let gap = px(drawing.metrics.line_height) / 6.;
        let x = at.left() - drawing.cell * popup.back as f32;
        let (corner, y) = match popup.above {
            true => (gpui::Anchor::BottomLeft, at.top() - gap),
            false => (gpui::Anchor::TopLeft, at.bottom() + gap),
        };
        let placed = gpui::anchored()
            .position(gpui::point(x, y))
            .anchor(corner)
            .snap_to_window()
            .child(drawn);
        Some(gpui::deferred(placed).into_any_element())
    }

    fn pane(&self, pane: Pane<'_>, edges: Edges, width: f32) -> AnyElement {
        let metrics = self.drawing.metrics;
        let id = pane.text.window.id;
        // The status line at the edge of the windows' room has its own height; those
        // between windows take a line, as the server counts them.
        let top = metrics.status_top;
        let at_edge = if top { edges.top } else { edges.bottom };
        let high = if at_edge {
            metrics.status_line
        } else {
            metrics.line_height
        };
        let status = (!edges.card && metrics.status_line > 0.)
            .then(|| self.drawing.status_line(pane.status, high, &self.editor));
        let (above, below) = match top {
            true => (status, None),
            false => (None, status),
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
        let menu = self.editor.clone();
        let tabbed = pane.tabs.is_some();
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
            // A right click (or Control-click on a Mac) opens the context menu at the cursor.
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                menu.update(cx, |editor, cx| {
                    editor.happened(Event::Focus(id), cx);
                    editor.happened(Event::ContextMenu, cx);
                });
            })
            .on_scroll(move |event, window, cx| {
                scrolled.update(cx, |editor, cx| {
                    editor.scroll(Some(id), event, window, cx);
                });
                cx.stop_propagation();
            })
            .children(pane.tabs.map(|line| self.tab_line(line, id)))
            .children(above)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .relative()
                    .when(edges.top && !tabbed, |text| text.pt(px(metrics.padding)))
                    // It asks the client for the text itself, once it knows its size.
                    .child(match window.surface.and_then(|id| self.surfaces.get(&id)) {
                        _ if window.terminal.is_some() => {
                            TerminalArea(self.editor.clone(), id).into_any_element()
                        }
                        Some(shown) => {
                            let columns = (width / self.drawing.cell.as_f32().max(1.)) as u32;
                            let drawn = super::surface::draw(
                                &self.drawing,
                                self.pages,
                                shown,
                                columns,
                                window.rows,
                                super::surface::Clicks {
                                    editor: &self.editor,
                                    window: id,
                                },
                            );
                            // No text area is here to tell the server the columns there are.
                            let (editor, cell) = (self.editor.clone(), self.drawing.cell);
                            let measure = canvas(
                                move |_, window, cx| {
                                    let room = (window.viewport_size().width / cell).floor() as u32;
                                    editor.update(cx, |editor, _| {
                                        let now = std::time::Instant::now();
                                        editor.frontend.handle(Event::Width(room), now);
                                        editor.frontend.handle(Event::Columns(id, columns, 0), now);
                                    });
                                },
                                |_, (), _, _| (),
                            );
                            div().child(drawn).child(measure).into_any_element()
                        }
                        None => TextArea(self.editor.clone(), id).into_any_element(),
                    })
                    .children(
                        window
                            .popup
                            .as_ref()
                            .and_then(|popup| self.surface_popup(popup, window, width)),
                    )
                    .children(mark),
            )
            .children(below)
            // The server leaves a line between windows one above the other, which is
            // left empty but for the division where there is no status line.
            .children(
                (!edges.card && metrics.status_line == 0. && !edges.bottom).then(|| {
                    div()
                        .flex_none()
                        .h(px(metrics.line_height))
                        .border_b(px(metrics.border))
                        .border_color(rgb(self.drawing.palette.foreground("border")))
                }),
            )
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

    /// How far the command menu is set in from the window's sides, and its own
    /// padding, as the design has them in spacing units.
    fn menu_inset(&self) -> (f32, f32) {
        (2. * self.metrics.spacing, 1.5 * self.metrics.spacing)
    }

    /// A key sequence as keycaps, one for each key.
    fn keycaps(&self, keys: &str) -> gpui::Div {
        self.caps(keys.split_whitespace().collect())
    }

    /// Keycaps, one for each of the keys given.
    fn caps(&self, keys: Vec<&str>) -> gpui::Div {
        let palette = self.palette;
        let caps = keys.into_iter().map(|key| {
            div()
                .flex_none()
                .px(px(self.metrics.spacing))
                .rounded(px(self.metrics.spacing))
                .bg(rgb(palette.either_background("raised", "surface")))
                .border(px(self.metrics.border))
                .border_color(rgb(palette.foreground("border")))
                .text_color(rgb(palette.either_foreground("key", "number")))
                .child(one_line(key))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(self.metrics.spacing))
            .children(caps)
    }

    /// Text with some stretches of it in the accent face.
    /// A candidate's name in the faces of its parts, with what matches in bold.
    fn named(&self, row: &CandidateRow<'_>) -> StyledText {
        let runs = row
            .runs()
            .into_iter()
            .map(|run| {
                let mut look = self.palette.row_look(run.faces, row.chosen);
                look.bold |= run.found;
                text_run(run.range.len(), self.font, look)
            })
            .collect();
        StyledText::new(SharedString::from(row.name.clone())).with_runs(runs)
    }

    /// A candidate's note in the face given, but for the mark it begins with.
    fn noted(&self, note: SharedString, row: &CandidateRow<'_>, face: &str) -> StyledText {
        let (length, under) = row.marked.unwrap_or((0, face));
        let chosen = row.chosen;
        let pieces = [(length, under), (note.len() - length, face)];
        let runs = pieces
            .into_iter()
            .filter(|&(length, _)| length > 0)
            .map(|(length, face)| {
                text_run(length, self.font, self.palette.row_look([face], chosen))
            })
            .collect();
        StyledText::new(note).with_runs(runs)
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
        let key = (!candidate.key.is_empty()).then(|| self.keycaps(&candidate.key).pl(self.cell));
        let faint = if row.chosen { "muted" } else { "subtle" };
        let note = row.noted.then(|| {
            div()
                .min_w(px(0.))
                .truncate()
                .child(self.noted(one_line(&candidate.note), &row, faint))
        });
        let (editor, number) = (editor.clone(), row.number);
        let text = candidate.text.clone();
        self.row()
            .rounded(px(self.menu_inset().1))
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
                    .text_color(rgb(palette.row_look([icon.face()], row.chosen).foreground)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    // Keycaps are a little wider than the keys written out.
                    .min_w(self.cell * (columns + 2) as f32)
                    .pr(self.cell)
                    .child(self.named(&row))
                    .children(key),
            )
            .children(note)
    }

    /// A prompt: which candidate of how many, what is asked and what has been typed,
    /// then the candidates.
    fn prompt(&self, prompt: PromptPanel<'_>, editor: &Entity<Editor>) -> AnyElement {
        let asked = rgb(self.asked());
        let (inset, pad) = self.menu_inset();
        let within = self.width - px(2. * (inset + pad + self.metrics.border));
        let list = prompt
            .preview
            .as_ref()
            .map_or(within, |preview| within * preview.list);
        let columns = prompt.name_columns;
        let candidates = prompt.candidates.into_iter();
        let candidates = candidates.flat_map(|mut row| {
            let heading = row.heading.take().map(|heading| {
                self.row()
                    .text_color(rgb(self.palette.foreground("muted")))
                    .child(SharedString::from(heading))
            });
            let candidate = self.candidate(row, columns, editor);
            heading.into_iter().chain([candidate])
        });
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
        let palette = self.palette;
        let menu = div()
            .flex()
            .flex_col()
            .p(px(pad))
            .bg(rgb(palette.either_background("menu", "raised")))
            .border(px(self.metrics.border))
            .border_color(rgb(palette.foreground("border")))
            .rounded(px(self.metrics.popup_radius))
            .overflow_hidden()
            .child(
                self.row()
                    .h(px(self.metrics.menu_row + self.metrics.spacing))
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
            .child(rows);
        // Set in from the window's edges, under a line across it.
        div()
            .flex_none()
            .flex()
            .flex_col()
            .p(px(inset))
            .border_t(px(self.metrics.border))
            // Above the windows, it is set off from them below.
            .when(self.metrics.prompt_on_top, |around| {
                around.border_t(px(0.)).border_b(px(self.metrics.border))
            })
            .border_color(rgb(palette.foreground("border")))
            .child(menu)
            .into_any_element()
    }

    /// What there is to say of the selected candidate, beside the list.
    fn preview(&self, preview: Preview<'_>) -> gpui::Div {
        let palette = self.palette;
        // Returns are left as spaces, which keeps the places of the faces.
        let text = SharedString::from(preview.text.replace('\r', " "));
        let runs: Vec<_> = preview
            .segments()
            .into_iter()
            .map(|segment| text_run(segment.len, self.font, palette.look(segment.faces)))
            .collect();
        // Plain text is quiet; code is in the colours of its syntax.
        let code = !runs.is_empty();
        let shown = match code {
            true => StyledText::new(text).with_runs(runs).into_any_element(),
            false => text.into_any_element(),
        };
        div()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .border_l(px(self.metrics.border))
            .border_color(rgb(palette.foreground("border")))
            .px(self.cell)
            .py(px(self.metrics.spacing))
            .when(!code, |shown| {
                shown.text_color(rgb(palette.foreground("muted")))
            })
            .child(shown)
    }

    /// What can follow a prefix, in columns.
    fn hints(&self, grid: Grid<'_>, typed: Option<String>) -> AnyElement {
        let palette = self.palette;
        let columns = grid.columns.iter().map(|column| {
            let entries = column.iter().map(|hint| {
                let colour = if menu::prefix(hint) {
                    palette.foreground("keyword")
                } else {
                    palette.text()
                };
                div()
                    .flex()
                    .items_center()
                    .h(px(self.metrics.menu_row))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .min_w(self.cell * grid.keys as f32)
                            .px(self.cell * 0.5)
                            .mr(self.cell)
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(palette.foreground("border")))
                            .bg(rgb(palette.either_background("key", "raised")))
                            .text_color(rgb(palette.either_foreground("key", "number")))
                            .child(one_line(&hint.key)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(rgb(colour))
                            .child(menu::label(hint)),
                    )
            });
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .children(entries)
        });
        let more = (grid.hidden > 0).then(|| {
            self.row()
                .text_color(rgb(palette.foreground("subtle")))
                .child(format!("{} more: C-h lists them all", grid.hidden))
        });
        let typed = typed.filter(|typed| !typed.is_empty()).map(|typed| {
            self.row()
                .text_color(rgb(palette.foreground("warning")))
                .child(one_line(&typed))
        });
        self.panel()
            .py(px(self.metrics.spacing))
            .children(typed)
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

    /// A menu: a card at the top right of the windows, its title and how to leave it, its
    /// arguments as switches, then its actions as caps and labels, two to a row.
    /// `rows` is how many lines of text the part of the window it lies over has.
    fn menu(&self, menu: &Menu, rows: u32) -> AnyElement {
        let palette = self.palette;
        let spacing = self.metrics.spacing;
        let row = self.metrics.menu_row;
        let cap = |keys: &str| {
            div()
                .flex_none()
                .min_w(self.cell * 2.)
                .flex()
                .justify_center()
                .px(px(1.5 * spacing))
                .rounded(px(spacing))
                .bg(rgb(palette.either_background("raised", "surface")))
                .border(px(self.metrics.border))
                .border_color(rgb(palette.foreground("border")))
                .text_color(rgb(palette.either_foreground("key", "number")))
                .child(one_line(keys))
        };
        let heading = |text: &str| {
            div()
                .flex()
                .items_center()
                .h(px(row))
                .mt(px(spacing))
                .text_color(rgb(palette.foreground("muted")))
                .child(one_line(text))
        };
        // Two entries to a row, or three where the window is wide and two would not fit it.
        let groups: Vec<_> = menu.entries.chunk_by(|a, b| a.group == b.group).collect();
        let per_row = |group: &[MenuEntry], across| match group[0].group == "Arguments" {
            true => 1,
            false => across,
        };
        // A group's heading and its rows of entries.
        let tall = |group: &[MenuEntry], across| 1 + group.len().div_ceil(per_row(group, across));
        let lines = |across| {
            groups
                .iter()
                .map(|group| tall(group, across))
                .sum::<usize>()
        };
        // Less the title, the line of keys, the box's margins and those over the headings.
        let room = rows as f32 * self.metrics.line_height
            - row * 2.
            - spacing * (12. + groups.len() as f32);
        let room = ((room / row) as usize).max(1);
        let wide = self.width > self.cell * 112.;
        let across = if lines(2) > room && wide { 3 } else { 2 };
        // Still more lines than rows: those about the chosen entry.
        let mut line = 0;
        let mut at = 0;
        let mut first = 0;
        for group in &groups {
            if let Some(n) = (menu.selected as usize).checked_sub(first)
                && n < group.len()
            {
                at = line + 1 + n / per_row(group, across);
            }
            first += group.len();
            line += tall(group, across);
        }
        let skipped = vyne_client::menu::first_line(line, room, at);
        let shown = skipped..skipped + room;
        let more = vyne_client::menu::out_of_view(skipped, line.saturating_sub(shown.end));
        let mut before = 0;
        let mut line = 0;
        let groups = groups.into_iter().map(|group| {
            let arguments = group[0].group == "Arguments";
            let first = before;
            before += group.len();
            let top = line;
            let per = per_row(group, across);
            line += tall(group, across);
            let shown = shown.clone();
            let titled = shown.contains(&top);
            let entries = group
                .iter()
                .enumerate()
                .filter(move |(n, _)| shown.contains(&(top + 1 + n / per)))
                .map(|(n, entry)| {
                    let chosen = (first + n) as u64 == menu.selected;
                    let danger = !entry.danger.is_empty();
                    let value = (!entry.value.is_empty()).then(|| {
                        div()
                            .pl(self.cell)
                            .min_w(px(0.))
                            .truncate()
                            .text_color(rgb(palette.foreground("subtle")))
                            .child(one_line(&format!("({})", entry.value)))
                    });
                    let keys = if arguments {
                        entry.keys.replace(' ', "")
                    } else {
                        entry.keys.clone()
                    };
                    let switch = arguments.then(|| {
                        let (text, colour) = if entry.active {
                            ("[x]", palette.foreground("success"))
                        } else {
                            ("[ ]", palette.text())
                        };
                        div().pl(self.cell).text_color(rgb(colour)).child(text)
                    });
                    let note = danger.then(|| {
                        div()
                            .pl(self.cell)
                            .text_color(rgb(palette.foreground("subtle")))
                            .child(one_line(&entry.danger))
                    });
                    div()
                        .flex()
                        .items_center()
                        .h(px(row))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .rounded(px(spacing))
                        .when(!arguments, |one| one.w(relative(0.999 / across as f32)))
                        .when(chosen, |one| {
                            one.bg(rgb(palette.either_background("menu-selected", "selection")))
                        })
                        .child(cap(&keys).when(entry.off, |one| {
                            one.text_color(rgb(palette.foreground("muted")))
                        }))
                        .children(switch)
                        .child(
                            div()
                                .pl(self.cell)
                                // What is beside it is cut before it is.
                                .map(|one| match entry.value.is_empty() && !danger {
                                    true => one.min_w(px(0.)).truncate(),
                                    false => one.flex_none(),
                                })
                                .when(entry.off, |one| {
                                    one.text_color(rgb(palette.foreground("muted")))
                                })
                                .when(danger, |one| {
                                    one.text_color(rgb(palette.foreground("error")))
                                })
                                .child(one_line(&entry.description)),
                        )
                        .children(note)
                        .children(value)
                });
            div()
                .flex()
                .flex_col()
                .children(titled.then(|| heading(&group[0].group)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .when(arguments, |list| list.flex_col())
                        .children(entries),
                )
        });
        div()
            .absolute()
            .top(px(3. * spacing))
            .right(px(6. * spacing))
            .w(px(self.cell.as_f32() * 36. * across as f32))
            .flex()
            .flex_col()
            .py(px(3. * spacing))
            .px(px(4. * spacing))
            .bg(rgb(palette.either_background("menu", "raised")))
            .border(px(self.metrics.border))
            .border_color(rgb(palette.foreground("border")))
            .rounded(px(2.5 * spacing))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(row))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(one_line(&menu.title)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(row))
                    .gap(px(spacing))
                    .text_color(rgb(palette.foreground("subtle")))
                    .child(cap("C-g"))
                    .child(div().pr(self.cell * 2.).child("leave"))
                    .child(cap("?"))
                    .child("help for an entry")
                    .children(more.map(|more| div().pl(self.cell * 2.).child(more))),
            )
            .children(groups)
            .into_any_element()
    }

    fn message_area(&self, words: Vec<Words>, keys: &[vyne_protocol::KeyAction]) -> AnyElement {
        let metrics = self.metrics;
        // A height of 0 takes no room: what there is to say lies over the last line,
        // and with nothing to say there is nothing.
        let hidden = metrics.message_area == 0.;
        if hidden && words.is_empty() && keys.is_empty() {
            return div().into_any_element();
        }
        let row = match hidden {
            true => metrics.line_height,
            false => metrics.message_area,
        };
        let over = self.palette.either_background("popup", "raised");
        let lines = status::key_grid(keys.len()).1;
        let columns = status::key_columns(keys, (self.width / self.cell) as usize);
        let high = row * lines.max(1) as f32 + metrics.border;
        let area = div()
            .flex_none()
            .when(hidden, |area| {
                area.absolute().bottom_0().left_0().w_full().bg(rgb(over))
            })
            .h(px(high))
            .border_t(px(metrics.border))
            .border_color(rgb(self.palette.foreground("border")))
            .px(px(2. * metrics.spacing))
            .whitespace_nowrap()
            .overflow_hidden();
        // Something to say takes the place of the keys, in the first line of the area.
        if !words.is_empty() || keys.is_empty() {
            return area
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(row))
                        .gap(px(4. * metrics.spacing))
                        .children(words.into_iter().map(|words| {
                            div()
                                .text_color(rgb(self.palette.foreground(words.face)))
                                .child(one_line(&words.text))
                        })),
                )
                .into_any_element();
        }
        // The keys as the design draws them: a cap for each, then what it does, in a
        // grid that fills across.
        let cell = |key: &vyne_protocol::KeyAction| {
            div()
                .flex()
                .items_center()
                .gap(px(2. * metrics.spacing))
                .overflow_hidden()
                .text_color(rgb(self.palette.foreground("muted")))
                .child(self.caps(status::caps(&key.key)))
                // A label too long for its cell ends in an ellipsis rather than mid-word.
                .child(div().min_w(px(0.)).truncate().child(one_line(&key.label)))
        };
        let lines = keys.chunks(columns.max(1)).map(|line| {
            div()
                .flex()
                .items_center()
                .h(px(row))
                .gap(px(4. * metrics.spacing))
                .children(line.iter().map(|key| cell(key).flex_1().min_w_0()))
                .children((line.len()..columns).map(|_| div().flex_1()))
        });
        area.children(lines).into_any_element()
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

    /// The segments of one end of a status line, a tab line or the workspace bar.
    fn segments(
        &self,
        shown: &[status::Shown],
        right: bool,
        line: LineLook,
        editor: &Entity<Editor>,
    ) -> Vec<Div> {
        let Self {
            palette, metrics, ..
        } = *self;
        let shown = shown.iter().filter(|one| one.right == right);
        shown
            .map(|one| {
                let modified = one.modified.then(|| {
                    div()
                        .flex_none()
                        .text_color(rgb(palette.foreground("warning")))
                        .child("●")
                });
                let (name, editor) = (one.name.clone(), editor.clone());
                // The nano style's badge is a block as high as the bar.
                let block = (line.nano && one.name == "badge")
                    .then(|| palette.segment(one, &line).first()?.1.background)
                    .flatten();
                div()
                    .flex_none()
                    .flex()
                    .gap(px(2. * metrics.spacing))
                    .when_some(block, |badge, back| {
                        badge.h_full().items_center().bg(rgb(back))
                    })
                    .when(one.action, |segment| {
                        segment.cursor_pointer().on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                cx.stop_propagation();
                                editor.update(cx, |editor, cx| {
                                    editor.happened(Event::Segment(name.clone()), cx);
                                });
                            },
                        )
                    })
                    // The branch and the diagnostics are labels, as the design has
                    // them.
                    .when(one.label, |label| {
                        label
                            .items_center()
                            .h(px(5. * metrics.spacing))
                            .px(px(1.5 * metrics.spacing))
                            .rounded(px(metrics.spacing))
                            .bg(rgb(palette.either_background("raised", "surface")))
                            .border(px(metrics.border))
                            .border_color(rgb(palette.foreground("border")))
                    })
                    .child(
                        div()
                            .flex()
                            .children(palette.segment(one, &line).into_iter().map(
                                |(text, look)| {
                                    super::surface::dressed(self, text, look)
                                        .when(look.background.is_some(), |text| {
                                            text.px(px(metrics.spacing))
                                        })
                                        .when(look.underline, |text| text.underline())
                                        .when(look.strikethrough, |text| text.line_through())
                                },
                            )),
                    )
                    .children(modified)
            })
            .collect()
    }

    fn status_line(
        &self,
        status: StatusLine<'_>,
        high: f32,
        editor: &Entity<Editor>,
    ) -> AnyElement {
        let Self {
            palette, metrics, ..
        } = *self;
        // The faces `status-line` and `status-line-inactive` give it its colours, and
        // a line without the focus takes what the first has behind it if it must.
        let face = match status.focused {
            true => "status-line",
            false => "status-line-inactive",
        };
        let text = palette.own_foreground(face);
        // A window without the focus says so quietly.
        let plain = if status.focused { "text" } else { "muted" };
        let left = text.unwrap_or_else(|| palette.foreground(plain));
        let right = text.unwrap_or_else(|| palette.foreground("muted"));
        // The nano style's bar is a shade apart from the text, with no rule by it.
        let (nano, top) = (metrics.status_nano, metrics.status_top);
        let back = palette
            .own_background(face)
            .or_else(|| palette.own_background("status-line"))
            .unwrap_or_else(|| palette.background(if nano { "raised" } else { "surface" }));
        let line = LineLook {
            text: left,
            quiet: right,
            behind: back,
            coloured: status.focused,
            nano,
        };
        // In the nano style one column parts what stands at the left.
        let gap = match nano {
            true => self.cell,
            false => px(4. * metrics.spacing),
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .h(px(high))
            .text_color(rgb(left))
            .pr(px(2. * metrics.spacing))
            // The nano style's badge is flush with the bar's end.
            .pl(px(if nano { 0. } else { 2. * metrics.spacing }))
            .gap(px(4. * metrics.spacing))
            .bg(rgb(back))
            .when(!nano, |bar| {
                let bar = match top {
                    true => bar.border_b(px(metrics.border)),
                    false => bar.border_t(px(metrics.border)),
                };
                bar.border_color(rgb(palette.foreground("border")))
            })
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .h_full()
                    .items_center()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .gap(gap)
                    .children(self.segments(&status.segments, false, line, editor)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(4. * metrics.spacing))
                    .text_color(rgb(right))
                    .children(self.segments(&status.segments, true, line, editor)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_division_asks_for_the_share_under_the_pointer() {
        let at = |x: f32, y: f32| gpui::point(px(x), px(y));
        // Side by side, 400 pixels of 800 after the division.
        let mut drag = Drag::new(7, true, 400., 800., 1.);
        drag.from = 400.;
        assert_eq!(drag.to(at(400., 90.)), None);
        assert_eq!(drag.to(at(480., 0.)), Some((7, 4_000)));
        assert_eq!(drag.to(at(480., 5.)), None);
        assert_eq!(drag.to(at(2000., 0.)), Some((7, 100)));
        assert_eq!(drag.to(at(-2000., 0.)), Some((7, 9_900)));
        // In columns of 8 pixels, a column at a time, which is finer than a percent.
        let mut drag = Drag::new(9, true, 100., 200., 8.);
        assert_eq!(drag.to(at(3., 0.)), None);
        assert_eq!(drag.to(at(8., 0.)), Some((9, 4_950)));
        // An edge of a window in the middle moves the other one as far the other
        // way: 400 pixels of 800, in columns of 8.
        let mut drag = Drag::new(5, true, 50., 100., 8.).of_float(true);
        assert_eq!(drag.to(at(80., 0.)), Some((5, 7_000)));
        assert_eq!(drag.to(at(2000., 0.)), Some((5, 10_000)));
        let mut drag = Drag::new(5, true, 50., 100., 8.).of_float(false);
        assert_eq!(drag.to(at(80., 0.)), Some((5, 3_000)));
        // One above the other, 10 lines of 30 after it: whole lines, as the server
        // makes them of the share, rounding down.
        let mut drag = Drag::new(3, false, 10., 30., 20.);
        for moved in [-9, -3, -1, 1, 3, 7] {
            let (_, share) = drag.to(at(0., moved as f32 * 20.)).unwrap();
            assert_eq!(30 * i32::from(share) / 10_000, 10 - moved);
        }
    }
}
