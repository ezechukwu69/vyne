//! What to draw with: the faces of the theme chosen for the appearance, and the
//! settings. Both come from the server (`docs/features/style.md`).

use std::collections::BTreeMap;

use vyne_protocol::{Face, Style, Theme, Value};

use crate::status::Shown;

/// The editor's font if the setting names none: the platform's monospace font. Linux has
/// no one font everywhere; DejaVu Sans Mono comes with nearly every desktop.
pub const PLATFORM_FONT: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};

/// How far apart, as a ratio of luminances, a row's colours and what is behind them
/// need to be at most. A theme whose own plain text is closer than this is asked for
/// no more than three quarters of what that text has.
const LEGIBLE: f32 = 3.;

/// A colour, taken toward `plain` by quarters until it shows on `behind`.
fn legible(colour: u32, behind: u32, plain: u32) -> u32 {
    let luminance = |colour: u32| {
        let channel = |shift: u32| {
            let value = ((colour >> shift) & 0xff) as f32 / 255.;
            match value <= 0.040_45 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let under = luminance(behind) + 0.05;
    let ratio = |colour: u32| {
        let over = luminance(colour) + 0.05;
        over.max(under) / over.min(under)
    };
    let enough = LEGIBLE.min(0.75 * ratio(plain));
    let shows = |colour: u32| ratio(colour) >= enough;
    let toward = |part: u32| {
        let mix = |shift: u32| {
            let (from, to) = ((colour >> shift) & 0xff, (plain >> shift) & 0xff);
            ((from * (4 - part) + to * part) / 4) << shift
        };
        mix(16) | mix(8) | mix(0)
    };
    (0..4)
        .map(toward)
        .find(|&mixed| shows(mixed))
        .unwrap_or(plain)
}

/// The colours of one face, or of several laid over each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub foreground: u32,
    /// None: whatever is beneath shows.
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// From 100 to 900, instead of the usual weight or a bolder one.
    pub weight: Option<u16>,
    /// The largest scale of the faces, in hundredths of the editor's size, if any.
    pub scale: Option<u16>,
    /// A family instead of the editor's: see [`Palette::family`].
    pub family: Option<u8>,
}

/// What the segments of a line are drawn on.
#[derive(Clone, Copy, Debug)]
pub struct LineLook {
    pub text: u32,
    /// The colour of what matters less: the project, and most of the right end.
    pub quiet: u32,
    pub behind: u32,
    /// Whether segments have colours of their own, which those of a window without the
    /// keyboard do not.
    pub coloured: bool,
    /// Whether it is a status line in the nano style.
    pub nano: bool,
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

/// What of the cursor's line is drawn in the face `current-line`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorLine {
    /// The whole row, its line number included.
    #[default]
    Row,
    /// The row beside the line numbers.
    Text,
    /// The line number and what is left of it.
    Number,
    Off,
}

/// What the gutter says of each line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineNumbers {
    /// Its number, counted from one.
    #[default]
    Absolute,
    /// How many lines it is from the cursor's, which shows its number.
    Relative,
    /// Nothing: no room is kept for numbers.
    Off,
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
    /// Whether all text is slanted.
    pub italic: bool,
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
    pub title_bar: bool,
    /// Whether windows mark which lines of their buffer they show.
    pub scrollbar: bool,
    /// Whether a prompt is shown above the windows, not below them.
    pub prompt_on_top: bool,
    /// How opaque the window is behind the text, from 0.2 to 1.
    pub opacity: f32,
    /// Whether what shows through is blurred.
    pub blur: bool,
    /// The width and height a window is to open at, if either is set; 0 is the
    /// renderer's own.
    pub window_size: Option<(f32, f32)>,
    /// How round the corners of what floats over the windows are.
    pub popup_radius: f32,
    pub status_line: f32,
    /// Whether status lines are in the nano style, and whether above their text.
    pub status_nano: bool,
    pub status_top: bool,
    /// What a workspace reads in the bar, with `{number}` and `{name}`.
    pub workspace_label: String,
    pub message_area: f32,
    pub menu_row: f32,
    pub cursor: CursorShape,
    pub cursor_line: CursorLine,
    /// Whether windows without the focus show their cursor's line too.
    pub cursor_line_unfocused: bool,
    pub cursor_blink: bool,
    /// Whether scrolling moves by parts of a line and jumps slide.
    pub smooth_scrolling: bool,
    /// Whether spaces and tabs are marked.
    pub whitespace: bool,
    /// How many columns apart the lines through a line's indentation are; 0 for none.
    pub indent_guides: usize,
    pub line_numbers: LineNumbers,
    /// The columns of the margin before the numbers, where signs are shown.
    pub margin: usize,
    /// How long after a prefix to show what can follow it, in milliseconds. None:
    /// not at all.
    pub which_key: Option<u64>,
}

impl CursorShape {
    fn written(written: Option<&str>) -> Self {
        match written {
            Some("bar") => Self::Bar,
            Some("underline") => Self::Underline,
            _ => Self::Block,
        }
    }
}

impl CursorLine {
    fn written(written: Option<&str>) -> Self {
        match written {
            Some("text") => Self::Text,
            Some("number") => Self::Number,
            Some("off") => Self::Off,
            _ => Self::Row,
        }
    }
}

impl LineNumbers {
    fn written(written: Option<&str>) -> Self {
        match written {
            Some("relative") => Self::Relative,
            Some("off") => Self::Off,
            _ => Self::Absolute,
        }
    }
}

impl Metrics {
    /// These, but for the settings a window has of its own. Only those that change
    /// no size are looked at, since all windows are laid out alike.
    pub fn in_window(mut self, own: &BTreeMap<String, Value>) -> Self {
        for (name, value) in own {
            let written = match value {
                Value::Text(written) => Some(written.as_str()),
                _ => None,
            };
            match (name.as_str(), value) {
                ("cursor-shape", _) => self.cursor = CursorShape::written(written),
                ("cursorline", _) => self.cursor_line = CursorLine::written(written),
                ("cursorline-unfocused", &Value::Bool(so)) => self.cursor_line_unfocused = so,
                ("line-numbers", _) => self.line_numbers = LineNumbers::written(written),
                ("cursor-blink", &Value::Bool(so)) => self.cursor_blink = so,
                ("show-whitespace", &Value::Bool(so)) => self.whitespace = so,
                ("indent-guides", &Value::Integer(apart)) => {
                    self.indent_guides = apart.clamp(0, 16) as usize;
                }
                _ => {}
            }
        }
        self
    }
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

    /// The names the theme settings give that no theme has.
    pub fn missing_themes(&self) -> Vec<String> {
        let chosen = [
            ("theme-light", &self.style.light),
            ("theme-dark", &self.style.dark),
        ];
        let missing = chosen.into_iter().filter(|(_, theme)| theme.is_none());
        let named = missing.filter_map(|(setting, _)| match self.style.settings.get(setting) {
            Some(Value::Text(name)) => Some(name.clone()),
            _ => None,
        });
        named.collect()
    }

    fn face(&self, name: &str) -> Face {
        let theme = self.theme();
        let named = |name: &str| theme.and_then(|theme| theme.faces.get(name)).cloned();
        // The faces of plugin interfaces (`ui-*`) look as these faces of the theme do
        // until a theme says otherwise, so that every theme has them.
        let like = match name {
            "ui-muted" => Some("muted"),
            "ui-border" => Some("border"),
            "ui-selected" => Some("menu-selected"),
            "ui-heading" => Some("mention"),
            "ui-progress" => Some("git-added"),
            "ui-button" => Some("link"),
            "ui-error" => Some("diagnostic-error"),
            // The design's accent, its raised and card grounds, the keyboard's mark and a
            // title, and the buttons that stand out, until a theme says otherwise.
            "ui-accent" | "ui-focus" | "ui-button-primary" => Some("accent"),
            "ui-raised" => Some("raised"),
            "ui-card" => Some("surface"),
            "ui-title" | "ui-button-ghost" => Some("muted"),
            "ui-button-danger" => Some("error"),
            _ => None,
        };
        named(name)
            .or_else(|| like.and_then(named))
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

    /// The text colour a theme gives a face itself, if it gives one.
    pub fn own_foreground(&self, name: &str) -> Option<u32> {
        self.face(name).foreground
    }

    /// The colour a theme gives behind a face itself, if it gives one.
    pub fn own_background(&self, name: &str) -> Option<u32> {
        self.face(name).background
    }

    /// The colour behind a face, or the plain one if it has none.
    pub fn background(&self, name: &str) -> u32 {
        self.face(name).background.unwrap_or_else(|| self.base())
    }

    /// [`Palette::look`] of a part of a candidate's row. A colour that would hardly
    /// show on what is behind the row is taken toward the theme's plain text until it
    /// does, as some themes' colours would.
    pub fn row_look<'b>(&self, faces: impl IntoIterator<Item = &'b str>, chosen: bool) -> Look {
        let mut look = self.look(faces);
        let behind = match chosen {
            true => self.either_background("menu-selected", "selection"),
            false => self.either_background("menu", "raised"),
        };
        let behind = look.background.unwrap_or(behind);
        look.foreground = legible(look.foreground, behind, self.text());
        look
    }

    /// The text of a segment of a status line, a tab line or the workspace bar, cut
    /// where its look changes. Laid over the line's colour, the last on top, are what
    /// Vyne gives the editing state, the face of the segment, `status-NAME`, and those
    /// its script asked for. A colour that would hardly show on the line is taken toward
    /// the line's own.
    pub fn segment(&self, one: &Shown, line: &LineLook) -> Vec<(String, Look)> {
        let name = one.name.as_str();
        let quiet = match name {
            "position" => false,
            "project" | "repo" => true,
            _ => one.right,
        };
        let plain = if quiet { line.quiet } else { line.text };
        let state = (name == "state").then(|| one.text.trim().to_lowercase());
        let usual = state.as_deref().map(|state| match state {
            "normal" => "accent",
            "insert" | "edit" | "term" => "info",
            "visual" => "keyword",
            "debug" => "warning",
            _ => "muted",
        });
        // The nano style's name is in a face of its own, so the classic one is as it was.
        let usual = usual.or((line.nano && name == "buffer").then_some("status-name"));
        let own = format!("status-{name}");
        let of_state = state.map(|state| format!("status-state-{state}"));
        one.pieces()
            .into_iter()
            .map(|(text, face)| {
                let faces = [
                    usual.unwrap_or_default(),
                    &own,
                    of_state.as_deref().unwrap_or_default(),
                    face,
                ];
                // The nano style's badge is the one mark of unsaved changes, so it keeps
                // its colour in every window.
                let coloured = line.coloured || (line.nano && name == "badge");
                let faces = faces.iter().copied().filter(|_| coloured);
                let mut look = self.look(faces.clone());
                let colour = faces.rev().find_map(|face| self.own_foreground(face));
                let behind = look.background.unwrap_or(line.behind);
                look.foreground = legible(colour.unwrap_or(plain), behind, plain);
                // The line is as high as it is.
                look.scale = None;
                // The state is told apart by its weight too, unless its face has one.
                look.bold |= line.coloured && usual.is_some() && look.weight.is_none();
                (text, look)
            })
            .collect()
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

    /// Plain text with each face laid over it in turn. A text colour that a face
    /// brought with a colour behind it goes when another face covers that. Text
    /// under the cursor takes the colour of the background, to show on the cursor.
    pub fn look<'b>(&self, faces: impl IntoIterator<Item = &'b str>) -> Look {
        let mut look = Look {
            foreground: self.text(),
            background: None,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            weight: None,
            scale: None,
            family: None,
        };
        // Whether the text's colour was chosen to show on the one behind it.
        let mut paired = false;
        for name in faces {
            let face = self.face(name);
            if paired && face.background.is_some() && face.foreground.is_none() {
                look.foreground = self.text();
                paired = false;
            }
            if face.foreground.is_some() {
                paired = face.background.is_some();
            }
            if name == crate::layout::CURSOR {
                look.foreground = self.base();
            }
            look.foreground = face.foreground.unwrap_or(look.foreground);
            look.background = face.background.or(look.background);
            // Of "bold" and a weight, what is laid on top counts.
            if face.bold {
                (look.bold, look.weight) = (true, None);
            }
            if face.weight.is_some() {
                (look.bold, look.weight) = (false, face.weight);
            }
            look.italic |= face.italic;
            look.underline |= face.underline;
            look.strikethrough |= face.strikethrough;
            look.scale = look.scale.max(face.scale);
            if let Some(family) = &face.family {
                let at = self.families().iter().position(|named| named == family);
                look.family = at.and_then(|at| u8::try_from(at).ok());
            }
        }
        look
    }

    /// The families the faces of the theme in force name, in order, each once.
    pub fn families(&self) -> Vec<&'a str> {
        let faces = self
            .theme()
            .into_iter()
            .flat_map(|theme| theme.faces.values());
        let mut named: Vec<&str> = faces.filter_map(|face| face.family.as_deref()).collect();
        named.sort_unstable();
        named.dedup();
        named
    }

    /// The family a [`Look::family`] stands for.
    pub fn family(&self, index: u8) -> Option<&'a str> {
        self.families().get(usize::from(index)).copied()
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
            .size("line-height", 24., 6., 200.)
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
            italic: self.written("font-style") == Some("italic"),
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
            title_bar: self.switch("title-bar", true),
            scrollbar: self.switch("scrollbar", false),
            prompt_on_top: self.written("prompt-position") == Some("top"),
            opacity: self.size("window-opacity", 100., 20., 100.) / 100.,
            blur: self.switch("window-blur", false),
            window_size: Some((
                self.size("window-width", 0., 0., 10_000.),
                self.size("window-height", 0., 0., 10_000.),
            ))
            .filter(|&size| size != (0., 0.)),
            border: self.size("border-width", 1., 0., 16.),
            popup_radius: self.size("popup-radius", 10., 0., 64.),
            // Nothing, where there is none: no other height of it is below a row's.
            status_line: match self.switch("status-line", true) {
                true => fits(self.size("status-line-height", 32., 0., 200.), interface),
                false => 0.,
            },
            status_nano: self.written("status-line-style") != Some("classic"),
            status_top: match self.written("status-line-position") {
                Some("top") => true,
                Some("bottom") => false,
                _ => self.written("status-line-style") != Some("classic"),
            },
            workspace_label: self
                .written("workspace-label")
                .unwrap_or("{number} {name}")
                .to_owned(),
            message_area: fits(self.size("message-area-height", 30., 0., 200.), interface),
            menu_row: fits(self.size("menu-row-height", 28., 6., 200.), interface),
            cursor: CursorShape::written(self.written("cursor-shape")),
            cursor_line: CursorLine::written(self.written("cursorline")),
            cursor_line_unfocused: self.switch("cursorline-unfocused", false),
            margin: self.size("margin-width", 2., 0., 64.) as usize,
            line_numbers: LineNumbers::written(self.written("line-numbers")),
            cursor_blink: self.switch("cursor-blink", false),
            smooth_scrolling: self.switch("smooth-scrolling", true),
            whitespace: self.switch("show-whitespace", false),
            indent_guides: self.size("indent-guides", 0., 0., 16.) as usize,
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

    #[test]
    fn a_colour_that_would_not_show_is_taken_toward_the_text() {
        let (white, black, faint) = (0xffffff, 0x000000, 0xeeeeee);
        assert_eq!(legible(black, white, black), black);
        let shown = legible(faint, white, black);
        assert!(shown != faint && shown != black);
        assert_eq!(legible(faint, white, faint), faint);
    }

    #[test]
    fn plugin_faces_look_as_the_theme_faces_they_stand_for() {
        let style = style();
        let palette = Palette::new(&style, false);
        // `ui-muted` has no face of its own in the theme, so it takes `muted`.
        assert_eq!(palette.foreground("ui-muted"), 6);
        assert_eq!(palette.foreground("ui-text"), 2);
        // The toolkit's faces do too, so that a theme made before them keeps working.
        assert_eq!(palette.foreground("ui-title"), 6);
        assert_eq!(palette.foreground("ui-button-ghost"), 6);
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
    fn a_theme_that_is_not_there_is_named() {
        let mut style = style();
        assert!(Palette::new(&style, true).missing_themes().is_empty());
        let name = Value::Text("nowhere".to_owned());
        style.settings.insert("theme-dark".to_owned(), name);
        style.dark = None;
        assert_eq!(Palette::new(&style, false).missing_themes(), ["nowhere"]);
        // The other theme serves meanwhile.
        assert_eq!(Palette::new(&style, true).base(), 1);
    }

    #[test]
    fn the_window_is_drawn_as_the_settings_say_within_bounds() {
        let mut style = style();
        let metrics = Palette::new(&style, false).metrics();
        assert!(metrics.title_bar && !metrics.blur);
        assert_eq!((metrics.opacity, metrics.window_size), (1., None));
        let mut set = |name: &str, value| style.settings.insert(name.to_owned(), value);
        set("title-bar", Value::Bool(false));
        set("status-line", Value::Bool(false));
        set("workspace-label", Value::Text("{name}".to_owned()));
        set("window-opacity", Value::Integer(0));
        set("window-width", Value::Integer(1200));
        let metrics = Palette::new(&style, false).metrics();
        assert!(!metrics.title_bar);
        assert_eq!(
            (metrics.status_line, metrics.workspace_label.as_str()),
            (0., "{name}")
        );
        // Never so clear that nothing can be seen, and one side may be left alone.
        assert_eq!(metrics.opacity, 0.2);
        assert_eq!(metrics.window_size, Some((1200., 0.)));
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
        assert_eq!((metrics.font_size, metrics.line_height), (14., 24.));
    }

    #[test]
    fn a_colour_chosen_for_what_is_behind_the_text_goes_with_it() {
        let style = Style {
            light: Some(theme(
                "day",
                &[
                    ("text", Some(1), None),
                    ("keyword", Some(2), None),
                    ("badge", Some(3), Some(4)),
                    ("selection", None, Some(5)),
                ],
            )),
            ..Style::default()
        };
        let palette = Palette::new(&style, false);
        let look = |faces: &[&str]| {
            let look = palette.look(faces.iter().copied());
            (look.foreground, look.background)
        };
        assert_eq!(look(&["badge"]), (3, Some(4)));
        assert_eq!(look(&["badge", "selection"]), (1, Some(5)));
        // A colour of its own stays, as does one a later face gives.
        assert_eq!(look(&["keyword", "selection"]), (2, Some(5)));
        assert_eq!(look(&["badge", "keyword", "selection"]), (2, Some(5)));
    }

    #[test]
    fn of_bold_and_a_weight_the_face_on_top_counts() {
        let mut day = theme(
            "day",
            &[
                ("text", Some(1), None),
                ("badge", Some(3), Some(4)),
                ("selection", None, Some(5)),
            ],
        );
        let face = |bold, weight| Face {
            bold,
            weight,
            ..Face::default()
        };
        day.faces.insert("heavy".to_owned(), face(true, None));
        day.faces.insert("thin".to_owned(), face(false, Some(300)));
        let style = Style {
            light: Some(day),
            ..Style::default()
        };
        let palette = Palette::new(&style, false);
        let weight = |faces: &[&str]| {
            let look = palette.look(faces.iter().copied());
            (look.bold, look.weight)
        };
        assert_eq!(weight(&["heavy", "thin"]), (false, Some(300)));
        assert_eq!(weight(&["thin", "heavy"]), (true, None));
        assert_eq!(weight(&["thin", "selection"]), (false, Some(300)));
        // A face of a weight alone leaves colours to pair as they did.
        let look = palette.look(["badge", "thin", "selection"]);
        assert_eq!((look.foreground, look.background), (1, Some(5)));
    }

    #[test]
    fn a_window_s_own_settings_change_nothing_that_has_a_size() {
        let global = Palette::new(&Style::default(), false).metrics();
        let text = |value: &str| Value::Text(value.to_owned());
        let own = BTreeMap::from([
            ("cursor-shape".to_owned(), text("bar")),
            ("cursorline".to_owned(), text("number")),
            ("cursorline-unfocused".to_owned(), Value::Bool(true)),
            ("line-numbers".to_owned(), text("relative")),
            ("font-size".to_owned(), Value::Integer(40)),
        ]);
        let wanted = Metrics {
            cursor: CursorShape::Bar,
            cursor_line: CursorLine::Number,
            cursor_line_unfocused: true,
            line_numbers: LineNumbers::Relative,
            ..global.clone()
        };
        assert_eq!(global.clone().in_window(&own), wanted);
        assert_eq!(global.clone().in_window(&BTreeMap::new()), global);
    }

    #[test]
    fn segments_have_colours_where_the_keyboard_is() {
        let face = |foreground| Face {
            foreground: Some(foreground),
            ..Face::default()
        };
        let mut theme = Theme {
            name: "plain".to_owned(),
            faces: BTreeMap::new(),
        };
        for (name, colour) in [("accent", 0x00ff00), ("error", 0xff8080)] {
            theme.faces.insert(name.to_owned(), face(colour));
        }
        let mut style = Style {
            dark: Some(theme),
            ..Style::default()
        };
        let mut one = Shown {
            text: "NORMAL".to_owned(),
            spans: Vec::new(),
            right: false,
            modified: false,
            label: false,
            name: "state".to_owned(),
            action: false,
        };
        let mut line = LineLook {
            text: 0xffffff,
            quiet: 0xcccccc,
            behind: 0x000000,
            coloured: true,
            nano: false,
        };
        let seen = |style: &Style, one: &Shown, line: &LineLook| {
            let pieces = Palette::new(style, true).segment(one, line).into_iter();
            let pieces = pieces.map(|(text, look)| (text, look.foreground, look.bold));
            pieces.collect::<Vec<_>>()
        };
        let said = |text: &str, colour, bold| (text.to_owned(), colour, bold);
        assert_eq!(seen(&style, &one, &line), [said("NORMAL", 0x00ff00, true)]);
        // The user's face for the state, then for this one, is laid over that.
        for (name, colour) in [
            ("status-state", 0x8080ff),
            ("status-state-normal", 0xffff00),
        ] {
            let theme = style.dark.as_mut().unwrap();
            theme.faces.insert(name.to_owned(), face(colour));
            assert_eq!(seen(&style, &one, &line), [said("NORMAL", colour, true)]);
        }
        one.name = "size".to_owned();
        one.right = true;
        one.spans = vec![("NOR".to_owned(), "error".to_owned())];
        let wanted = [said("NOR", 0xff8080, false), said("MAL", 0xcccccc, false)];
        assert_eq!(seen(&style, &one, &line), wanted);
        // Another window has the keyboard.
        line.coloured = false;
        let wanted = wanted.map(|(text, _, _)| (text, 0xcccccc, false));
        assert_eq!(seen(&style, &one, &line), wanted);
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
        assert!(!metrics.italic);
        let value = Value::Text("italic".to_owned());
        style.settings.insert("font-style".to_owned(), value);
        assert!(Palette::new(&style, false).metrics().italic);
        assert_eq!(metrics.cursor_line, CursorLine::Row);
        assert!(!metrics.cursor_line_unfocused);
        assert_eq!(metrics.line_numbers, LineNumbers::Absolute);
        for (written, kind) in [
            ("relative", LineNumbers::Relative),
            ("off", LineNumbers::Off),
        ] {
            let value = Value::Text(written.to_owned());
            style.settings.insert("line-numbers".to_owned(), value);
            let metrics = Palette::new(&style, false).metrics();
            assert_eq!(metrics.line_numbers, kind);
        }
        for (written, kind) in [
            ("text", CursorLine::Text),
            ("number", CursorLine::Number),
            ("off", CursorLine::Off),
            ("sideways", CursorLine::Row),
        ] {
            let value = Value::Text(written.to_owned());
            style.settings.insert("cursorline".to_owned(), value);
            let metrics = Palette::new(&style, false).metrics();
            assert_eq!(metrics.cursor_line, kind);
        }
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
