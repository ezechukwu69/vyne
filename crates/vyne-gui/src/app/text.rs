//! The lines of the text window, drawn a glyph run at a time.

use std::collections::BTreeMap;
use std::time::Instant;

use gpui::{
    App, BorderStyle, Bounds, DispatchPhase, Element, ElementId, ElementInputHandler, Entity, Font,
    GlobalElementId, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, Pixels, Point,
    ShapedLine, SharedString, TextAlign, TextRun, Window, fill, outline, point, px, quad, relative,
    rgb, size,
};

use vyne_client::Event;
use vyne_client::glide::{self, Slide};
use vyne_client::layout::{self, Row};
use vyne_client::look::{CursorLine, CursorShape, Look, Metrics, Palette};
use vyne_protocol::FontAdvances;

use super::{Editor, editor_font, installed, text_run};

mod popup;

/// How thick the mark of a change is, in pixels.
const CHANGE: f32 = 3.;
/// How much of its colour a bar or underline cursor has that is not the main one.
const OTHER_CURSORS: f32 = 0.6;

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

/// A face's family, and how its text is bold and slanted.
type FaceFont = (String, bool, Option<u16>, bool);

/// The font and size of a cell, and the families measured against it.
type Measured = ((Font, Pixels), Vec<(FaceFont, Vec<u16>)>);

/// How wide the families of faces are, measured against the editor's cell: the
/// server cannot know, and wraps and moves by what it is told.
#[derive(Default)]
pub(super) struct Advances {
    /// The font and size of the cell they are measured against.
    base: Option<(Font, Pixels)>,
    /// For space to `~`, in hundredths of that cell.
    measured: BTreeMap<FaceFont, Vec<u16>>,
}

impl Advances {
    fn has(&self, base: &(Font, Pixels), font: &FaceFont) -> bool {
        self.base.as_ref() == Some(base) && self.measured.contains_key(font)
    }

    /// Takes in what was measured, and gives all there is to tell the server.
    fn add(&mut self, base: (Font, Pixels), found: Vec<(FaceFont, Vec<u16>)>) -> Vec<FontAdvances> {
        if self.base.as_ref() != Some(&base) {
            self.measured.clear();
            self.base = Some(base);
        }
        self.measured.extend(found);
        let all = self.measured.iter();
        all.map(|((family, bold, weight, italic), advances)| FontAdvances {
            family: family.clone(),
            bold: *bold,
            weight: *weight,
            italic: *italic,
            advances: advances.clone(),
        })
        .collect()
    }
}

/// A row ready to draw.
#[derive(Clone)]
struct Drawn {
    row: Row,
    number: ShapedLine,
    sign: Option<ShapedLine>,
    /// Whether the sign is the mark of a fold, which a click toggles.
    fold: bool,
    /// The mark that stands at the edge where a note after the line's text is cut.
    ellipsis: Option<ShapedLine>,
    /// Where the mark of a change is drawn, and its colour.
    change: Option<(Bar, u32)>,
    text: Shaped,
    /// How tall the row is: the line height times its weight.
    height: Pixels,
    /// What is behind the row from one side of the window to the other.
    behind: Option<u32>,
}

/// A row's text shaped in pieces, one for each stretch of a size: a scaled face is
/// shaped at the editor's size times its scale.
#[derive(Clone)]
struct Shaped {
    pieces: Vec<Piece>,
    /// Box-drawing characters, drawn as lines: their byte, their arms and their colour.
    lines: Vec<(usize, Arms, u32)>,
}

/// How far a box-drawing character reaches left, right, up and down: 0 not at all,
/// 1 as a light line, 2 as a heavy one.
type Arms = [u8; 4];

/// The arms of a box-drawing character this draws itself, so that its lines meet the
/// next cell's and the row's above and below, whatever the font does.
fn arms(c: char) -> Option<Arms> {
    Some(match c {
        '─' | '╌' | '┄' | '┈' => [1, 1, 0, 0],
        '━' | '╍' | '┅' | '┉' | '═' => [2, 2, 0, 0],
        '│' | '╎' | '┆' | '┊' => [0, 0, 1, 1],
        '┃' | '╏' | '┇' | '┋' | '║' => [0, 0, 2, 2],
        '┌' | '╭' => [0, 1, 0, 1],
        '┐' | '╮' => [1, 0, 0, 1],
        '└' | '╰' => [0, 1, 1, 0],
        '┘' | '╯' => [1, 0, 1, 0],
        '┏' | '╔' => [0, 2, 0, 2],
        '┓' | '╗' => [2, 0, 0, 2],
        '┗' | '╚' => [0, 2, 2, 0],
        '┛' | '╝' => [2, 0, 2, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        '┣' | '╠' => [0, 2, 2, 2],
        '┫' | '╣' => [2, 0, 2, 2],
        '┳' | '╦' => [2, 2, 0, 2],
        '┻' | '╩' => [2, 2, 2, 0],
        '╋' | '╬' => [2, 2, 2, 2],
        _ => return None,
    })
}

#[derive(Clone)]
struct Piece {
    bytes: std::ops::Range<usize>,
    line: ShapedLine,
    /// Where it starts along the row.
    x: Pixels,
    scale: f32,
}

impl Shaped {
    /// The piece holding a byte, which at a boundary is the one that starts there.
    fn holding(&self, at: usize) -> Option<&Piece> {
        let after = self.pieces.partition_point(|piece| piece.bytes.start <= at);
        self.pieces.get(after.saturating_sub(1))
    }

    /// The scale of the text at a byte, which at the end of a line is the last piece's.
    fn scale_at(&self, at: usize) -> f32 {
        self.holding(at).map_or(1., |piece| piece.scale)
    }

    /// A cell at a byte: the editor's, times that scale.
    fn cell_at(&self, at: usize, cell: Pixels) -> Pixels {
        cell * self.scale_at(at)
    }

    fn x_for_index(&self, at: usize) -> Pixels {
        let Some(piece) = self.holding(at) else {
            return px(0.);
        };
        let within = at.saturating_sub(piece.bytes.start).min(piece.bytes.len());
        piece.x + piece.line.x_for_index(within)
    }

    fn closest_index_for_x(&self, x: Pixels) -> usize {
        let after = self.pieces.partition_point(|piece| piece.x <= x);
        let Some(piece) = self.pieces.get(after.saturating_sub(1)) else {
            return 0;
        };
        piece.bytes.start + piece.line.closest_index_for_x(x - piece.x)
    }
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
    composing_scale: f32,
    composing_behind: u32,
    /// The background of each face that marks something, in the rows' order.
    marks: Vec<Vec<Option<u32>>>,
    popup: Option<popup::Drawn>,
    /// Whether a surface stands at the cursor, which is placed by where it was drawn.
    surface_beside: bool,
    /// The font and size of the cell, and the families measured against it that
    /// had not been before.
    measured: Option<Measured>,
    /// Which text this is, for telling a jump of the view from a change of the text.
    buffer: u64,
    revision: u64,
    /// Whether a jump of the view slides, and whether the window was just scrolled by
    /// hand, which is not a jump.
    smooth: bool,
    quiet: bool,
}

/// What of a window was drawn: the rows that stood on it.
pub(super) struct Old {
    rows: Vec<Drawn>,
    marks: Vec<Vec<Option<u32>>>,
    /// How far the first row was moved up.
    raised: Pixels,
}

/// A text window as last drawn, which a jump of its view slides away from.
pub(super) struct Snap {
    buffer: u64,
    revision: u64,
    size: gpui::Size<Pixels>,
    now: Old,
    /// A slide going on, and the text it slides away from.
    slide: Option<(Slide, Old)>,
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
        // The font a look's family is drawn in: one not installed is the editor's.
        let family_of = |look: &Look| look.family.and_then(|index| palette.family(index));
        let font_of = |look: &Look| match family_of(look) {
            Some(family) if installed(&editor.fonts, family) => editor_font(&metrics, family),
            _ => font.clone(),
        };
        // The families drawn here, with a look of each way they are bold or slanted.
        let mut families: BTreeMap<FaceFont, Look> = BTreeMap::new();
        // Each stretch of a row of one scale, shaped at the size it is drawn at.
        let shape_row = |window: &Window, text: &str, stretches: Vec<(usize, Look)>| {
            let scale = |look: &Look| look.scale.map_or(1., |scale| f32::from(scale) / 100.);
            let flush = |window: &Window,
                         pieces: &mut Vec<Piece>,
                         runs: &mut Vec<TextRun>,
                         end: usize,
                         scale: f32| {
                let (start, x) = pieces.last().map_or((0, px(0.)), |last: &Piece| {
                    (last.bytes.end, last.x + last.line.width)
                });
                let text: SharedString = text[start..end].to_owned().into();
                let line = window
                    .text_system()
                    .shape_line(text, font_size * scale, runs, None);
                pieces.push(Piece {
                    bytes: start..end,
                    line,
                    x,
                    scale,
                });
                runs.clear();
            };
            let (mut pieces, mut runs, mut at, mut current) = (Vec::new(), Vec::new(), 0, None);
            let mut lines = Vec::new();
            for (len, look) in stretches {
                let own = scale(&look);
                if let Some(before) = current.filter(|&before| before != own) {
                    flush(window, &mut pieces, &mut runs, at, before);
                }
                current = Some(own);
                // A box-drawing character is drawn as lines, so its glyph is left clear.
                let family = font_of(&look);
                let mut plain = 0;
                for (offset, c) in text[at..at + len].char_indices() {
                    let Some(drawn) = arms(c) else { continue };
                    if offset > plain {
                        runs.push(text_run(offset - plain, &family, look));
                    }
                    let mut clear = text_run(c.len_utf8(), &family, look);
                    clear.color.a = 0.;
                    runs.push(clear);
                    lines.push((at + offset, drawn, look.foreground));
                    plain = offset + c.len_utf8();
                }
                if len > plain {
                    runs.push(text_run(len - plain, &family, look));
                }
                at += len;
            }
            if pieces.is_empty() || !runs.is_empty() {
                flush(window, &mut pieces, &mut runs, at, current.unwrap_or(1.));
            }
            Shaped { pieces, lines }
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
        // How tall each line sent is, by the faces the server and this agree on.
        let faced = shown.highlights.iter().chain(&shown.font_lock);
        let scale_of = |name: &str| palette.look([name]).scale;
        let weights = vyne_server::row_weights(shown.first_line, &shown.lines, faced, scale_of);
        let mut sent = 0;
        let rows: Vec<Drawn> = laid
            .into_iter()
            .map(|row| {
                // Rows of notes are among those of lines, and as tall as the base.
                let weight = match row.origin {
                    Some(_) => {
                        sent += 1;
                        weights.get(sent - 1).copied()
                    }
                    None => None,
                };
                let height = px(metrics.line_height) * (f32::from(weight.unwrap_or(100)) / 100.);
                let mut at = 0;
                // Only the main cursor's block is filled.
                let mut under = row.clone();
                under.cursors.retain(|cursor| covered && cursor.primary);
                let stretches: Vec<(usize, Look)> = layout::segments(&under)
                    .into_iter()
                    .map(|segment| {
                        let mut look = palette.look(segment.faces);
                        // A note is not underlined as the text it is about is.
                        look.underline &= row.note.is_none_or(|from| at < from);
                        at += segment.len;
                        if let Some(family) = family_of(&look) {
                            let of = (family.to_owned(), look.bold, look.weight, look.italic);
                            families.entry(of).or_insert(look);
                        }
                        (segment.len, look)
                    })
                    .collect();
                let text = shape_row(window, &row.text, stretches);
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
                let fold = area
                    .sign(&row)
                    .is_some_and(|sign| sign.face == vyne_client::layout::FOLD_MARKER);
                let ellipsis = row.trailing().map(|_| {
                    let face = row.marks.last().map_or("subtle", |mark| mark.face.as_str());
                    let look = Look {
                        underline: false,
                        ..palette.look([face])
                    };
                    let runs = [text_run('…'.len_utf8(), &font, look)];
                    shape(window, "…".into(), &runs)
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
                    height,
                    row,
                    number,
                    sign,
                    fold,
                    ellipsis,
                    change,
                    text,
                }
            })
            .collect();
        let base = (font.clone(), font_size);
        let unmeasured = families
            .into_iter()
            .filter(|(of, _)| !editor.advances.has(&base, of));
        let found: Vec<(FaceFont, Vec<u16>)> = unmeasured
            .map(|(of, look)| {
                let font = font_of(&look);
                let widths = (' '..='~').map(|character| {
                    let run = text_run(1, &font, look);
                    let width = shape(window, character.to_string().into(), &[run]).width;
                    (width / cell * 100.).round().clamp(0., 1000.) as u16
                });
                (of, widths.collect())
            })
            .collect();
        let measured = (!found.is_empty()).then_some((base, found));
        // Far enough that the primary cursor ends within the width.
        let reach = rows.iter().find_map(|drawn| {
            let cursor = drawn.row.cursors.iter().find(|cursor| cursor.primary)?;
            let start = drawn.text.x_for_index(cursor.range.start);
            let width = (drawn.text.x_for_index(cursor.range.end) - start)
                .max(drawn.text.cell_at(cursor.range.end, cell));
            Some(start + width)
        });
        let width = (bounds.size.width - gutter).max(cell);
        let shift = reach.map_or(px(0.), |reach| (reach - width).max(px(0.)));
        // What is composed is of the size of the text at the cursor.
        let composing_scale = rows
            .iter()
            .find_map(|drawn| {
                let cursor = drawn.row.cursors.iter().find(|cursor| cursor.primary)?;
                Some(drawn.text.holding(cursor.range.start)?.scale)
            })
            .unwrap_or(1.);
        let composing = area.composing.map(|composing| {
            let look = Look {
                underline: true,
                ..plain
            };
            let text: SharedString = composing.to_owned().into();
            let runs = [text_run(text.len(), &font, look)];
            window
                .text_system()
                .shape_line(text, font_size * composing_scale, &runs, None)
        });
        let raised = px(metrics.line_height) * (f32::from(shown.offset) / 65_536.);
        let surface_beside = shown
            .popup
            .as_ref()
            .is_some_and(|popup| popup.surface.is_some());
        let popup = shown
            .popup
            .as_ref()
            .filter(|popup| popup.surface.is_none())
            .map(|popup| popup::prepare(popup, palette, &metrics, &font, cell, window));
        let quiet = editor.quiet(Instant::now());
        Some(Prepared {
            buffer: shown.buffer,
            revision: shown.revision,
            smooth: metrics.smooth_scrolling && !cx.reduce_motion(),
            quiet,
            measured,
            popup,
            surface_beside,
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
            composing_scale,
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
        let began = Instant::now();
        let mut prepared = self.prepare(bounds, window, cx)?;
        let spent = began.elapsed().as_micros();
        let measured = prepared.measured.take();
        // One column is left for a cursor after the last character of a row.
        let across = (bounds.size.width - prepared.gutter) / prepared.cell;
        let columns = (across.floor() as u32).saturating_sub(1).max(1);
        let id = self.1;
        // Beside the text: its margin and line numbers, and the cursor's column.
        // Rounded up, so that a width asked for in columns shows no fewer.
        let margin = (prepared.gutter / prepared.cell).ceil() as u32 + 1;
        let room = (window.viewport_size().width / prepared.cell).floor() as u32;
        self.0.update(cx, |editor, _| {
            if let Some(frames) = &mut editor.frames {
                frames.prepare += spent;
            }
            let now = Instant::now();
            editor.frontend.handle(Event::Width(room), now);
            let event = Event::Columns(id, columns, margin);
            editor.frontend.handle(event, now);
            if let Some((base, found)) = measured {
                let all = editor.advances.add(base, found);
                editor.frontend.handle(Event::Advances(all), now);
            }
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
        let began = Instant::now();
        if prepared.focused {
            let focus = self.0.read(cx).focus.clone();
            window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        }
        let base = px(prepared.metrics.line_height);
        let cell = prepared.cell;
        let left = bounds.left() + prepared.gutter;
        let text_bounds = Bounds::from_corners(
            point(left, bounds.top()),
            point(bounds.right(), bounds.bottom()),
        );
        let mut cursor_at = None;
        let now = Instant::now();
        let id = self.1;
        let key = (prepared.buffer, prepared.revision, bounds.size);
        let before = self.0.update(cx, |editor, _| editor.slides.remove(&id));
        // A jump of the view, not of the text and not by hand, slides: the old rows move
        // out as the new move in.
        let mut sliding = None;
        if let Some(before) = before
            && prepared.smooth
            && !prepared.quiet
            && (before.buffer, before.revision, before.size) == key
        {
            let heights = |rows: &[Drawn]| -> Vec<(u64, f32)> {
                let rows = rows.iter();
                rows.map(|drawn| (drawn.row.number, f32::from(drawn.height)))
                    .collect()
            };
            let by = glide::moved(
                &heights(&before.now.rows),
                f32::from(before.now.raised),
                &heights(&prepared.rows),
                f32::from(prepared.raised),
                f32::from(bounds.size.height),
            );
            let going = before.slide.filter(|(slide, _)| !slide.done(now));
            sliding = if by.abs() >= 0.5 {
                let slide = Slide::new(by, going.map(|(slide, _)| slide), now);
                Some((slide, before.now))
            } else {
                going
            };
        }
        // What is drawn: the text sliding out, if there is some, then the text itself.
        let mut passes = Vec::new();
        let mut gone = 0..=0;
        if let Some((slide, old)) = &sliding {
            let first = prepared.rows.first().map_or(0, |drawn| drawn.row.number);
            let last = prepared.rows.last().map_or(0, |drawn| drawn.row.number);
            gone = first..=last;
            let at = bounds.top() - old.raised + px(slide.old_at(now));
            passes.push((&old.rows, &old.marks, at, false));
        }
        let moved = sliding.as_ref().map_or(0., |(slide, _)| slide.new_at(now));
        let at = bounds.top() - prepared.raised + px(moved);
        passes.push((&prepared.rows, &prepared.marks, at, true));
        if sliding.is_some() {
            window.request_animation_frame();
        }
        let mask = gpui::ContentMask { bounds };
        window.with_content_mask(Some(mask), |window| {
            for (list, marks_list, origin, live) in passes {
                // Rows follow one another by their own heights.
                let mut next = origin;
                let tops = list.iter().map(|drawn| {
                    let top = next;
                    next += drawn.height;
                    top
                });
                let tops: Vec<Pixels> = tops.collect();
                // Rows of a card, next to each other, are one box with a border and rounded corners,
                // from the first text to a cell past the longest row.
                let carded = |drawn: &Drawn| drawn.row.filled().is_some_and(layout::is_card);
                let mut cards: Vec<(Bounds<Pixels>, u32)> = Vec::new();
                let mut index = 0;
                while index < list.len() {
                    if !carded(&list[index]) {
                        index += 1;
                        continue;
                    }
                    let mut end = index;
                    while end < list.len() && carded(&list[end]) {
                        end += 1;
                    }
                    let run = &list[index..end];
                    let lead =
                        |drawn: &Drawn| drawn.row.text.len() - drawn.row.text.trim_start().len();
                    let indent = run.iter().map(lead).min().unwrap_or(0).saturating_sub(1);
                    let right = run
                        .iter()
                        .map(|drawn| drawn.text.x_for_index(drawn.row.text.len()))
                        .fold(px(0.), |a, b| if b > a { b } else { a });
                    let from = left - prepared.shift + cell * indent as f32;
                    let top = tops[index] + px(2.);
                    let bottom = tops[end - 1] + run[run.len() - 1].height - px(2.);
                    let fill = run[0].behind.unwrap_or(0);
                    let width = (left - prepared.shift + right + cell - from).max(cell);
                    cards.push((
                        Bounds::new(point(from, top), size(width, bottom - top)),
                        fill,
                    ));
                    index = end;
                }
                for (card, fill) in cards {
                    window.paint_quad(quad(
                        card,
                        px(6.),
                        rgb(fill),
                        px(1.),
                        rgb(prepared.guide),
                        BorderStyle::Solid,
                    ));
                }
                let drawn_rows = list.iter().zip(marks_list).zip(tops);
                for (index, ((drawn, marks), top)) in drawn_rows.enumerate() {
                    if !live && gone.contains(&drawn.row.number) {
                        continue;
                    }
                    // Rows moved wholly out of the window, as in a slide, draw nothing.
                    if top + drawn.height <= bounds.top() || top >= bounds.bottom() {
                        continue;
                    }
                    // A panel over the foot of the window leaves a part of a row: it is not
                    // drawn, but for a view that is between rows by scrolling.
                    if prepared.raised == px(0.) && top + drawn.height > bounds.bottom() + px(1.) {
                        continue;
                    }
                    let height = drawn.height;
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
                    if let Some(behind) = drawn.behind.filter(|_| !carded(drawn)) {
                        let across =
                            Bounds::new(point(bounds.left(), top), size(bounds.size.width, height));
                        window.paint_quad(fill(across, rgb(behind)));
                    }
                    // Numbers and signs are of the editor's size, on the row's baseline.
                    let low = top + height - base;
                    let number = point(bounds.left() + prepared.indent, low);
                    paint_line(&drawn.number, number, base, window, cx);
                    if let Some(sign) = &drawn.sign {
                        let beside = point(bounds.left() + prepared.margin, low);
                        paint_line(sign, beside, base, window, cx);
                        if drawn.fold && live {
                            let hit = Bounds::new(beside, size(cell * 2., height));
                            let (editor, id, line) = (self.0.clone(), self.1, drawn.row.number);
                            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                                let left = event.button == MouseButton::Left;
                                if phase == DispatchPhase::Bubble
                                    && left
                                    && hit.contains(&event.position)
                                {
                                    editor.update(cx, |editor, cx| {
                                        editor.happened(Event::Fold { window: id, line }, cx);
                                    });
                                    cx.stop_propagation();
                                }
                            });
                        }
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
                            let broken = match mark.line_break {
                                true => drawn.text.cell_at(mark.range.end, cell),
                                false => px(0.),
                            };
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
                                let lit = live
                                    && lit.is_some_and(|(of, rows)| {
                                        *of == column && rows.contains(&index)
                                    });
                                // shortcut: in the colour of subtle text, until a theme
                                // asks for a face of its own.
                                let colour = if lit { prepared.subtle } else { prepared.guide };
                                window.paint_quad(fill(line, rgb(colour)));
                            }
                        }
                        if prepared.metrics.whitespace {
                            for &(at, tab) in &drawn.row.blanks {
                                // Of the cell and the middle of the text at the mark.
                                let scale = drawn.text.scale_at(at);
                                let cell = cell * scale;
                                let middle = top + height - base * scale / 2.;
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
                                true => start + drawn.text.cell_at(cursor.range.start, cell),
                                false => x(cursor.range.end),
                            };
                            let colour = rgb(prepared.cursor);
                            // Beside the main cursor the others are faint, or hollow.
                            let mut colour = colour;
                            if prepared.active && !cursor.primary {
                                colour.a = OTHER_CURSORS;
                            }
                            // A window without the keyboard shows where the cursor is, hollow.
                            let quad = match (prepared.active, prepared.shape) {
                                (false, _) => {
                                    outline(block(start, end), colour, BorderStyle::Solid)
                                }
                                (true, CursorShape::Block) if !cursor.primary => outline(
                                    block(start, end),
                                    rgb(prepared.cursor),
                                    BorderStyle::Solid,
                                ),
                                (true, CursorShape::Block) => fill(block(start, end), colour),
                                (true, CursorShape::Bar) => {
                                    fill(block(start, start + px(LINE)), colour)
                                }
                                (true, CursorShape::Underline) => {
                                    let from = point(start, top + height - px(LINE));
                                    let to = point(end, top + height);
                                    fill(Bounds::from_corners(from, to), colour)
                                }
                            };
                            if !prepared.unlit {
                                window.paint_quad(quad);
                            }
                            if cursor.primary && live {
                                cursor_at = Some(block(start, end));
                            }
                        }
                        let origin = point(left - prepared.shift, top);
                        for piece in &drawn.text.pieces {
                            // Pieces of every size stand on the row's baseline.
                            let tall = base * piece.scale;
                            let at = point(origin.x + piece.x, top + height - tall);
                            paint_line(&piece.line, at, tall, window, cx);
                        }
                        // A note cut at the edge ends in a mark that says so.
                        if let (Some(from), Some(dots)) = (drawn.row.trailing(), &drawn.ellipsis) {
                            let right = text_bounds.right();
                            if x(drawn.row.text.len()) > right && x(from) < right {
                                let back = match (drawn.behind, drawn.row.current) {
                                    (Some(behind), _) => behind,
                                    (None, true) => prepared.current_line,
                                    (None, false) => prepared.composing_behind,
                                };
                                let cut = Bounds::from_corners(
                                    point(right - cell, top),
                                    point(right, top + height),
                                );
                                window.paint_quad(fill(cut, rgb(back)));
                                let at = point(right - cell, top + height - base);
                                paint_line(dots, at, base, window, cx);
                            }
                        }
                        for &(at, arms, colour) in &drawn.text.lines {
                            // From the row's top to its bottom and across its whole cell, so
                            // that rows and cells next to it carry the line on.
                            let (left, right) = (x(at), x(at + '─'.len_utf8()));
                            let (cx_, cy) = (
                                px(f32::from((left + right) / 2.).floor()),
                                px(f32::from(top + height / 2.).floor()),
                            );
                            let thick = |weight: u8| px(f32::from(weight));
                            let [l, r, u, d] = arms;
                            let hold = thick(l.max(r).max(u).max(d)) / 2.;
                            let hold = px(f32::from(hold).floor());
                            let bar = |from: Point<Pixels>, to: Point<Pixels>| {
                                fill(Bounds::from_corners(from, to), rgb(colour))
                            };
                            let bottom = top + height;
                            let reach = [
                                (
                                    l,
                                    point(left, cy - thick(l) / 2.),
                                    point(cx_ + hold + px(1.), cy + thick(l) / 2.),
                                ),
                                (
                                    r,
                                    point(cx_ - hold, cy - thick(r) / 2.),
                                    point(right, cy + thick(r) / 2.),
                                ),
                                (
                                    u,
                                    point(cx_ - thick(u) / 2., top),
                                    point(cx_ + thick(u) / 2., cy + hold + px(1.)),
                                ),
                                (
                                    d,
                                    point(cx_ - thick(d) / 2., cy - hold),
                                    point(cx_ + thick(d) / 2., bottom),
                                ),
                            ];
                            for (weight, from, to) in reach {
                                if weight > 0 {
                                    window.paint_quad(bar(from, to));
                                }
                            }
                        }
                        // A click in the row puts the cursor at the character under it. It is
                        // listened for before what is offered on the row, which goes first.
                        if live && drawn.row.column_at(0).is_some() {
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
                                // A right click puts the cursor there too, then opens the menu
                                // of what is there, as a terminal client does.
                                let menu = event.button == MouseButton::Right;
                                if phase == DispatchPhase::Bubble
                                    && (menu || event.button == MouseButton::Left)
                                    && hit.contains(&event.position)
                                {
                                    let byte =
                                        text.closest_index_for_x(event.position.x - origin.x);
                                    // A right click in a selection leaves it, for the menu to
                                    // act on.
                                    let mut marks = row.marks.iter();
                                    let selected = menu
                                        && marks.any(|mark| {
                                            mark.face == layout::SELECTION
                                                && mark.range.contains(&byte)
                                        });
                                    if let Some(column) = row.column_at(byte) {
                                        editor.update(cx, |editor, cx| {
                                            if !selected {
                                                editor.happened(
                                                    Event::Click {
                                                        window: id,
                                                        line: row.number,
                                                        column,
                                                        add: event.modifiers.alt && !menu,
                                                    },
                                                    cx,
                                                );
                                            }
                                            if menu {
                                                editor.happened(Event::ContextMenu, cx);
                                            }
                                        });
                                        if menu {
                                            cx.stop_propagation();
                                        }
                                    }
                                }
                            });
                        }
                        let marks = drawn.row.marks.iter();
                        let clicked = [layout::LENS, layout::HEADING, layout::PLACE];
                        let marks = marks.filter(|mark| clicked.contains(&mark.face.as_str()));
                        // What a plugin put above the line with a command is clicked as a lens is.
                        let ranges = marks.map(|mark| &mark.range).chain(&drawn.row.clicks);
                        let ranges = ranges.filter(|_| live);
                        for range in ranges {
                            let offered = block(x(range.start), x(range.end));
                            let hit = offered.intersect(&text_bounds);
                            let (editor, id) = (self.0.clone(), self.1);
                            let line = drawn.row.number;
                            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                                let left = event.button == MouseButton::Left;
                                if phase == DispatchPhase::Bubble
                                    && left
                                    && hit.contains(&event.position)
                                {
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
            }
        });
        if let (Some(composing), Some(at)) = (&prepared.composing, cursor_at) {
            // On the baseline of the row, at the size of the text it is typed in.
            let tall = base * prepared.composing_scale;
            let low = point(at.origin.x, at.origin.y + at.size.height - tall);
            let behind = Bounds::new(low, size(composing.width, tall));
            window.paint_quad(fill(behind, rgb(prepared.composing_behind)));
            paint_line(composing, low, tall, window, cx);
        }
        // An input method's own text is not to be covered.
        if let (Some(popup), Some(at), None) = (&prepared.popup, cursor_at, &prepared.composing) {
            popup.paint(at, cell, &prepared.metrics, bounds, window, cx);
        }
        let rows = prepared.rows.len();
        let now_drawn = Old {
            rows: prepared.rows,
            marks: prepared.marks,
            raised: prepared.raised,
        };
        let snap = Snap {
            buffer: key.0,
            revision: key.1,
            size: key.2,
            now: now_drawn,
            slide: sliding,
        };
        self.0
            .update(cx, |editor, _| editor.slides.insert(id, snap));
        if prepared.focused {
            // A surface beside the cursor was placed before this was drawn: once more,
            // if the cursor has moved since.
            if prepared.surface_beside && self.0.read(cx).cursor != cursor_at {
                let editor = self.0.clone();
                window.on_next_frame(move |_, cx| editor.update(cx, |_, cx| cx.notify()));
            }
            self.0.update(cx, |editor, _| {
                editor.cursor = cursor_at;
                editor.painted(began.elapsed(), rows);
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
