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
    ("bg", 0x0f1115, 0xffffff),
    ("surface", 0x151821, 0xf5f6f8),
    ("raised", 0x1c2029, 0xeef0f4),
    ("current-line", 0x171b23, 0xf2f4f7),
    ("selection", 0x22403a, 0xcdeedd),
    ("border", 0x262b36, 0xe1e4ea),
    ("text", 0xe4e7ee, 0x1a1e27),
    ("muted", 0xa2aaba, 0x4b5365),
    ("subtle", 0x6f788a, 0x737c8d),
    ("accent", 0x6ee7a8, 0x0f7048),
    ("cursor", 0x8cf0bc, 0x0f7a4d),
    ("error", 0xff7a85, 0xb4232c),
    ("warning", 0xf2c97d, 0x805000),
    ("info", 0x74b8ff, 0x1857b0),
    ("success", 0x6ee7a8, 0x0f7048),
    ("keyword", 0xc7a0ff, 0x6f35b0),
    ("function", 0x74b8ff, 0x1857b0),
    ("type", 0x5fdccd, 0x0a655f),
    ("string", 0xbfe085, 0x43650a),
    ("number", 0xffab7a, 0x9a420a),
    ("comment", 0x868fa2, 0x5a6272),
    ("diff-added", 0x132b22, 0xdff3e6),
    ("diff-removed", 0x331c24, 0xfbe3e4),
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
            line_height: 22,
        }
    }
}
