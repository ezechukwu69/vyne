//! The lines of the text window, drawn a glyph run at a time.

use std::time::Instant;

use gpui::{
    App, BorderStyle, Bounds, DispatchPhase, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, Pixels, Point,
    ShapedLine, SharedString, TextAlign, TextRun, Window, fill, outline, point, px, relative, rgb,
    size,
};

use vyne_client::Event;
use vyne_client::layout::{self, Row};
use vyne_client::look::{CursorLine, CursorShape, Look, Metrics, Palette};

use super::{Editor, editor_font, text_run};

mod popup;

/// How thick the mark of a change is, in pixels.
const CHANGE: f32 = 3.;
/// How thick a bar or underline cursor is, in pixels.
const LINE: f32 = 2.;

/// The lines of the text window, with its cursor, selections and highlights. It also
/// takes the window's text input.
pub(super) struct TextArea(
    pub(super) Entity<Editor>,
    /// Which window's text this is.
    pub(super) u64,
);

/// Where beside a row the mark of a change goes.
#[derive(Clone, Copy)]
enum Bar {
    Along,
    Above,
    Below,
}

/// A row ready to draw.
struct Drawn {
    row: Row,
    number: ShapedLine,
    sign: Option<ShapedLine>,
    /// Where the mark of a change is drawn, and its colour.
    change: Option<(Bar, u32)>,
    text: ShapedLine,
    /// What is behind the row from one side of the window to the other.
    behind: Option<u32>,
}

/// The text area ready to draw.
pub(super) struct Prepared {
    rows: Vec<Drawn>,
    metrics: Metrics,
    /// The width of one column.
    cell: Pixels,
    gutter: Pixels,
    /// How far in the gutter's marks start.
    margin: Pixels,
    /// How far into the gutter the numbers start.
    indent: Pixels,
    /// How far the text is moved left, so that the cursor is in sight.
    shift: Pixels,
    /// How far the first line is moved up.
    raised: Pixels,
    current_line: u32,
    cursor: u32,
    shape: CursorShape,
    /// Whether the cursor is in the dark half of its blinking.
    unlit: bool,
    /// The colour of the marks on blanks, and of the lines through indentation.
    subtle: u32,
    guide: u32,
    /// The guide beside the cursor's block: its column and the rows it stands out in.
    lit_guide: Option<(usize, std::ops::Range<usize>)>,
    /// Whether this window of text has the focus, and so takes text input.
    focused: bool,
    /// Whether it also has the keyboard.
    active: bool,
    /// What an input method is composing, to draw at the cursor.
    composing: Option<ShapedLine>,
    composing_behind: u32,
    /// The background of each face that marks something, in the rows' order.
    marks: Vec<Vec<Option<u32>>>,
    popup: Option<popup::Drawn>,
}

impl TextArea {
    fn prepare(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> Option<Prepared> {
        let editor = self.0.read(cx);
        let area = editor.frontend.text(self.1)?;
        let shown = area.window;
        let palette = Palette::new(&editor.frontend.model().style, editor.dark(window));
        let metrics = editor.metrics(palette).0.in_window(&shown.settings);
        let focused = shown.focused;
        let active = focused && editor.active(window);
        let unlit = active && metrics.cursor_blink && editor.unlit;
        // Text takes another colour only beneath a block that covers it.
        let covered = active && !unlit && metrics.cursor == CursorShape::Block;
        let font = editor_font(&metrics, &metrics.font);
        let font_size = px(metrics.font_size);
        let shape = |window: &Window, text: SharedString, runs: &[TextRun]| {
            window.text_system().shape_line(text, font_size, runs, None)
        };
        let plain = palette.look([]);
        let cell = shape(window, "0".into(), &[text_run(1, &font, plain)]).width;
        let gutter = px(metrics.padding) + cell * area.gutter as f32;
        let subtle = Look {
            foreground: palette.foreground("subtle"),
            ..plain
        };
        let mut marks = Vec::new();
        let laid = area.rows(metrics.cursor_line_unfocused);
        let lit_guide = focused
            .then(|| layout::active_guide(&laid, shown.cursor.line, metrics.indent_guides))
            .flatten();
        let rows: Vec<Drawn> = laid
            .into_iter()
            .map(|row| {
                let mut at = 0;
                let runs: Vec<TextRun> = layout::segments(&row)
                    .into_iter()
                    .map(|segment| {
                        let faces = segment.faces.into_iter();
                        let faces = faces.filter(|&face| covered || face != layout::CURSOR);
                        let mut look = palette.look(faces);
                        // A note is not underlined as the text it is about is.
                        look.underline &= row.note.is_none_or(|from| at < from);
                        at += segment.len;
                        text_run(segment.len, &font, look)
                    })
                    .collect();
                let text = shape(window, row.text.clone().into(), &runs);
                let number = area.number(&row);
                let runs = [text_run(number.len(), &font, subtle)];
                let number = shape(window, number.into(), &runs);
                let sign = area.sign(&row).map(|sign| {
                    let look = Look {
                        underline: false,
                        ..palette.look([sign.face.as_str()])
                    };
                    let runs = [text_run(sign.text.len(), &font, look)];
                    shape(window, sign.text.clone().into(), &runs)
                });
                let change = area.change(&row).map(|change| {
                    let colour = palette.foreground(&change.face);
                    let bar = match change.kind.as_str() {
                        "removed" => Bar::Above,
                        "removed-after" => Bar::Below,
                        _ => Bar::Along,
                    };
                    (bar, colour)
                });
                marks.push(
                    row.marks
                        .iter()
                        .map(|mark| palette.look([mark.face.as_str()]).background)
                        .collect(),
                );
                let behind = row.filled();
                let behind = behind.and_then(|face| palette.look([face]).background);
                Drawn {
                    behind,
                    row,
                    number,
                    sign,
                    change,
                    text,
                }
            })
            .collect();
        // Far enough that the primary cursor ends within the width.
        let reach = rows.iter().find_map(|drawn| {
            let cursor = drawn.row.cursors.iter().find(|cursor| cursor.primary)?;
            let start = drawn.text.x_for_index(cursor.range.start);
            let width = (drawn.text.x_for_index(cursor.range.end) - start).max(cell);
            Some(start + width)
        });
        let width = (bounds.size.width - gutter).max(cell);
        let shift = reach.map_or(px(0.), |reach| (reach - width).max(px(0.)));
        let composing = area.composing.map(|composing| {
            let look = Look {
                underline: true,
                ..plain
            };
            let text: SharedString = composing.to_owned().into();
            let runs = [text_run(text.len(), &font, look)];
            shape(window, text, &runs)
        });
        let raised = px(metrics.line_height) * (f32::from(shown.offset) / 65_536.);
        let popup = shown
            .popup
            .as_ref()
            .map(|popup| popup::prepare(popup, palette, &metrics, &font, cell, window));
        Some(Prepared {
            popup,
            rows,
            cell,
            gutter,
            indent: px(metrics.padding) + cell * area.marks as f32,
            margin: px(metrics.padding),
            shift,
            raised,
            current_line: palette.background("current-line"),
            cursor: palette.background(layout::CURSOR),
            composing,
            composing_behind: palette.base(),
            unlit,
            subtle: palette.foreground("subtle"),
            guide: palette.foreground("border"),
            lit_guide,
            shape: metrics.cursor,
            focused,
            active,
            marks,
            metrics,
        })
    }
}

impl Element for TextArea {
    type RequestLayoutState = ();
    type PrepaintState = Option<Prepared>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = gpui::Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Prepared> {
        let prepared = self.prepare(bounds, window, cx)?;
        // One column is left for a cursor after the last character of a row.
        let across = (bounds.size.width - prepared.gutter) / prepared.cell;
        let columns = (across.floor() as u32).saturating_sub(1).max(1);
        let id = self.1;
        // Beside the text: its margin and line numbers, and the cursor's column.
        // Rounded up, so that a width asked for in columns shows no fewer.
        let margin = (prepared.gutter / prepared.cell).ceil() as u32 + 1;
        let room = (window.viewport_size().width / prepared.cell).floor() as u32;
        self.0.update(cx, |editor, _| {
            let now = Instant::now();
            editor.frontend.handle(Event::Width(room), now);
            let event = Event::Columns(id, columns, margin);
            editor.frontend.handle(event, now);
        });
        Some(prepared)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Option<Prepared>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(prepared) = prepared.take() else {
            return;
        };
        if prepared.focused {
            let focus = self.0.read(cx).focus.clone();
            window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        }
        let height = px(prepared.metrics.line_height);
        let cell = prepared.cell;
        let left = bounds.left() + prepared.gutter;
        let text_bounds = Bounds::from_corners(
            point(left, bounds.top()),
            point(bounds.right(), bounds.bottom()),
        );
        let mut cursor_at = None;
        let tops = (0..).map(|row| bounds.top() - prepared.raised + height * row as f32);
        let drawn_rows = prepared.rows.iter().zip(&prepared.marks).zip(tops);
        for (index, ((drawn, marks), top)) in drawn_rows.enumerate() {
            let stretch = match prepared.metrics.cursor_line {
                CursorLine::Row => Some((bounds.left(), bounds.right())),
                CursorLine::Text => Some((left, bounds.right())),
                CursorLine::Number => Some((bounds.left(), left)),
                CursorLine::Off => None,
            };
            if drawn.row.current
                && let Some((from, to)) = stretch
            {
                let line = Bounds::new(point(from, top), size(to - from, height));
                window.paint_quad(fill(line, rgb(prepared.current_line)));
            }
            if let Some(behind) = drawn.behind {
                let across =
                    Bounds::new(point(bounds.left(), top), size(bounds.size.width, height));
                window.paint_quad(fill(across, rgb(behind)));
            }
            let number = point(bounds.left() + prepared.indent, top);
            paint_line(&drawn.number, number, height, window, cx);
            if let Some(sign) = &drawn.sign {
                let beside = point(bounds.left() + prepared.margin, top);
                paint_line(sign, beside, height, window, cx);
            }
            if let Some((bar, colour)) = drawn.change {
                // Between the numbers and the text.
                let x = (left - cell * 0.75).max(bounds.left());
                // Lines that are gone are marked where they were.
                let short = size(cell * 0.6, px(CHANGE));
                let mark = match bar {
                    Bar::Along => Bounds::new(point(x, top), size(px(CHANGE), height)),
                    Bar::Above => Bounds::new(point(x, top), short),
                    Bar::Below => Bounds::new(point(x, top + height - px(CHANGE)), short),
                };
                window.paint_quad(fill(mark, rgb(colour)));
            }
            let mask = gpui::ContentMask {
                bounds: text_bounds,
            };
            window.with_content_mask(Some(mask), |window| {
                let x = |at: usize| left - prepared.shift + drawn.text.x_for_index(at);
                let block = |from: Pixels, to: Pixels| {
                    Bounds::from_corners(point(from, top), point(to, top + height))
                };
                for (mark, behind) in drawn.row.marks.iter().zip(marks) {
                    let Some(behind) = *behind else { continue };
                    let broken = if mark.line_break { cell } else { px(0.) };
                    let stretch = block(x(mark.range.start), x(mark.range.end) + broken);
                    window.paint_quad(fill(stretch, rgb(behind)));
                }
                let apart = prepared.metrics.indent_guides;
                if apart > 0 {
                    // Through the indentation of a line that has text after it.
                    let indent = layout::indentation(&drawn.row).unwrap_or(0);
                    for column in (0..indent).step_by(apart) {
                        let from = point(x(column), top);
                        let line = Bounds::new(from, size(px(1.), height));
                        let lit = prepared.lit_guide.as_ref();
                        let lit =
                            lit.is_some_and(|(of, rows)| *of == column && rows.contains(&index));
                        // shortcut: in the colour of subtle text, until a theme
                        // asks for a face of its own.
                        let colour = if lit { prepared.subtle } else { prepared.guide };
                        window.paint_quad(fill(line, rgb(colour)));
                    }
                }
                if prepared.metrics.whitespace {
                    for &(at, tab) in &drawn.row.blanks {
                        let middle = top + height / 2.;
                        let mark = match tab {
                            // A line most of the way across the first column.
                            true => Bounds::new(
                                point(x(at) + cell * 0.15, middle),
                                size(cell * 0.7, px(1.)),
                            ),
                            false => Bounds::new(
                                point(x(at) + cell / 2. - px(1.), middle - px(1.)),
                                size(px(2.), px(2.)),
                            ),
                        };
                        window.paint_quad(fill(mark, rgb(prepared.subtle)));
                    }
                }
                for cursor in &drawn.row.cursors {
                    let start = x(cursor.range.start);
                    // At the end of a line a cursor is a column wide.
                    let end = match cursor.range.is_empty() {
                        true => start + cell,
                        false => x(cursor.range.end),
                    };
                    let colour = rgb(prepared.cursor);
                    // A window without the keyboard shows where the cursor is, hollow.
                    let quad = match (prepared.active, prepared.shape) {
                        (false, _) => outline(block(start, end), colour, BorderStyle::Solid),
                        (true, CursorShape::Block) => fill(block(start, end), colour),
                        (true, CursorShape::Bar) => fill(block(start, start + px(LINE)), colour),
                        (true, CursorShape::Underline) => {
                            let from = point(start, top + height - px(LINE));
                            let to = point(end, top + height);
                            fill(Bounds::from_corners(from, to), colour)
                        }
                    };
                    if !prepared.unlit {
                        window.paint_quad(quad);
                    }
                    if cursor.primary {
                        cursor_at = Some(block(start, end));
                    }
                }
                let origin = point(left - prepared.shift, top);
                paint_line(&drawn.text, origin, height, window, cx);
                // A click in the row puts the cursor at the character under it. It is
                // listened for before what is offered on the row, which goes first.
                if drawn.row.column_at(0).is_some() {
                    let across = Bounds::from_corners(
                        point(text_bounds.left(), top),
                        point(text_bounds.right(), top + height),
                    );
                    let hit = across.intersect(&text_bounds);
                    let (editor, id, text, row) = (
                        self.0.clone(),
                        self.1,
                        drawn.text.clone(),
                        drawn.row.clone(),
                    );
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        let left_button = event.button == MouseButton::Left;
                        if phase == DispatchPhase::Bubble
                            && left_button
                            && hit.contains(&event.position)
                        {
                            let byte = text.closest_index_for_x(event.position.x - origin.x);
                            if let Some(column) = row.column_at(byte) {
                                editor.update(cx, |editor, cx| {
                                    editor.happened(
                                        Event::Click {
                                            window: id,
                                            line: row.number,
                                            column,
                                        },
                                        cx,
                                    );
                                });
                            }
                        }
                    });
                }
                let marks = drawn.row.marks.iter();
                let clicked = [layout::LENS, layout::HEADING, layout::PLACE];
                for mark in marks.filter(|mark| clicked.contains(&mark.face.as_str())) {
                    let offered = block(x(mark.range.start), x(mark.range.end));
                    let hit = offered.intersect(&text_bounds);
                    let (editor, id) = (self.0.clone(), self.1);
                    let line = drawn.row.number;
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        let left = event.button == MouseButton::Left;
                        if phase == DispatchPhase::Bubble && left && hit.contains(&event.position) {
                            editor.update(cx, |editor, cx| {
                                let click = Event::Lens { window: id, line };
                                editor.happened(click, cx);
                            });
                            // The click focuses the window itself, and what it
                            // runs may move on from there.
                            cx.stop_propagation();
                        }
                    });
                }
            });
        }
        if let (Some(composing), Some(at)) = (&prepared.composing, cursor_at) {
            let behind = Bounds::new(at.origin, size(composing.width, height));
            window.paint_quad(fill(behind, rgb(prepared.composing_behind)));
            paint_line(composing, at.origin, height, window, cx);
        }
        // An input method's own text is not to be covered.
        if let (Some(popup), Some(at), None) = (&prepared.popup, cursor_at, &prepared.composing) {
            popup.paint(at, cell, &prepared.metrics, bounds, window, cx);
        }
        if prepared.focused {
            self.0.update(cx, |editor, _| {
                editor.cursor = cursor_at;
                editor.painted();
            });
        }
    }
}

fn paint_line(
    line: &ShapedLine,
    origin: Point<Pixels>,
    height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    // A line that cannot be painted, such as for want of a glyph, leaves a gap.
    if let Err(error) = line.paint(origin, height, TextAlign::Left, None, window, cx) {
        eprintln!("vyne-gui: cannot draw a line: {error}");
    }
}
