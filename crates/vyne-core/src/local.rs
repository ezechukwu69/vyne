//! Settings that differ by mode or buffer: rules that scripts declare as data, worked
//! out as a view is made. See `docs/features/style.md`.

use std::collections::BTreeMap;

use crate::editor::{BufferMatch, OpenBuffer};
use crate::style::Setting;
use crate::wrap::WRAP_SETTING;

/// The most such rules there may be.
pub const LOCAL_SETTINGS: usize = 200;

/// Those of Vyne's settings that may differ from one buffer to another. None of them
/// changes the size of a character or a line, which a client lays all windows out by.
pub const LOCAL_NAMES: [&str; 10] = [
    "cursor-blink",
    "cursor-shape",
    "cursorline",
    "cursorline-unfocused",
    "documentation-at-cursor",
    "indent-guides",
    "line-numbers",
    SCROLL_MARGIN_SETTING,
    "show-whitespace",
    WRAP_SETTING,
];

/// How many lines a window keeps above and below the cursor.
pub const SCROLL_MARGIN_SETTING: &str = "scroll-margin";

/// Which buffers a rule is about, as a script wrote it, and the setting.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalKey {
    pub kind: String,
    pub value: String,
    pub name: String,
}

/// Something a script declares about a setting in some buffers.
#[derive(Clone, Debug)]
pub enum LocalChange {
    /// In the buffers the matcher is about, the setting has this value.
    Set {
        key: LocalKey,
        buffers: BufferMatch,
        value: Setting,
    },
    Unset(LocalKey),
}

#[derive(Debug)]
struct Rule {
    key: LocalKey,
    buffers: BufferMatch,
    value: Setting,
}

/// The rules in the order declared.
#[derive(Debug, Default)]
pub struct Locals(Vec<Rule>);

impl Locals {
    pub(crate) fn apply(&mut self, change: LocalChange) {
        let key = match &change {
            LocalChange::Set { key, .. } | LocalChange::Unset(key) => key,
        };
        self.0.retain(|rule| rule.key != *key);
        if let LocalChange::Set {
            key,
            buffers,
            value,
        } = change
        {
            self.0.push(Rule {
                key,
                buffers,
                value,
            });
        }
    }

    /// The settings that differ in a buffer. A rule for the buffer's name counts
    /// before one for a minor mode, that before one for its major mode, and that
    /// before one for a pattern its name matches; of two alike, the later declared.
    pub(crate) fn of(&self, open: &OpenBuffer) -> BTreeMap<&str, &Setting> {
        let mut found: BTreeMap<&str, (u8, &Setting)> = BTreeMap::new();
        for rule in self.0.iter().filter(|rule| rule.buffers.holds(open)) {
            let rank = match &rule.buffers {
                BufferMatch::Name(_) => 3,
                BufferMatch::Mode(mode) if open.modes().major.as_ref() != Some(mode) => 2,
                BufferMatch::Mode(_) => 1,
                _ => 0,
            };
            let name = rule.key.name.as_str();
            if found.get(name).is_none_or(|&(best, _)| rank >= best) {
                found.insert(name, (rank, &rule.value));
            }
        }
        found
            .into_iter()
            .map(|(name, (_, value))| (name, value))
            .collect()
    }
}
