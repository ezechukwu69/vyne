//! Named faces and the settings clients draw with.
//!
//! Views never hold colours, fonts or sizes. What they are is said here, by Scheme
//! (`theme.scm`), and sent to the clients that can use it. See
//! `docs/features/style.md`.

use std::collections::{BTreeMap, HashSet};

/// How text in one face looks. What is absent is that of the text beneath.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// `0xRRGGBB`.
    pub foreground: Option<u32>,
    /// `0xRRGGBB`.
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// From 100, the thinnest, to 900. Said, it counts instead of `bold`.
    pub weight: Option<u16>,
    /// Size relative to the editor's, in hundredths from 100 to 300: 130 is 1.3 times.
    pub scale: Option<u16>,
    /// A font family instead of the editor's.
    pub family: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    /// Whether it is made for a dark appearance.
    pub dark: bool,
    pub faces: BTreeMap<String, Face>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Bool(bool),
    Integer(i64),
    Text(String),
}

/// A change to the style, as a script declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleChange {
    /// Add this theme, in place of any of its name.
    Theme(Theme),
    Setting {
        name: String,
        value: Setting,
    },
    /// Give a face this look in every theme, or with none the look each theme gives
    /// it again.
    Face {
        name: String,
        face: Option<Face>,
    },
    /// Give a face this look in the themes that say nothing of it.
    DefaultFace {
        name: String,
        face: Face,
    },
}

/// The setting naming the theme for a light appearance.
pub const LIGHT_THEME: &str = "theme-light";
/// The setting naming the theme for a dark appearance.
pub const DARK_THEME: &str = "theme-dark";

/// How tall a line is, in hundredths of a base line: the largest scale of the faces
/// covering any of its text, never under 100. Signs, notes and popup rows ignore it.
pub fn line_weight(scales: impl IntoIterator<Item = Option<u16>>) -> u16 {
    scales.into_iter().flatten().fold(100, u16::max)
}

/// The themes there are and the settings in force.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// The themes as they are used: with the user's own faces.
    themes: BTreeMap<String, Theme>,
    /// The themes as they were declared.
    declared: BTreeMap<String, Theme>,
    /// The faces that look the same in every theme.
    faces: BTreeMap<String, Face>,
    /// The looks of faces in themes that give them none.
    defaults: BTreeMap<String, Face>,
    settings: BTreeMap<String, Setting>,
    /// The theme being tried out, drawn with in place of those the settings name.
    previewed: Option<String>,
    /// [`Style::has_families`], found at each change: asked of every run of lines.
    families: bool,
    /// The name of every face some theme gives a look, found when themes or faces
    /// change: [`Style::has_face`] is asked of every highlight of every view.
    named: HashSet<String>,
}

impl Style {
    /// Applies a change, and says whether anything is different.
    pub(crate) fn apply(&mut self, change: StyleChange) -> bool {
        let faces_changed = !matches!(change, StyleChange::Setting { .. });
        let changed = self.change(change);
        if faces_changed {
            let themes = self.themes.values();
            self.named = themes
                .flat_map(|theme| theme.faces.keys().cloned())
                .collect();
        }
        let themed = self.themes.values().flat_map(|theme| theme.faces.values());
        let mut all = themed
            .chain(self.faces.values())
            .chain(self.defaults.values());
        self.families = all.any(|face| face.family.is_some());
        changed
    }

    fn change(&mut self, change: StyleChange) -> bool {
        match change {
            StyleChange::Theme(theme) => {
                let name = theme.name.clone();
                self.declared.insert(name.clone(), theme);
                self.dress(&name)
            }
            StyleChange::Face { name, face } => {
                match face {
                    Some(face) => self.faces.insert(name, face),
                    None => self.faces.remove(&name),
                };
                self.dress_all()
            }
            StyleChange::DefaultFace { name, face } => {
                self.defaults.insert(name, face);
                self.dress_all()
            }
            StyleChange::Setting { name, value } => {
                let before = self.settings.insert(name, value.clone());
                before.as_ref() != Some(&value)
            }
        }
    }

    fn dress_all(&mut self) -> bool {
        let themes: Vec<String> = self.declared.keys().cloned().collect();
        let mut changed = false;
        for theme in themes {
            changed |= self.dress(&theme);
        }
        changed
    }

    /// Puts the default faces under a theme's own and the user's over them, and says
    /// whether that made it different.
    fn dress(&mut self, name: &str) -> bool {
        let Some(mut theme) = self.declared.get(name).cloned() else {
            return false;
        };
        let mut faces = self.defaults.clone();
        faces.append(&mut theme.faces);
        faces.extend(
            self.faces
                .iter()
                .map(|(name, face)| (name.clone(), face.clone())),
        );
        theme.faces = faces;
        let before = self.themes.insert(name.to_owned(), theme);
        before.as_ref() != self.themes.get(name)
    }

    /// Tries out the theme of a name, or none, and says whether that is a change.
    pub(crate) fn preview(&mut self, name: Option<String>) -> bool {
        let changed = self.previewed != name;
        self.previewed = name;
        changed
    }

    pub fn theme(&self, name: &str) -> Option<&Theme> {
        self.themes.get(name)
    }

    /// The theme a setting such as [`DARK_THEME`] names, if there is one so named.
    pub fn chosen(&self, setting: &str) -> Option<&Theme> {
        let previewed = self.previewed.as_deref();
        if let Some(theme) = previewed.and_then(|name| self.theme(name)) {
            return Some(theme);
        }
        match self.settings.get(setting) {
            Some(Setting::Text(name)) => self.theme(name),
            _ => None,
        }
    }

    /// The names of the faces that some theme, or all of them, give a look.
    pub fn face_names(&self) -> Vec<String> {
        let themed = self.themes.values().flat_map(|theme| theme.faces.keys());
        let all = themed.chain(self.faces.keys()).chain(self.defaults.keys());
        let named: std::collections::BTreeSet<&String> = all.collect();
        named.into_iter().cloned().collect()
    }

    /// The look the user, the defaults or else some theme give a face.
    // shortcut: the client's appearance is not known here, so of themes that differ
    // in a face's size or family the first is taken.
    pub fn face_of(&self, name: &str) -> Option<&Face> {
        let own = self.faces.get(name).or_else(|| self.defaults.get(name));
        own.or_else(|| self.themes.values().find_map(|theme| theme.faces.get(name)))
    }

    /// The scale some theme, or all, give a face, in hundredths.
    pub fn scale_of(&self, name: &str) -> Option<u16> {
        self.face_of(name).and_then(|face| face.scale)
    }

    /// Whether any face is given a family of its own.
    pub fn has_families(&self) -> bool {
        self.families
    }

    /// Whether any theme gives a face of this name a look.
    pub fn has_face(&self, name: &str) -> bool {
        self.named.contains(name)
    }

    pub fn setting(&self, name: &str) -> Option<&Setting> {
        self.settings.get(name)
    }

    pub fn settings(&self) -> impl Iterator<Item = (&str, &Setting)> {
        self.settings
            .iter()
            .map(|(name, value)| (name.as_str(), value))
    }
}

#[cfg(test)]
mod tests {
    use super::{Face, Style, StyleChange, Theme, line_weight};

    #[test]
    fn a_face_is_known_to_a_theme_once_one_has_it_and_not_after_it_goes() {
        let mut style = Style::default();
        let theme = |faces: &[&str]| {
            StyleChange::Theme(Theme {
                name: "dim".to_owned(),
                dark: true,
                faces: faces
                    .iter()
                    .map(|face| ((*face).to_owned(), Face::default()))
                    .collect(),
            })
        };
        assert!(!style.has_face("syntax.keyword"));
        style.apply(theme(&["syntax.keyword"]));
        assert!(style.has_face("syntax.keyword"));
        assert!(!style.has_face("syntax.string"));
        style.apply(theme(&["syntax.string"]));
        assert!(style.has_face("syntax.string") && !style.has_face("syntax.keyword"));
    }

    #[test]
    fn families_are_known_as_faces_change() {
        let mut style = Style::default();
        let face = |family: Option<&str>| StyleChange::Face {
            name: "prose".to_owned(),
            face: Some(Face {
                family: family.map(str::to_owned),
                ..Face::default()
            }),
        };
        style.apply(face(Some("Georgia")));
        assert!(style.has_families());
        style.apply(face(None));
        assert!(!style.has_families());
    }

    #[test]
    fn a_line_is_as_tall_as_its_largest_face_and_never_under_one() {
        assert_eq!(line_weight([]), 100);
        assert_eq!(line_weight([None, None]), 100);
        assert_eq!(line_weight([Some(130), None, Some(200), Some(150)]), 200);
        assert_eq!(line_weight([Some(100)]), 100);
    }
}
