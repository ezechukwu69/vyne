//! A surface in the window: the boxes `vyne_client::surface` places, drawn with the
//! pieces GPUI has. A canvas is painted natively, with paths and quads, in the colours
//! of its faces; nothing is rasterised.

use gpui::{
    AnyElement, BorderStyle, Bounds, Entity, FontWeight, MouseButton, PathBuilder, Pixels, Point,
    SharedString, Window, canvas, div, fill, point, prelude::*, px, quad, rgb, size, svg,
};
use vyne_client::canvas::{Canvas, Shape};
use vyne_client::look::Look;
use vyne_client::surface::{self, Border, Paint, Placed, Span};

use super::browser::Pages;
use super::panels::Drawing;

/// Columns are counted by characters: the window's font has no table of wide ones.
fn count(text: &str) -> usize {
    text.chars().count()
}

/// Where a click on a control goes: the editor, and the window the surface is shown in.
pub(super) struct Clicks<'a> {
    pub editor: &'a Entity<super::Editor>,
    pub window: u64,
}

/// The surface, `columns` by `rows` cells.
pub(super) fn draw(
    drawing: &Drawing<'_>,
    pages: &Pages,
    shown: &vyne_protocol::Surface,
    columns: u32,
    rows: u32,
    clicks: Clicks<'_>,
) -> AnyElement {
    let line = px(drawing.metrics.line_height);
    let placed = surface::layout(&shown.root, columns, rows, count);
    // A flat row of a list is a quarter of a line taller than its cell, as the design's lists
    // are, with what is below it moved down; only as much as the room left under the content
    // has space for, so that nothing is pushed out of the surface.
    let is_flat = |one: &Placed| matches!(one.paint, Paint::Control { flat: true, .. });
    let mut flat_rows: Vec<u32> = placed
        .iter()
        .filter(|one| is_flat(one))
        .map(|one| one.y)
        .collect();
    flat_rows.sort_unstable();
    flat_rows.dedup();
    let used = placed
        .iter()
        .map(|one| one.y + one.height)
        .max()
        .unwrap_or(0);
    let spare = (rows.saturating_sub(used)) as f32 * line;
    let pad = (line * 0.25).min(spare / flat_rows.len().max(1) as f32);
    let pieces: Vec<AnyElement> = placed
        .into_iter()
        .map(|one| {
            let shift = pad * flat_rows.iter().filter(|&&row| row < one.y).count() as f32;
            let flat = is_flat(&one);
            let control = match &one.paint {
                Paint::Control { element, .. } => Some(*element),
                _ => None,
            };
            let (cell, line) = (drawing.cell, px(drawing.metrics.line_height));
            let (x, y) = (cell * one.x as f32, line * one.y as f32 + shift);
            let (w, h) = (cell * one.width as f32, line * one.height as f32);
            let h = if flat { h + pad } else { h };
            let drawn = piece(drawing, pages, shown, one, pad);
            let drawn = div()
                .absolute()
                .left(px(0.))
                .top(shift)
                .size_full()
                .child(drawn)
                .into_any_element();
            let Some(element) = control else {
                return drawn;
            };
            // Over the control, a click sends what RET on it would: the server presses
            // a button, link or toggle, and gives a field or choice the keyboard.
            let (editor, window, surface) = (clicks.editor.clone(), clicks.window, shown.id);
            let target = div()
                .absolute()
                .left(x)
                .top(y)
                .w(w)
                .h(h)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    editor.update(cx, |editor, _| {
                        editor.frontend.send(vyne_protocol::Request::Ui {
                            window,
                            target: vyne_protocol::UiTarget::Element { surface, element },
                            event: "activate".to_owned(),
                            value: None,
                        });
                    });
                    cx.stop_propagation();
                });
            div().child(drawn).child(target).into_any_element()
        })
        .collect();
    div()
        .relative()
        .w(drawing.cell * columns as f32)
        .h(line * rows as f32)
        .overflow_hidden()
        .children(pieces)
        .into_any_element()
}

fn piece(
    drawing: &Drawing<'_>,
    pages: &Pages,
    shown: &vyne_protocol::Surface,
    one: Placed,
    pad: Pixels,
) -> AnyElement {
    let (cell, line) = (drawing.cell, px(drawing.metrics.line_height));
    let palette = drawing.palette;
    let (x, y) = (cell * one.x as f32, line * one.y as f32);
    let (w, h) = (cell * one.width as f32, line * one.height as f32);
    let spot = || div().absolute().left(x).top(y);
    match one.paint {
        // Lines broken as the layout counted them, not left to the font's own measure.
        Paint::Text(spans) if one.height > 1 && spans.len() == 1 && spans[0].icon.is_none() => {
            let span = &spans[0];
            spot()
                .w(w)
                .h(h)
                .overflow_hidden()
                .flex()
                .flex_col()
                .children(
                    surface::wrapped(&span.text, one.width as usize, count)
                        .into_iter()
                        .map(|line| {
                            let line = Span {
                                text: line,
                                ..span.clone()
                            };
                            div()
                                .h(line_height(drawing))
                                .whitespace_nowrap()
                                .child(words(drawing, line))
                        }),
                )
                .into_any_element()
        }
        Paint::Text(spans) => {
            // A line too long for its box ends in an ellipsis, as the terminal draws it: cut
            // by its characters, and its last span cut again where the font draws a glyph
            // (such as ⎇) wider than the cell it was counted as.
            let one_line = one.height <= 1;
            let spans = if one_line {
                surface::fitted(&spans, one.width as usize, count)
            } else {
                spans
            };
            let last = spans.len().saturating_sub(1);
            spot()
                .w(w)
                .h(h)
                .overflow_hidden()
                .flex()
                .items_center()
                .when(one_line, |text| text.whitespace_nowrap())
                // With rows to wrap into, a span may be no wider than the box, so its words wrap.
                .when(!one_line, |text| text.flex_wrap())
                .children(spans.into_iter().enumerate().map(|(n, span)| {
                    // Not a chip or a key cap: their padding is drawn past their cells by design.
                    let cut = one_line
                        && n == last
                        && !span.face.contains("chip")
                        && !span.face.contains("keycap");
                    div()
                        .when(!one_line, |span| span.min_w(px(0.)))
                        .when(one_line && !cut, |span| span.flex_none())
                        .when(cut, |span| span.min_w(px(0.)).truncate())
                        .child(words(drawing, span))
                }))
                .into_any_element()
        }
        Paint::Frame {
            title,
            border,
            face,
            background,
        } => {
            let ground = (!background.is_empty()).then(|| {
                spot()
                    .top(y)
                    .w(w)
                    .h(h)
                    .bg(rgb(palette.background(&background)))
            });
            if border == Border::None {
                return div().children(ground).into_any_element();
            }
            let colour = rgb(palette.foreground(if face.is_empty() { "ui-border" } else { &face }));
            let card = palette.background("ui-card");
            // The line runs along the middle of the top and bottom rows, so that the
            // title sits on it.
            let frame = spot()
                .top(y + line / 2.)
                .w(w)
                .h((h - line).max(px(1.)))
                .border_1()
                .border_color(colour)
                // A rounded frame is a card, as the design has them: a little raised.
                .when(border == Border::Rounded, |frame| {
                    frame.rounded(px(6.)).bg(rgb(card))
                });
            let title = (!title.is_empty()).then(|| {
                spot()
                    .left(x + cell * 2.)
                    .px(px(4.))
                    .bg(rgb(if border == Border::Rounded {
                        card
                    } else {
                        palette.base()
                    }))
                    // A title is read, so it is in muted text, not the faint border.
                    .text_color(rgb(palette.foreground("ui-title")))
                    .child(SharedString::from(title))
            });
            div()
                .children(ground)
                .child(frame)
                .children(title)
                .into_any_element()
        }
        Paint::Rule { across } => {
            let colour = rgb(palette.foreground("ui-border"));
            if across {
                spot()
                    .top(y + line / 2.)
                    .w(w)
                    .h(px(1.))
                    .bg(colour)
                    .into_any_element()
            } else {
                spot()
                    .left(x + cell / 2.)
                    .w(px(1.))
                    .h(h)
                    .bg(colour)
                    .into_any_element()
            }
        }
        Paint::Canvas(Ok(drawn)) => picture(drawing, &drawn, Bounds::new(point(x, y), size(w, h))),
        Paint::Image {
            path,
            label,
            caption,
            zoom,
        } => {
            match vyne_client::image::probe(std::path::Path::new(&path)) {
                // GPUI decodes the file; it was checked against the limits first.
                Ok(info) => {
                    // A picture file's size and format, on a line under it.
                    let line = px(drawing.metrics.line_height);
                    let below = if caption { line * 2. } else { px(0.) };
                    // A zoom is a percent of the picture's own size; none fits the box.
                    let picture = gpui::img(std::path::PathBuf::from(path));
                    let picture = if zoom == 0 {
                        picture
                            .w(w)
                            .h(h - below)
                            .object_fit(gpui::ObjectFit::Contain)
                    } else {
                        let scaled = |side: u32| px(side as f32 * zoom as f32 / 100.);
                        picture
                            .flex_none()
                            .w(scaled(info.width))
                            .h(scaled(info.height))
                            .object_fit(gpui::ObjectFit::Fill)
                    };
                    let words = format!(
                        "{} × {} px · {} · {} · {}",
                        info.width,
                        info.height,
                        info.format.name(),
                        vyne_client::image::size(info.bytes),
                        if zoom == 0 {
                            "fit".to_owned()
                        } else {
                            format!("{zoom}%")
                        }
                    );
                    spot()
                        .w(w)
                        .h(h)
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .child(picture)
                        .when(caption, |shown| {
                            shown.child(
                                div()
                                    .h(below)
                                    .flex()
                                    .items_center()
                                    .text_color(rgb(palette.foreground("ui-muted")))
                                    .child(SharedString::from(words)),
                            )
                        })
                        .into_any_element()
                }
                Err(why) => spot()
                    .w(w)
                    .h(h)
                    .overflow_hidden()
                    .text_color(rgb(palette.foreground("ui-muted")))
                    .child(SharedString::from(format!("[picture: {label}] {why}")))
                    .into_any_element(),
            }
        }
        // The web view is placed over this box by the browser module; until it is, the
        // address says what is meant to be here.
        Paint::Browser {
            element,
            url,
            label,
        } => match pages.view(shown.id, element) {
            Some(page) => spot().w(w).h(h).child(page).into_any_element(),
            None => spot()
                .w(w)
                .h(h)
                .overflow_hidden()
                .text_color(rgb(palette.foreground("ui-muted")))
                .child(SharedString::from(format!("[web page: {label}] {url}")))
                .into_any_element(),
        },
        Paint::Control {
            element,
            text,
            kind,
            label,
            value,
            caret,
            rows,
            hint,
            cap,
            face,
            flat,
            left,
            right,
        } => {
            let focused = shown.focus == Some(element);
            let metrics = drawing.palette.metrics();
            let accent = rgb(palette.foreground("ui-accent"));
            let focus = rgb(palette.foreground("ui-focus"));
            let border = rgb(palette.foreground("ui-border"));
            let raised = rgb(palette.either_background("ui-raised", "surface"));
            let base = spot()
                .w(w)
                .h(if flat { h + pad } else { h })
                .overflow_hidden()
                .whitespace_nowrap()
                .flex()
                .items_center();
            match kind.as_str() {
                // A row of a list: no border, the whole width highlighted when chosen, its
                // left spans at the left and its right spans against the right edge.
                "button" if flat => base
                    .justify_between()
                    .px(px(metrics.spacing * 2.))
                    .rounded(px(metrics.spacing))
                    .when(focused, |row| {
                        row.bg(rgb(palette.either_background("ui-selected", "selection")))
                    })
                    .text_color(rgb(palette.look(Some("ui-text")).foreground))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .children(left.into_iter().map(|span| words(drawing, span))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_none()
                            .children(right.into_iter().map(|span| words(drawing, span))),
                    )
                    .into_any_element(),
                // A chip as wide as the cells the terminal's `[ label ]` takes.
                "button" => {
                    // A primary or danger button is filled with its colour, a ghost one has
                    // no border or fill; any other told a face keeps its colour in the
                    // border and the text, and the keyboard shows by the fill.
                    let solid = matches!(face.as_str(), "ui-button-primary" | "ui-button-danger");
                    let ghost = face == "ui-button-ghost";
                    let tint = rgb(palette.foreground(&face));
                    base.justify_center()
                        .rounded(px(metrics.spacing))
                        .border(px(metrics.border))
                        .border_color(if ghost {
                            gpui::rgba(0)
                        } else if !face.is_empty() {
                            tint
                        } else if focused {
                            focus
                        } else {
                            border
                        })
                        .bg(if focused {
                            rgb(palette.either_background("ui-selected", "selection"))
                        } else if solid {
                            tint
                        } else if ghost {
                            gpui::rgba(0)
                        } else {
                            raised
                        })
                        .text_color(if solid && !focused {
                            rgb(palette.base())
                        } else if face.is_empty() {
                            rgb(palette.look(Some("ui-button")).foreground)
                        } else {
                            tint
                        })
                        .when(focused, |chip| chip.font_weight(FontWeight::MEDIUM))
                        .gap(px(2. * metrics.spacing))
                        .when(!cap.is_empty(), |chip| {
                            chip.child(words(
                                drawing,
                                Span {
                                    text: cap,
                                    face: "vc-keycap".to_owned(),
                                    icon: None,
                                },
                            ))
                        })
                        .child(SharedString::from(label))
                        .into_any_element()
                }
                "link" => base
                    .text_color(rgb(palette.foreground("link")))
                    .when(focused, |link| link.underline())
                    .child(SharedString::from(format!("{label} →")))
                    .into_any_element(),
                "toggle" => {
                    let side = line_height(drawing) * 0.7;
                    let on = value == "x";
                    let check = div()
                        .flex_none()
                        .size(side)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(metrics.spacing / 2.))
                        .border(px(metrics.border))
                        .border_color(if focused {
                            focus
                        } else if on {
                            accent
                        } else {
                            border
                        })
                        .when(on, |check| {
                            check
                                .bg(accent)
                                .text_color(rgb(palette.background("ui-text")))
                                .child("✓")
                        });
                    base.gap(px(2. * metrics.spacing))
                        .text_color(rgb(palette.foreground("ui-text")))
                        .child(check)
                        .child(SharedString::from(label))
                        .into_any_element()
                }
                "field" => {
                    let columns = surface::field_columns(one.width, &label, &hint, count);
                    let empty = value.is_empty() && !hint.is_empty();
                    let (lines, (column, row)) = if empty {
                        (vec![hint.clone()], (0, 0))
                    } else {
                        surface::field_view(&value, caret, columns, rows, count)
                    };
                    let (cell, line) = (drawing.cell, line_height(drawing));
                    let text = div()
                        .relative()
                        .flex_1()
                        .h_full()
                        .children(lines.into_iter().map(|text| {
                            div()
                                .h(line)
                                .whitespace_nowrap()
                                .child(SharedString::from(text))
                        }));
                    // The caret is a thin bar between two cells, where the next character goes.
                    let text = text.when(focused, |text| {
                        text.child(
                            div()
                                .absolute()
                                .left(cell * column as f32)
                                .top(line * row as f32)
                                .w(px((metrics.border * 2.).max(2.)))
                                .h(line)
                                .bg(focus),
                        )
                    });
                    let input = div()
                        .flex_1()
                        .h_full()
                        .px(px(metrics.spacing))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .rounded(px(metrics.spacing))
                        .border(px(metrics.border))
                        .border_color(if focused { focus } else { border })
                        .bg(raised)
                        .text_color(rgb(palette.foreground(if empty {
                            "ui-muted"
                        } else {
                            "ui-text"
                        })))
                        .child(text);
                    base.gap(px(2. * metrics.spacing))
                        .when(rows > 1, |field| field.items_start())
                        .text_color(rgb(palette.foreground("ui-muted")))
                        .when(hint.is_empty(), |field| {
                            field.child(div().flex_none().child(SharedString::from(label)))
                        })
                        .child(input)
                        .into_any_element()
                }
                // `label: ‹ option ›`: the label as a field's, the option in a box of its own.
                "choice" => {
                    let at = text.rfind('‹').unwrap_or(0);
                    let chosen = text[at..].trim_end();
                    let labelled = !text[..at].trim().is_empty();
                    let pick = div()
                        .flex_none()
                        .h_full()
                        .px(px(metrics.spacing))
                        .flex()
                        .items_center()
                        .rounded(px(metrics.spacing))
                        .border(px(metrics.border))
                        .border_color(if focused { focus } else { border })
                        .bg(raised)
                        .text_color(rgb(palette.foreground("ui-text")))
                        .when(focused, |pick| pick.font_weight(FontWeight::MEDIUM))
                        .child(SharedString::from(chosen.to_owned()));
                    base.gap(px(2. * metrics.spacing))
                        .text_color(rgb(palette.foreground("ui-muted")))
                        .when(labelled, |choice| {
                            choice.child(div().flex_none().child(SharedString::from(label)))
                        })
                        .child(pick)
                        .into_any_element()
                }
                _ => base
                    .text_color(rgb(palette.look(Some("ui-button")).foreground))
                    .when(focused, |control| {
                        control
                            .bg(rgb(palette.either_background("ui-selected", "selection")))
                            .font_weight(FontWeight::BOLD)
                    })
                    .child(SharedString::from(text))
                    .into_any_element(),
            }
        }
        Paint::Rows {
            element,
            label: _,
            columns,
        } => {
            let Some(page) = shown.pages.iter().find(|page| page.element == element) else {
                return div().into_any_element();
            };
            let focused = shown.focus == Some(element);
            let table = !columns.is_empty();
            let headed = surface::headed(&columns);
            let height = (one.height as usize).saturating_sub(usize::from(headed));
            let (rows, cursor) = surface::visible(page, height);
            let widths = surface::widths(&columns, rows, one.width as usize);
            let head = headed.then(|| {
                let look = drawing.palette.look(Some("ui-muted"));
                div()
                    .w(w)
                    .h(line_height(drawing))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(rgb(look.foreground))
                    .child(SharedString::from(surface::header(&columns, page, &widths)))
            });
            let rows = rows.iter().enumerate().map(|(n, row)| {
                let mark = match (row.children, row.open) {
                    (false, _) => "  ",
                    (true, false) => "▸ ",
                    (true, true) => "▾ ",
                };
                let icon = if row.icon.is_empty() {
                    String::new()
                } else {
                    format!("{} ", row.icon)
                };
                let cell = row.cells.first().cloned().unwrap_or_default();
                let (row_icon, depth) = (row.icon.clone(), row.depth as usize);
                let coloured = !table && !row_icon.is_empty();
                let note_text = row
                    .cells
                    .get(1)
                    .map(|cell| cell.text.clone())
                    .filter(|text| !text.is_empty());
                // A narrowed list's text in parts, so that what matched stands out.
                let parts = (!table && !cell.spans.is_empty()).then(|| cell.spans.clone());
                let in_parts = parts.is_some();
                let line = if table {
                    let cells: Vec<&str> =
                        row.cells.iter().map(|cell| cell.text.as_str()).collect();
                    surface::line(&cells, &widths)
                } else {
                    format!(
                        "{}{mark}{icon}{}",
                        "  ".repeat(row.depth as usize),
                        cell.text
                    )
                };
                let face = if cursor == Some(n) {
                    "ui-selected"
                } else if cell.face.is_empty() {
                    "ui-text"
                } else {
                    cell.face.as_str()
                };
                let look = drawing.palette.look(Some(face));
                // Each cell is in its own face, a chip as wide as its text; under the cursor the row is behind them.
                let runs = table.then(|| surface::runs(&row.cells, &widths));
                let by_cell = runs.is_some();
                div()
                    .w(w)
                    .h(line_height(drawing))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(rgb(look.foreground))
                    .when(by_cell, |row| row.flex().flex_row())
                    // A heading across the table, such as a day's, has a rule under it.
                    .when(
                        table && surface::across(row.cells.len(), &widths) && !cell.text.is_empty(),
                        |row| {
                            row.border_b_1()
                                .border_color(rgb(drawing.palette.foreground("ui-border")))
                        },
                    )
                    .children(runs.into_iter().flatten().map(|(text, face)| {
                        let look = drawing.palette.look(Some(if face.is_empty() {
                            "ui-text"
                        } else {
                            face
                        }));
                        div()
                            .flex_none()
                            // As wide as its cells, not as its glyphs: a mark wider than a cell
                            // would carry every column after it off the header's.
                            .w(drawing.cell * text.chars().count() as f32)
                            .text_color(rgb(look.foreground))
                            // A cell in a face with a colour behind it is a chip.
                            .when_some(look.background, |cell, back| {
                                // Bordered in its own colour, a state's chip.
                                // A key cap's border is the usual one.
                                let edge = if face.starts_with("chip-") {
                                    look.foreground
                                } else {
                                    drawing.palette.foreground("ui-border")
                                };
                                cell.bg(rgb(back))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(rgb(edge))
                            })
                            .child(SharedString::from(text))
                    }))
                    .when(cursor == Some(n), |row| {
                        row.bg(rgb(drawing
                            .palette
                            .either_background("ui-selected", "selection")))
                            .font_weight(FontWeight::BOLD)
                            .when(!focused, |row| row.opacity(0.7))
                    })
                    .when(!by_cell && !coloured && !in_parts, |row| {
                        row.child(SharedString::from(line.clone()))
                    })
                    .when(!coloured && in_parts, |row| {
                        let before = line[..line.len() - cell.text.len()].to_owned();
                        row.flex()
                            .flex_row()
                            .child(SharedString::from(before))
                            .child(stood_out(
                                drawing,
                                parts.clone(),
                                &cell.text,
                                look.foreground,
                            ))
                    })
                    // A tree's icon has the colour of its kind, as the design has it.
                    .when(coloured, |row| {
                        let row_colour = drawing.palette.look(Some(face)).foreground;
                        let look = drawing
                            .palette
                            .look(Some(surface::icon_face(&row_icon, &cell.text)));
                        let note = drawing.palette.look(Some("ui-muted"));
                        row.flex()
                            .flex_row()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .child(SharedString::from(format!(
                                        "{}{mark}",
                                        "  ".repeat(depth)
                                    )))
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(rgb(look.foreground))
                                            .child(SharedString::from(row_icon.clone())),
                                    )
                                    .child(SharedString::from(" "))
                                    .child(stood_out(
                                        drawing,
                                        parts.clone(),
                                        &cell.text,
                                        row_colour,
                                    )),
                            )
                            // What a row says at its right end, such as a file's size.
                            .children(note_text.clone().map(|note_text| {
                                div()
                                    .flex_none()
                                    .px(px(8.))
                                    .text_color(rgb(note.foreground))
                                    .child(SharedString::from(note_text))
                            }))
                    })
            });
            spot()
                .w(w)
                .h(h)
                .overflow_hidden()
                .children(head)
                .children(rows)
                .into_any_element()
        }
        Paint::Canvas(Err(why)) => spot()
            .w(w)
            .h(h)
            .text_color(rgb(palette.foreground("ui-muted")))
            .child(SharedString::from(format!("[graph: {why}]")))
            .into_any_element(),
    }
}

/// A row's text, with the part its list is narrowed to in the accent and bold.
fn stood_out(
    drawing: &Drawing<'_>,
    parts: Option<Vec<(String, String)>>,
    text: &str,
    colour: u32,
) -> gpui::Div {
    let parts = parts.unwrap_or_else(|| vec![(text.to_owned(), String::new())]);
    div()
        .flex()
        .flex_row()
        .children(parts.into_iter().map(|(part, face)| {
            let stands = face == "accent";
            div()
                .flex_none()
                .text_color(rgb(if stands {
                    drawing.palette.foreground("ui-accent")
                } else {
                    colour
                }))
                .when(stands, |part| part.font_weight(FontWeight::BOLD))
                .child(SharedString::from(part))
        }))
}

fn line_height(drawing: &Drawing<'_>) -> Pixels {
    px(drawing.metrics.line_height)
}

fn words(drawing: &Drawing<'_>, span: Span) -> AnyElement {
    let look = drawing
        .palette
        .look((!span.face.is_empty()).then_some(span.face.as_str()));
    if let Some(icon) = span.icon {
        let scale = look.scale.map_or(1., |scale| f32::from(scale) / 100.);
        // As wide as the text it stands for, so that what follows is where it would be.
        let columns = count(&span.text) as f32;
        return div()
            .flex_none()
            .w(drawing.cell * columns * scale)
            .flex()
            .items_center()
            .child(
                svg()
                    .path(icon.path())
                    .flex_none()
                    .size(px((drawing.metrics.font_size * scale * 1.2).round()))
                    .text_color(rgb(look.foreground)),
            )
            .into_any_element();
    }
    // As wide as the columns it was counted as, so that a line is as long as it was measured.
    let width = look
        .scale
        .is_none()
        .then(|| drawing.cell * count(&span.text) as f32);
    dressed(drawing, span.text, look)
        .flex_none()
        .when_some(width, |text, width| text.w(width))
        .into_any_element()
}

/// Text as a face has it.
pub(super) fn dressed(drawing: &Drawing<'_>, text: String, look: Look) -> gpui::Div {
    div()
        .text_color(rgb(look.foreground))
        // A face with a background is a chip: a key cap on the key bar.
        .when_some(look.background, |text, back| {
            text.bg(rgb(back)).rounded(px(4.))
        })
        .when(look.bold, |text| text.font_weight(FontWeight::BOLD))
        .when(look.italic, |text| text.italic())
        // A face of a larger size, such as a title's, is drawn at it.
        .when_some(look.scale, |text, scale| {
            text.text_size(px(drawing.metrics.font_size * f32::from(scale) / 100.))
        })
        .child(SharedString::from(text))
}

/// Where a point of the data is in a box, with the least y at the bottom.
fn at(
    area: Bounds<Pixels>,
    (x0, y0, x1, y1): (i64, i64, i64, i64),
    (x, y): (i64, i64),
) -> Point<Pixels> {
    let across = (x - x0) as f32 / (x1 - x0).max(1) as f32;
    let up = (y - y0) as f32 / (y1 - y0).max(1) as f32;
    point(
        area.origin.x + area.size.width * across,
        area.origin.y + area.size.height * (1. - up),
    )
}

/// The drawing, painted over the box `area` (in the surface's own pixels); its text
/// labels are laid over it as text.
fn picture(drawing: &Drawing<'_>, drawn: &Canvas, area: Bounds<Pixels>) -> AnyElement {
    let colour = |face: &str| {
        drawing
            .palette
            .foreground(if face.is_empty() { "ui-text" } else { face })
    };
    let data = drawn.bounds;
    let line = px(drawing.metrics.line_height);
    // On a grid the drawing keeps the size of its columns and rows, from the top left,
    // and what does not fit is cut off.
    let clip = area;
    let area = match drawn.grid {
        0 => area,
        grid => {
            let units = |span: i64| span as f32 / grid as f32;
            Bounds::new(
                area.origin,
                size(
                    drawing.cell * units(data.2 - data.0),
                    line * units(data.3 - data.1),
                ),
            )
        }
    };
    let labels = drawn.items.iter().filter_map(|item| {
        let Shape::Text(x, y, text) = &item.shape else {
            return None;
        };
        // The box is the element's own, so its labels count from its top left.
        let here = at(
            Bounds::new(point(px(0.), px(0.)), area.size),
            data,
            (*x, *y),
        );
        Some(
            div()
                .absolute()
                .left(here.x)
                .top(here.y - line)
                // A label is one line, as a terminal writes it, however far it runs.
                .whitespace_nowrap()
                .text_color(rgb(colour(&item.face)))
                .child(SharedString::from(text.clone()))
                .into_any_element(),
        )
    });
    let shapes: Vec<_> = drawn
        .items
        .iter()
        .filter(|item| !matches!(item.shape, Shape::Text(..)))
        .map(|item| {
            let fill = match &item.shape {
                Shape::Box { fill, .. } if !fill.is_empty() => {
                    Some(drawing.palette.background(fill))
                }
                _ => None,
            };
            (item.shape.clone(), colour(&item.face), fill)
        })
        .collect();
    let painting = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for (shape, colour, fill) in &shapes {
                paint(window, bounds, data, shape, rgb(*colour), fill.map(rgb));
            }
        },
    )
    .size_full();
    let drawn = div()
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .w(area.size.width)
        .h(area.size.height)
        .child(painting)
        .children(labels);
    div()
        .absolute()
        .left(clip.origin.x)
        .top(clip.origin.y)
        .w(clip.size.width)
        .h(clip.size.height)
        .overflow_hidden()
        .child(drawn)
        .into_any_element()
}

fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    data: (i64, i64, i64, i64),
    shape: &Shape,
    colour: gpui::Rgba,
    fill_colour: Option<gpui::Rgba>,
) {
    let to = |p: &(i64, i64)| at(bounds, data, *p);
    let dashes = |window: &mut Window, points: &[Point<Pixels>]| {
        let mut path = PathBuilder::stroke(px(1.5)).dash_array(&[px(4.), px(3.)]);
        let mut points = points.iter();
        let Some(first) = points.next() else { return };
        path.move_to(*first);
        points.for_each(|next| path.line_to(*next));
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
    };
    let stroke = |window: &mut Window, points: &[Point<Pixels>]| {
        let mut path = PathBuilder::stroke(px(1.5));
        let mut points = points.iter();
        let Some(first) = points.next() else { return };
        path.move_to(*first);
        points.for_each(|next| path.line_to(*next));
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
    };
    match shape {
        Shape::Line(points) => stroke(window, &points.iter().map(to).collect::<Vec<_>>()),
        Shape::Dashed(points) => dashes(window, &points.iter().map(to).collect::<Vec<_>>()),
        Shape::Box {
            corners: (x0, y0, x1, y1),
            width,
            dashed,
            ..
        } => {
            let (a, b) = (
                to(&(*x0.min(x1), *y0.max(y1))),
                to(&(*x0.max(x1), *y0.min(y1))),
            );
            let behind = fill_colour.unwrap_or(gpui::Rgba { a: 0., ..colour });
            let style = if *dashed {
                BorderStyle::Dashed
            } else {
                BorderStyle::Solid
            };
            window.paint_quad(quad(
                Bounds::from_corners(a, b),
                px(8.),
                behind,
                px(*width as f32),
                colour,
                style,
            ));
        }
        Shape::Points(points) => {
            for p in points.iter().map(to) {
                let dot = Bounds::new(p - point(px(2.), px(2.)), size(px(4.), px(4.)));
                window.paint_quad(fill(dot, colour));
            }
        }
        Shape::Rect(x0, y0, x1, y1) => {
            let (a, b) = (to(&(*x0, *y1)), to(&(*x1, *y0)));
            window.paint_quad(fill(Bounds::from_corners(a, b), colour));
        }
        Shape::Area(base, points) => {
            let (Some(first), Some(last)) = (points.first(), points.last()) else {
                return;
            };
            let mut path = PathBuilder::fill();
            path.move_to(to(&(first.0, *base)));
            points.iter().map(to).for_each(|p| path.line_to(p));
            path.line_to(to(&(last.0, *base)));
            path.close();
            // Tinted, so the line over it shows, as in the design.
            if let Ok(path) = path.build() {
                window.paint_path(path, gpui::Rgba { a: 0.28, ..colour });
            }
        }
        Shape::Axes(across, up) => {
            let (x0, y0, x1, y1) = data;
            stroke(window, &[to(&(x0, y1)), to(&(x0, y0)), to(&(x1, y0))]);
            for (count, along_x) in [(*across, true), (*up, false)] {
                for step in 1..=count {
                    let n = i64::from(step);
                    let m = i64::from(count) + 1;
                    let tick = if along_x {
                        let x = x0 + (x1 - x0) * n / m;
                        [to(&(x, y0)), to(&(x, y0)) - point(px(0.), px(4.))]
                    } else {
                        let y = y0 + (y1 - y0) * n / m;
                        [to(&(x0, y)), to(&(x0, y)) + point(px(4.), px(0.))]
                    };
                    stroke(window, &tick);
                }
            }
        }
        Shape::Text(..) => {}
    }
}
