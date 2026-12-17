//! The rows drawn over a window's text beside its cursor, such as a signature.

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Font, Pixels, ShapedLine, SharedString, TextRun, Window,
    fill, point, px, quad, rgb, size,
};

use vyne_client::look::{Look, Metrics, Palette};
use vyne_protocol::{Popup, PopupRow};

use super::{paint_line, text_run};

/// A popup ready to draw.
pub(super) struct Drawn {
    /// Each row's text, what is said beside it, and its symbol.
    rows: Vec<(ShapedLine, Option<ShapedLine>, Option<ShapedLine>)>,
    /// The width of the column the symbols are in, nothing where no row has one.
    icons: Pixels,
    width: Pixels,
    above: bool,
    back: u64,
    selected: Option<u64>,
    behind: u32,
    border: u32,
    chosen: u32,
}

/// Text with nothing in it that would end or move a line, of the same length.
fn plain_text(text: &str) -> String {
    let shown = text.chars().map(|c| match c.is_control() {
        true => " ".repeat(c.len_utf8()),
        false => c.to_string(),
    });
    shown.collect()
}

pub(super) fn prepare(
    popup: &Popup,
    palette: Palette<'_>,
    metrics: &Metrics,
    font: &Font,
    cell: Pixels,
    window: &Window,
) -> Drawn {
    let font_size = px(metrics.font_size);
    let shape = |text: String, runs: &[TextRun]| {
        let text = SharedString::from(text);
        window.text_system().shape_line(text, font_size, runs, None)
    };
    let quiet = Look {
        foreground: palette.foreground("muted"),
        ..palette.look([])
    };
    let row = |row: &PopupRow| {
        let text = plain_text(&row.text);
        let at = |byte: u64| text.floor_char_boundary(usize::try_from(byte).unwrap_or(usize::MAX));
        let (from, to) = row.mark.map_or((0, 0), |(from, to)| (at(from), at(to)));
        let to = to.max(from);
        let mut stands = palette.look(["accent"]);
        stands.bold = true;
        let faces: Vec<(usize, usize, &str)> = row
            .faces
            .iter()
            .map(|one| (at(one.start), at(one.end), one.face.as_str()))
            .collect();
        // Where the look of the text may change.
        let ends = faces.iter().flat_map(|&(start, end, _)| [start, end]);
        let mut parts: Vec<usize> = ends.chain([0, from, to, text.len()]).collect();
        parts.sort_unstable();
        parts.dedup();
        let runs: Vec<TextRun> = parts
            .windows(2)
            .map(|part| {
                let (start, end) = (part[0], part[1]);
                let own = row.quiet.then_some("muted");
                let over = faces
                    .iter()
                    .filter(|&&(from, to, _)| from <= start && end <= to)
                    .map(|&(.., face)| face);
                let look = match from <= start && end <= to {
                    true => stands,
                    false => palette.look(own.into_iter().chain(over)),
                };
                text_run(end - start, font, look)
            })
            .collect();
        let text = shape(text, &runs);
        let detail = (!row.detail.is_empty()).then(|| {
            let detail = plain_text(&row.detail);
            let runs = [text_run(detail.len(), font, quiet)];
            shape(detail, &runs)
        });
        let icon = (!row.icon.is_empty()).then(|| {
            let icon = plain_text(&row.icon);
            let look = palette.look([row.icon_face.as_str()]);
            let runs = [text_run(icon.len(), font, look)];
            shape(icon, &runs)
        });
        (text, detail, icon)
    };
    let rows: Vec<_> = popup.rows.iter().map(row).collect();
    let icons = match rows.iter().any(|(_, _, icon)| icon.is_some()) {
        true => cell * 2.,
        false => px(0.),
    };
    let widths = rows.iter().map(|(text, detail, _)| {
        let beside = detail.as_ref().map(|detail| cell * 2. + detail.width);
        icons + text.width + beside.unwrap_or_default()
    });
    Drawn {
        width: widths.fold(px(0.), Pixels::max),
        rows,
        icons,
        above: popup.above,
        back: popup.back,
        selected: popup.selected,
        behind: palette.either_background("menu", "raised"),
        border: palette.either_foreground("popup-border", "subtle"),
        // The chosen row is as it is in a surface's list, so that popups have one look.
        chosen: palette.either_background("ui-selected", "selection"),
    }
}

impl Drawn {
    /// Draws it beside the cursor at `at`, kept within `bounds`.
    pub(super) fn paint(
        &self,
        at: Bounds<Pixels>,
        cell: Pixels,
        metrics: &Metrics,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let height = px(metrics.line_height);
        let high = height * self.rows.len() as f32;
        let wide = (self.width + cell * 2.).min(bounds.size.width);
        // Its text, not its edge, lines up with what it is about.
        let from = at.left() - cell * (self.back as f32 + 1.) - self.icons;
        let left = from.min(bounds.right() - wide).max(bounds.left());
        // A gap parts it from the line it is about, which its border would meet.
        let gap = height / 6.;
        let over = at.top() - high - gap;
        let under = at.bottom() + gap;
        let (fits_over, fits_under) = (over >= bounds.top(), under + high <= bounds.bottom());
        let top = match (self.above && fits_over) || !fits_under {
            true => over.max(bounds.top()),
            false => under,
        };
        let shown = Bounds::new(point(left, top), size(wide, high));
        let radius = px(metrics.popup_radius.min(metrics.line_height / 4.));
        let edge = px(metrics.border.max(1.));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(quad(
                shown,
                radius,
                rgb(self.behind),
                edge,
                rgb(self.border),
                BorderStyle::Solid,
            ));
            // Inside the border, which the chosen row's fill is not to cover.
            let inside = Bounds::new(
                point(left + edge, top + edge),
                size(wide - edge * 2., high - edge * 2.),
            );
            window.with_content_mask(Some(ContentMask { bounds: inside }), |window| {
                for (number, (text, detail, icon)) in self.rows.iter().enumerate() {
                    let top = top + height * number as f32;
                    if self.selected == Some(number as u64) {
                        let row = Bounds::new(point(left, top), size(wide, height));
                        window.paint_quad(fill(row, rgb(self.chosen)));
                    }
                    if let Some(icon) = icon {
                        paint_line(icon, point(left + cell, top), height, window, cx);
                    }
                    let from = left + cell + self.icons;
                    paint_line(text, point(from, top), height, window, cx);
                    if let Some(detail) = detail {
                        let from = left + wide - cell - detail.width;
                        paint_line(detail, point(from, top), height, window, cx);
                    }
                }
            });
        });
    }
}
