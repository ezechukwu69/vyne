//! Named faces and the settings clients draw with.
//!
//! Views never hold colours, fonts or sizes. What they are is said here, by Scheme
//! (`theme.scm`), and sent to the clients that can use it. See
//! `docs/features/style.md`.

use std::collections::BTreeMap;

/// How text in one face looks. What is absent is that of the text beneath.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// `0xRRGGBB`.
    pub foreground: Option<u32>,
    /// `0xRRGGBB`.
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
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
}

/// The setting naming the theme for a light appearance.
pub const LIGHT_THEME: &str = "theme-light";
/// The setting naming the theme for a dark appearance.
pub const DARK_THEME: &str = "theme-dark";

/// The themes there are and the settings in force.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    themes: BTreeMap<String, Theme>,
    settings: BTreeMap<String, Setting>,
}

impl Style {
    /// Applies a change, and says whether anything is different.
    pub(crate) fn apply(&mut self, change: StyleChange) -> bool {
        match change {
            StyleChange::Theme(theme) => {
                let before = self.themes.insert(theme.name.clone(), theme.clone());
                before.as_ref() != Some(&theme)
            }
            StyleChange::Setting { name, value } => {
                let before = self.settings.insert(name, value.clone());
                before.as_ref() != Some(&value)
            }
        }
    }

    pub fn theme(&self, name: &str) -> Option<&Theme> {
        self.themes.get(name)
    }

    /// The theme a setting such as [`DARK_THEME`] names, if there is one so named.
    pub fn chosen(&self, setting: &str) -> Option<&Theme> {
        match self.settings.get(setting) {
            Some(Setting::Text(name)) => self.theme(name),
            _ => None,
        }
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
