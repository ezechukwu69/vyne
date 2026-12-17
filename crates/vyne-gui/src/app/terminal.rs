//! A terminal's screen, drawn a run of cells at a time in the editor's font: see
//! `docs/design/terminal.md`. The rows and columns are those of the window; the server
//! gives the program that size.

use gpui::{
    App, BorderStyle, Bounds, DispatchPhase, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, TextAlign, Window, fill, outline, point, px, relative, rgb,
    size,
};

use vyne_client::Event;
use vyne_client::look::{CursorShape, Look, Palette};
use vyne_client::term;
use vyne_protocol::MouseAction;

use super::{Editor, editor_font, text_run};

/// The terminal of a window.
pub(super) struct TerminalArea(pub(super) Entity<Editor>, pub(super) u64);

/// A piece of a row, shaped, with what is behind it.
struct Piece {
    row: u16,
    col: u16,
    cells: usize,
    background: Option<u32>,
    text: gpui::ShapedLine,
}

pub(super) struct Prepared {
    pieces: Vec<Piece>,
    cell: Pixels,
    line: Pixels,
    /// The rows of the screen above the first one drawn.
    lift: usize,
    rows: u16,
    base: u32,
    selection: u32,
    /// The cells selected in each row: from the first to past the last.
    selected: Vec<Option<(u16, u16)>>,
    label: Option<gpui::ShapedLine>,
    ended: Option<gpui::ShapedLine>,
    cursor: Option<(u16, u16, u8)>,
    cursor_colour: u32,
    /// Whether the cursor is copy mode's, which lets the character under it show.
    copying: bool,
    focused: bool,
    active: bool,
    /// What the program asked of the mouse: 0 none, 1 clicks, 2 drags, 3 all motion.
    mouse: u8,
}

impl TerminalArea {
    fn prepare(&self, window: &mut Window, cx: &App) -> Option<Prepared> {
        let editor = self.0.read(cx);
        let area = editor.frontend.text(self.1)?;
        let shown = area.window;
        let screen = shown.terminal.as_deref()?;
        let palette = Palette::new(&editor.frontend.model().style, editor.dark(window));
        let metrics = editor.metrics(palette).0.in_window(&shown.settings);
        let font = editor_font(&metrics, &metrics.font);
        let font_size = px(metrics.font_size);
        let shape = |window: &Window, text: SharedString, runs: &[gpui::TextRun]| {
            window.text_system().shape_line(text, font_size, runs, None)
        };
        let plain = palette.look([]);
        let cell = shape(window, "0".into(), &[text_run(1, &font, plain)]).width;
        let lift = term::lifted(screen);
        let mut pieces = Vec::new();
        for piece in term::pieces(screen) {
            let run = &piece.run;
            let looked = term::looks(&palette, run);
            let look = Look {
                foreground: looked.foreground,
                bold: looked.bold,
                italic: looked.italic,
                underline: looked.underline || piece.link,
                strikethrough: looked.strike,
                ..plain
            };
            let text = if looked.hidden {
                " ".repeat(run.text.chars().count())
            } else {
                run.text.clone()
            };
            let cells = text.chars().count();
            let runs = [text_run(text.len(), &font, look)];
            pieces.push(Piece {
                row: run.row,
                col: run.col,
                cells,
                background: looked.background,
                text: shape(window, text.into(), &runs),
            });
        }
        let muted = Look {
            foreground: palette.foreground("muted"),
            ..plain
        };
        let label = term::state(screen).map(|label| {
            let runs = [text_run(label.len(), &font, muted)];
            shape(window, label.into(), &runs)
        });
        let ended = screen.ended.as_ref().map(|why| {
            let line = format!("{why} — q closes, r runs it again");
            let tone = Look {
                foreground: palette.foreground(if screen.failed { "error" } else { "success" }),
                ..plain
            };
            let runs = [text_run(line.len(), &font, tone)];
            shape(window, line.into(), &runs)
        });
        let focused = shown.focused;
        Some(Prepared {
            pieces,
            cell,
            line: px(metrics.line_height),
            lift,
            rows: screen.rows,
            base: palette
                .own_background("term-background")
                .unwrap_or_else(|| palette.base()),
            selection: palette.background(vyne_client::layout::SELECTION),
            selected: (0..screen.rows)
                .map(|row| term::selected(screen, row))
                .collect(),
            label,
            ended,
            cursor: screen.cursor.map(|(col, row)| (col, row, screen.shape)),
            copying: screen.copy.is_some(),
            cursor_colour: palette
                .own_background("term-cursor")
                .unwrap_or_else(|| palette.background(vyne_client::layout::CURSOR)),
            focused,
            active: focused && editor.active(window),
            mouse: screen.mouse,
        })
    }
}

/// The bounds the program's cells are drawn in: a cell's width in from each side, so
/// that text does not touch the window's edge.
fn inset(bounds: Bounds<Pixels>, cell: Pixels) -> Bounds<Pixels> {
    let width = (bounds.size.width - cell * 2.).max(cell);
    Bounds::new(
        point(bounds.left() + cell, bounds.top()),
        size(width, bounds.size.height),
    )
}

impl Element for TerminalArea {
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
        let prepared = self.prepare(window, cx)?;
        let bounds = inset(bounds, prepared.cell);
        // The program is given as many columns as fit; the rows are the window's.
        let columns = ((bounds.size.width / prepared.cell).floor() as u32).max(1);
        let id = self.1;
        self.0.update(cx, |editor, _| {
            let now = std::time::Instant::now();
            let room = (window.viewport_size().width / prepared.cell).floor() as u32;
            editor.frontend.handle(Event::Width(room), now);
            editor.frontend.handle(Event::Columns(id, columns, 0), now);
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
        let (cell, line) = (prepared.cell, prepared.line);
        window.paint_quad(fill(bounds, rgb(prepared.base)));
        let bounds = inset(bounds, cell);
        let lifted = |row: u16| usize::from(row).checked_sub(prepared.lift);
        let at = |row: usize, col: u16| {
            point(
                bounds.left() + cell * f32::from(col),
                bounds.top() + line * row as f32,
            )
        };
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for (row, span) in prepared.selected.iter().enumerate() {
                if let (Some((from, to)), Some(row)) = (span, lifted(row as u16)) {
                    let across =
                        Bounds::new(at(row, *from), size(cell * f32::from(to - from), line));
                    window.paint_quad(fill(across, rgb(prepared.selection)));
                }
            }
            for piece in &prepared.pieces {
                let Some(row) = lifted(piece.row) else {
                    continue;
                };
                let origin = at(row, piece.col);
                if let Some(behind) = piece.background {
                    let block = Bounds::new(origin, size(cell * piece.cells as f32, line));
                    window.paint_quad(fill(block, rgb(behind)));
                }
                // A line that cannot be painted, such as for want of a glyph, leaves a gap.
                if let Err(error) =
                    piece
                        .text
                        .paint(origin, line, TextAlign::Left, None, window, cx)
                {
                    eprintln!("vyne-gui: cannot draw a terminal line: {error}");
                }
            }
            if let Some((col, row, shape)) = prepared.cursor
                && let Some(row) = lifted(row)
            {
                let origin = at(row, col);
                let block = Bounds::new(origin, size(cell, line));
                let colour = rgb(prepared.cursor_colour);
                let shape = match shape {
                    1 => CursorShape::Bar,
                    2 => CursorShape::Underline,
                    _ => CursorShape::Block,
                };
                let quad = match (prepared.active, shape) {
                    (false, _) => outline(block, colour, BorderStyle::Solid),
                    (true, CursorShape::Block) if prepared.copying => {
                        fill(block, colour.opacity(0.6))
                    }
                    (true, CursorShape::Block) => fill(block, colour),
                    (true, CursorShape::Bar) => {
                        fill(Bounds::new(origin, size(px(2.), line)), colour)
                    }
                    (true, CursorShape::Underline) => fill(
                        Bounds::new(
                            point(origin.x, origin.y + line - px(2.)),
                            size(cell, px(2.)),
                        ),
                        colour,
                    ),
                };
                window.paint_quad(quad);
            }
            if let Some(label) = &prepared.label {
                let origin = point(bounds.right() - label.width, bounds.top());
                let _ = label.paint(origin, line, TextAlign::Left, None, window, cx);
            }
            if let Some(ended) = &prepared.ended {
                let y = bounds.top() + line * f32::from(prepared.rows.saturating_sub(1));
                let across = Bounds::new(point(bounds.left(), y), size(bounds.size.width, line));
                window.paint_quad(fill(across, rgb(prepared.base)));
                let _ = ended.paint(
                    point(bounds.left(), y),
                    line,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        });
        let (editor, id, lift, mouse) = (self.0.clone(), self.1, prepared.lift, prepared.mouse);
        let place = move |at: gpui::Point<Pixels>| {
            let (x, y) = (at.x - bounds.left(), at.y - bounds.top());
            (
                (x / cell).floor().max(0.) as u64,
                (y / line).floor().max(0.) as u64 + lift as u64,
            )
        };
        let told = editor.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && bounds.contains(&event.position)
            {
                let (col, row) = place(event.position);
                told.update(cx, |editor, cx| {
                    editor.happened(
                        Event::Click {
                            window: id,
                            line: row,
                            column: col,
                            add: false,
                        },
                        cx,
                    );
                });
                cx.stop_propagation();
            }
        });
        // Drags, the release and moves go to a program that asked for the mouse.
        if mouse == 0 {
            return;
        }
        let told = editor.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && bounds.contains(&event.position)
            {
                let (column, line) = place(event.position);
                let action = MouseAction::Release;
                told.update(cx, |editor, cx| {
                    editor.happened(
                        Event::Mouse {
                            window: id,
                            line,
                            column,
                            action,
                        },
                        cx,
                    )
                });
            }
        });
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            let action = match event.pressed_button {
                Some(MouseButton::Left) if mouse >= 2 => MouseAction::Drag,
                None if mouse == 3 => MouseAction::Motion,
                _ => return,
            };
            if phase == DispatchPhase::Bubble && bounds.contains(&event.position) {
                let (column, line) = place(event.position);
                editor.update(cx, |editor, cx| {
                    editor.happened(
                        Event::Mouse {
                            window: id,
                            line,
                            column,
                            action,
                        },
                        cx,
                    )
                });
            }
        });
    }
}
