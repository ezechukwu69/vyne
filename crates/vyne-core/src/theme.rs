//! Named faces and the settings clients draw with.
//!
//! Views name faces and never colours. The editor owns the theme and sends it to
//! clients, which apply what they can.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A colour as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub u32);

/// How text in one face looks. What is absent comes from the face below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Face {
    #[serde(default)]
    pub foreground: Option<Color>,
    #[serde(default)]
    pub background: Option<Color>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
}

/// The names of the faces that views use.
pub mod face {
    pub const TEXT: &str = "text";
    pub const SELECTION: &str = "selection";
    pub const CURRENT_LINE: &str = "current-line";
    pub const CURSOR: &str = "cursor";
    pub const MODE_LINE: &str = "mode-line";
    pub const MODE_LINE_INACTIVE: &str = "mode-line-inactive";
    pub const BORDER: &str = "border";
    pub const MINIBUFFER: &str = "minibuffer";
    pub const PROMPT: &str = "prompt";
    pub const CANDIDATE: &str = "candidate";
    pub const CANDIDATE_SELECTED: &str = "candidate-selected";
    pub const ANNOTATION: &str = "annotation";
    pub const MESSAGE: &str = "message";
    pub const SEARCH_MATCH: &str = "search-match";
    pub const SEARCH_CURRENT: &str = "search-current";
}

/// The colours of the design scheme, by name, for Vyne Night and Vyne Day.
const PALETTE: [(&str, u32, u32); 23] = [
    ("bg", 0x16191d, 0xfbfaf7),
    ("surface", 0x1f242a, 0xefede6),
    ("raised", 0x272d35, 0xffffff),
    ("current-line", 0x1e2328, 0xf3f1ea),
    ("selection", 0x2f4a3a, 0xd3ead7),
    ("border", 0x333a43, 0xd6d2c7),
    ("text", 0xd6dde4, 0x23272e),
    ("muted", 0x9aa5b1, 0x4f5863),
    ("subtle", 0x6e7a88, 0x767f8b),
    ("accent", 0x7fc78a, 0x246b3c),
    ("cursor", 0xa8e6a3, 0x1f6e3a),
    ("error", 0xf27983, 0xb3261e),
    ("warning", 0xe5c07b, 0x7f5200),
    ("info", 0x6cb6ff, 0x1a5aa8),
    ("success", 0x7fc78a, 0x246b3c),
    ("keyword", 0xc99cf0, 0x74389f),
    ("function", 0x6cb6ff, 0x1a5aa8),
    ("type", 0x5fd0c5, 0x0c6660),
    ("string", 0xc3d982, 0x48650f),
    ("number", 0xf0a875, 0x97460a),
    ("comment", 0x8a96a5, 0x5c6571),
    ("diff-added", 0x1f3527, 0xdcefdc),
    ("diff-removed", 0x3d2429, 0xf8dedc),
];

/// Faces made from the palette: name, foreground and background.
const DERIVED: [(&str, Option<&str>, Option<&str>); 11] = [
    (face::MODE_LINE, Some("text"), Some("surface")),
    (face::MODE_LINE_INACTIVE, Some("muted"), Some("surface")),
    (face::MINIBUFFER, Some("text"), Some("raised")),
    (face::PROMPT, Some("accent"), None),
    (face::CANDIDATE, Some("text"), Some("raised")),
    (face::CANDIDATE_SELECTED, Some("text"), Some("selection")),
    (face::ANNOTATION, Some("muted"), None),
    (face::MESSAGE, Some("muted"), None),
    (face::SEARCH_MATCH, None, Some("diff-added")),
    (face::SEARCH_CURRENT, None, Some("selection")),
    ("default", Some("text"), Some("bg")),
];

/// Faces whose colour fills the background. The rest of the palette colours text.
const BACKGROUNDS: [&str; 7] = [
    "bg",
    "surface",
    "raised",
    face::CURRENT_LINE,
    face::SELECTION,
    "diff-added",
    "diff-removed",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub faces: BTreeMap<String, Face>,
}

impl Theme {
    /// The dark theme of the design scheme.
    pub fn night() -> Self {
        Self::from_palette("Vyne Night", true)
    }

    /// The light theme of the design scheme.
    pub fn day() -> Self {
        Self::from_palette("Vyne Day", false)
    }

    fn from_palette(name: &str, dark: bool) -> Self {
        let colour = |wanted: &str| {
            let (_, night, day) = PALETTE
                .iter()
                .find(|(name, ..)| *name == wanted)
                .expect("derived faces use palette colours");
            Color(if dark { *night } else { *day })
        };
        let mut faces = BTreeMap::new();
        for (name, ..) in PALETTE {
            let mut face = Face::default();
            if BACKGROUNDS.contains(&name) {
                face.background = Some(colour(name));
            } else {
                face.foreground = Some(colour(name));
            }
            faces.insert(name.to_owned(), face);
        }
        for (name, foreground, background) in DERIVED {
            let face = Face {
                foreground: foreground.map(colour),
                background: background.map(colour),
                ..Face::default()
            };
            faces.insert(name.to_owned(), face);
        }
        Self {
            name: name.to_owned(),
            dark,
            faces,
        }
    }
}

/// How a graphical client lays text out. A terminal chooses these itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// `None` means the platform's monospace font.
    #[serde(default)]
    pub font_family: Option<String>,
    pub font_size: u16,
    pub line_height: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: 14,
            line_height: 20,
        }
    }
}
