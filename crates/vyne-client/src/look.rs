//! What to draw with: the faces of the theme chosen for the appearance, and the
//! settings. Both come from the server (`docs/features/style.md`).

use vyne_protocol::{Face, Style, Theme, Value};

/// The editor's font if the setting names none: the platform's monospace font.
pub const PLATFORM_FONT: &str = "Menlo";

/// The colours of one face, or of several laid over each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub foreground: u32,
    /// None: whatever is beneath shows.
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// The shape of the cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    /// Over the character.
    #[default]
    Block,
    /// A line before it.
    Bar,
    /// A line under it.
    Underline,
}

/// How glyphs are smoothed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rendering {
    #[default]
    Platform,
    Grayscale,
    Subpixel,
}

/// The sizes and fonts in force, in pixels where they are sizes. Sizes of text, and
/// of the rows that hold it, include the text scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Metrics {
    pub font: String,
    pub interface_font: String,
    /// From 100 to 900.
    pub weight: f32,
    /// Families to look in for characters the font lacks, in order.
    pub fallbacks: Vec<String>,
    /// OpenType features by tag, each with its value.
    pub features: Vec<(String, u32)>,
    pub rendering: Rendering,
    pub font_size: f32,
    pub interface_size: f32,
    pub line_height: f32,
    pub spacing: f32,
    pub padding: f32,
    pub border: f32,
    pub status_line: f32,
    pub message_area: f32,
    pub menu_row: f32,
    pub cursor: CursorShape,
    /// How long after a prefix to show what can follow it, in milliseconds. None:
    /// not at all.
    pub which_key: Option<u64>,
}

/// The most steps text can be scaled by either way.
const SCALE_LIMIT: i64 = 10;

/// OpenType features written as `ss01, zero, cv05=2, calt=0`: a tag of four letters
/// or digits, switched on unless a value says otherwise. What cannot be read so is
/// left out.
fn features(written: &str) -> Vec<(String, u32)> {
    written
        .split(',')
        .filter_map(|part| {
            let (tag, value) = match part.split_once('=') {
                Some((tag, value)) => (tag.trim(), value.trim().parse().ok()?),
                None => (part.trim(), 1),
            };
            let tagged = tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_alphanumeric());
            tagged.then(|| (tag.to_owned(), value))
        })
        .collect()
}

/// The theme chosen for an appearance, with the settings.
#[derive(Clone, Copy)]
pub struct Palette<'a> {
    style: &'a Style,
    dark: bool,
}

impl<'a> Palette<'a> {
    pub fn new(style: &'a Style, dark: bool) -> Self {
        Self { style, dark }
    }

    fn theme(&self) -> Option<&'a Theme> {
        let (wanted, other) = match self.dark {
            true => (&self.style.dark, &self.style.light),
            false => (&self.style.light, &self.style.dark),
        };
        wanted.as_ref().or(other.as_ref())
    }

    fn face(&self, name: &str) -> Face {
        self.theme()
            .and_then(|theme| theme.faces.get(name))
            .copied()
            .unwrap_or_default()
    }

    /// The colour behind text that names no other: the face `bg`.
    pub fn base(&self) -> u32 {
        // Black or white only if the server has sent no theme that says.
        let plain = if self.dark { 0x000000 } else { 0xffffff };
        self.face("bg").background.unwrap_or(plain)
    }

    /// The colour of text that names no other: the face `text`.
    pub fn text(&self) -> u32 {
        let plain = if self.dark { 0xffffff } else { 0x000000 };
        self.face("text").foreground.unwrap_or(plain)
    }

    /// The text colour of a face, or the plain one if it has none.
    pub fn foreground(&self, name: &str) -> u32 {
        self.face(name).foreground.unwrap_or_else(|| self.text())
    }

    /// The colour behind a face, or the plain one if it has none.
    pub fn background(&self, name: &str) -> u32 {
        self.face(name).background.unwrap_or_else(|| self.base())
    }

    /// The text colour of a face, or of another if the theme gives it none.
    pub fn either_foreground(&self, name: &str, other: &str) -> u32 {
        let own = self.face(name).foreground;
        own.unwrap_or_else(|| self.foreground(other))
    }

    /// The colour behind a face, or behind another if the theme gives it none.
    pub fn either_background(&self, name: &str, other: &str) -> u32 {
        let own = self.face(name).background;
        own.unwrap_or_else(|| self.background(other))
    }

    /// Plain text with each face laid over it in turn. Text under the cursor takes
    /// the colour of the background, to show on the cursor.
    pub fn look<'b>(&self, faces: impl IntoIterator<Item = &'b str>) -> Look {
        let mut look = Look {
            foreground: self.text(),
            background: None,
            bold: false,
            italic: false,
            underline: false,
        };
        for name in faces {
            let face = self.face(name);
            if name == crate::layout::CURSOR {
                look.foreground = self.base();
            }
            look.foreground = face.foreground.unwrap_or(look.foreground);
            look.background = face.background.or(look.background);
            look.bold |= face.bold;
            look.italic |= face.italic;
            look.underline |= face.underline;
        }
        look
    }

    /// A size setting held within bounds, or `otherwise` if there is none.
    fn size(&self, name: &str, otherwise: f32, least: f32, most: f32) -> f32 {
        match self.style.settings.get(name) {
            // Held within bounds first, so that no number is too large to convert.
            Some(&Value::Integer(size)) => size.clamp(least as i64, most as i64) as f32,
            _ => otherwise,
        }
    }

    /// A setting's text, unless it is empty or the setting holds none.
    fn written(&self, name: &str) -> Option<&'a str> {
        match self.style.settings.get(name) {
            Some(Value::Text(text)) if !text.trim().is_empty() => Some(text.trim()),
            _ => None,
        }
    }

    fn switch(&self, name: &str, otherwise: bool) -> bool {
        match self.style.settings.get(name) {
            Some(&Value::Bool(on)) => on,
            _ => otherwise,
        }
    }

    pub fn metrics(&self) -> Metrics {
        let font = self
            .written("font-family")
            .unwrap_or(PLATFORM_FONT)
            .to_owned();
        let steps = match self.style.settings.get("text-scale") {
            Some(&Value::Integer(steps)) => steps.clamp(-SCALE_LIMIT, SCALE_LIMIT) as i32,
            _ => 0,
        };
        let scale = 1.1_f32.powi(steps);
        let scaled = |size: f32| (size * scale).round();
        let size = self.size("font-size", 14., 6., 96.);
        let interface = match self.size("interface-font-size", 0., 0., 96.) {
            0. => size,
            own => own.max(6.),
        };
        // A line is high enough for its text, whatever the settings say.
        let line = self
            .size("line-height", 20., 6., 200.)
            .max((size * 1.2).round());
        let fits = |row: f32, text: f32| scaled(row).max(scaled(text * 1.2));
        let mut features = features(self.written("font-features").unwrap_or_default());
        if !self.switch("ligatures", false) {
            for tag in ["calt", "liga"] {
                if !features.iter().any(|(named, _)| named == tag) {
                    features.push((tag.to_owned(), 0));
                }
            }
        }
        let fallbacks = self.written("font-fallbacks").unwrap_or_default();
        let delay = self.size("which-key-delay", 500., 0., 10_000.) as u64;
        Metrics {
            interface_font: self
                .written("interface-font-family")
                .map_or_else(|| font.clone(), str::to_owned),
            font,
            weight: self.size("font-weight", 400., 100., 900.),
            fallbacks: fallbacks
                .split(',')
                .map(str::trim)
                .filter(|family| !family.is_empty())
                .map(str::to_owned)
                .collect(),
            features,
            rendering: match self.written("text-rendering") {
                Some("grayscale") => Rendering::Grayscale,
                Some("subpixel") => Rendering::Subpixel,
                _ => Rendering::Platform,
            },
            font_size: scaled(size),
            interface_size: scaled(interface),
            line_height: scaled(line),
            spacing: self.size("spacing", 4., 0., 64.),
            padding: self.size("window-padding", 4., 0., 64.),
            border: self.size("border-width", 1., 0., 16.),
            status_line: fits(self.size("status-line-height", 24., 0., 200.), interface),
            message_area: fits(self.size("message-area-height", 20., 0., 200.), interface),
            menu_row: fits(self.size("menu-row-height", 22., 6., 200.), interface),
            cursor: match self.written("cursor-shape") {
                Some("bar") => CursorShape::Bar,
                Some("underline") => CursorShape::Underline,
                _ => CursorShape::Block,
            },
            which_key: self.switch("which-key", true).then_some(delay),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn theme(name: &str, faces: &[(&str, Option<u32>, Option<u32>)]) -> Theme {
        Theme {
            name: name.to_owned(),
            faces: faces
                .iter()
                .map(|&(face, foreground, background)| {
                    let face_ = Face {
                        foreground,
                        background,
                        underline: face == "isearch",
                        ..Face::default()
                    };
                    (face.to_owned(), face_)
                })
                .collect(),
        }
    }

    fn style() -> Style {
        let day = theme(
            "day",
            &[
                ("bg", None, Some(1)),
                ("text", Some(2), None),
                ("selection", None, Some(3)),
                ("isearch", None, Some(4)),
                ("cursor", None, Some(5)),
                ("muted", Some(6), None),
            ],
        );
        let night = theme("night", &[("bg", None, Some(10)), ("text", Some(20), None)]);
        Style {
            light: Some(day),
            dark: Some(night),
            settings: BTreeMap::new(),
        }
    }

    #[test]
    fn the_theme_follows_the_appearance() {
        let style = style();
        assert_eq!(Palette::new(&style, false).base(), 1);
        assert_eq!(Palette::new(&style, true).base(), 10);
        // With only one theme chosen, it serves for both.
        let one = Style {
            dark: None,
            ..style
        };
        assert_eq!(Palette::new(&one, true).base(), 1);
    }

    #[test]
    fn faces_are_laid_over_each_other() {
        let style = style();
        let palette = Palette::new(&style, false);
        let plain = palette.look([]);
        assert_eq!((plain.foreground, plain.background), (2, None));
        let found = palette.look(["selection", "isearch"]);
        assert_eq!((found.foreground, found.background), (2, Some(4)));
        assert!(found.underline && !found.bold);
        let under = palette.look(["selection", "cursor"]);
        assert_eq!((under.foreground, under.background), (1, Some(5)));
        // What a face leaves out is that of the text beneath.
        assert_eq!(palette.foreground("selection"), 2);
        assert_eq!(palette.foreground("muted"), 6);
        assert_eq!(palette.background("muted"), 1);
        assert_eq!(palette.look(["no-such-face"]), plain);
    }

    #[test]
    fn with_no_style_text_can_still_be_read() {
        let none = Style::default();
        let light = Palette::new(&none, false);
        assert_eq!((light.base(), light.text()), (0xffffff, 0x000000));
        let dark = Palette::new(&none, true);
        assert_eq!((dark.base(), dark.text()), (0x000000, 0xffffff));
        let metrics = dark.metrics();
        assert_eq!(metrics.font, PLATFORM_FONT);
        assert_eq!((metrics.font_size, metrics.line_height), (14., 20.));
    }

    #[test]
    fn settings_give_sizes_held_within_bounds() {
        let mut style = Style::default();
        for (name, value) in [
            (
                "font-features",
                Value::Text("ss01, zero=0, x, cv05=2".to_owned()),
            ),
            ("font-fallbacks", Value::Text(" Menlo,, Monaco ".to_owned())),
            ("cursor-shape", Value::Text("bar".to_owned())),
            ("which-key", Value::Bool(false)),
            ("font-size", Value::Integer(i64::MAX)),
            ("line-height", Value::Integer(-3)),
            ("status-line-height", Value::Text("tall".to_owned())),
            ("font-family", Value::Text("Monaco".to_owned())),
            ("interface-font-family", Value::Text(String::new())),
            ("ligatures", Value::Bool(true)),
        ] {
            style.settings.insert(name.to_owned(), value);
        }
        let metrics = Palette::new(&style, false).metrics();
        assert_eq!(metrics.font_size, 96.);
        // No lower than the text, whatever the setting says.
        assert_eq!(metrics.line_height, 115.);
        assert_eq!(metrics.status_line, 115.);
        assert_eq!(metrics.font, "Monaco");
        assert_eq!(metrics.interface_font, "Monaco");
        let named = |tag: &str, value| (tag.to_owned(), value);
        let wanted = [named("ss01", 1), named("zero", 0), named("cv05", 2)];
        assert_eq!(metrics.features, wanted);
        assert_eq!(metrics.fallbacks, ["Menlo", "Monaco"]);
        assert_eq!(metrics.cursor, CursorShape::Bar);
        assert_eq!(metrics.which_key, None);
        style
            .settings
            .insert("text-scale".to_owned(), Value::Integer(2));
        style
            .settings
            .insert("font-size".to_owned(), Value::Integer(10));
        style
            .settings
            .insert("line-height".to_owned(), Value::Integer(20));
        let scaled = Palette::new(&style, false).metrics();
        assert_eq!((scaled.font_size, scaled.line_height), (12., 24.));
    }
}
