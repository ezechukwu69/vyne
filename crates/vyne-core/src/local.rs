//! Settings that differ by mode or buffer: rules that scripts declare as data, worked
//! out as a view is made. See `docs/features/style.md`.

use std::collections::BTreeMap;

use crate::editor::{BufferMatch, OpenBuffer};
use crate::git::GIT_SETTING;
use crate::language::LANGUAGE_SERVERS_SETTING;
use crate::style::Setting;
use crate::syntax::GRAMMAR_SETTING;
use crate::wrap::{TAB_WIDTH_SETTING, WRAP_KEEPS_INDENT_SETTING, WRAP_SETTING};

/// The most such rules there may be.
pub const LOCAL_SETTINGS: usize = 2000;

/// Those of Vyne's settings that may differ from one buffer to another. None of them
/// changes the size of a character or a line, which a client lays all windows out by.
pub const LOCAL_NAMES: [&str; 34] = [
    AUTO_PAIRS_SETTING,
    CODE_LENSES_SETTING,
    SELF_INSERT_SETTING,
    "comment-string",
    COMPLETION_SETTING,
    COMPLETION_CHARACTERS_SETTING,
    "indent-unit",
    "cursor-blink",
    "cursor-shape",
    "cursorline",
    "cursorline-unfocused",
    "documentation-at-cursor",
    "editing-state",
    "fill-column",
    FORMAT_ON_TYPE_SETTING,
    GIT_SETTING,
    GRAMMAR_SETTING,
    "indent-guides",
    INLAY_HINTS_SETTING,
    INLINE_DIAGNOSTICS_SETTING,
    INLINE_DIAGNOSTICS_LINES_SETTING,
    INLINE_DIAGNOSTICS_STYLE_SETTING,
    LANGUAGE_SERVERS_SETTING,
    "line-numbers",
    crate::markdown_live::LIVE_SETTING,
    SCROLL_MARGIN_SETTING,
    "show-whitespace",
    SIGNATURE_HELP_SETTING,
    SMART_INDENT_SETTING,
    "symbol-highlights",
    TAB_WIDTH_SETTING,
    WRAP_SETTING,
    WRAP_KEEPS_INDENT_SETTING,
    FOLD_MARKERS_SETTING,
];

/// The characters typed in pairs, two by two.
pub const AUTO_PAIRS_SETTING: &str = "auto-pairs";
/// Whether a typed key that nothing is bound to goes into the text.
pub const SELF_INSERT_SETTING: &str = "self-insert";

/// Whether lines are indented around brackets, and where a grammar has no rules.
pub const SMART_INDENT_SETTING: &str = "smart-indent";

/// Whether what language servers say is written in the text.
pub const INLINE_DIAGNOSTICS_SETTING: &str = "inline-diagnostics";

/// Which lines have it written: `all`, or `current` for the cursor's only.
pub const INLINE_DIAGNOSTICS_LINES_SETTING: &str = "inline-diagnostics-lines";

/// Whether the gutter marks the lines that start a part that may be folded.
pub const FOLD_MARKERS_SETTING: &str = "fold-markers";

/// Where they are written: `end` of their lines, or `under` them on rows of their own that point
/// at the column.
pub const INLINE_DIAGNOSTICS_STYLE_SETTING: &str = "inline-diagnostics-style";

/// Whether what language servers offer beside lines is shown.
pub const CODE_LENSES_SETTING: &str = "code-lenses";

/// Whether language servers lay out text as it is typed.
pub const FORMAT_ON_TYPE_SETTING: &str = "format-on-type";

/// Whether what language servers would say of the code is written beside lines.
pub const INLAY_HINTS_SETTING: &str = "inlay-hints";

/// Whether a signature is asked for as arguments are typed.
pub const SIGNATURE_HELP_SETTING: &str = "signature-help";

/// Whether candidates for the word at the cursor are offered as it is typed.
pub const COMPLETION_SETTING: &str = "completion";

/// The characters beside letters and digits that words to complete are made of.
pub const COMPLETION_CHARACTERS_SETTING: &str = "completion-characters";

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

#[derive(Clone, Debug)]
struct Rule {
    key: LocalKey,
    buffers: BufferMatch,
    value: Setting,
}

/// The rules in the order declared.
#[derive(Clone, Debug, Default)]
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

    /// The grammar named for a file that is not open, by the same rules that rank
    /// them for a buffer: its name, then the directory it is under, then a pattern
    /// its name matches, then its major mode, the deepest and latest counting most.
    pub(crate) fn grammar_of(&self, file: &std::path::Path, major: Option<&str>) -> Option<&str> {
        let name = file.file_name()?.to_str()?;
        let mut best: Option<((u8, usize), &str)> = None;
        for rule in self
            .0
            .iter()
            .filter(|rule| rule.key.name == GRAMMAR_SETTING)
        {
            let Setting::Text(value) = &rule.value else {
                continue;
            };
            let rank = match &rule.buffers {
                BufferMatch::Any => (0, 0),
                BufferMatch::Name(wanted) if wanted == name => (5, 0),
                BufferMatch::Under(directory) if file.starts_with(directory) => {
                    (4, directory.components().count())
                }
                BufferMatch::Pattern(pattern) if pattern.is_match(name) => (3, 0),
                BufferMatch::Mode(mode) if major == Some(mode.as_str()) => (2, 0),
                _ => continue,
            };
            if best.is_none_or(|(held, _)| rank >= held) {
                best = Some((rank, value));
            }
        }
        best.map(|(_, value)| value)
    }

    /// Whether a setting differs in any buffers at all.
    pub(crate) fn names(&self, name: &str) -> bool {
        self.0.iter().any(|rule| rule.key.name == name)
    }

    /// The settings that differ in a buffer. A rule for the buffer's name counts
    /// before one for a directory its file is under, the deepest such first, that
    /// before one for a minor mode, that before one for its major mode, and that
    /// before one for a pattern its name matches; of two alike, the later declared.
    /// For the grammar a pattern counts before the modes, as it picks out some of
    /// a mode's files.
    pub(crate) fn of<'a>(&'a self, open: &'a OpenBuffer) -> BTreeMap<&'a str, &'a Setting> {
        let mut found: BTreeMap<&str, ((u8, usize), &Setting)> = BTreeMap::new();
        // What `.editorconfig` says of the file counts before what is said of its
        // kind, and after what is said of this buffer or its directory.
        for (name, value) in &open.file_settings {
            found.insert(name, ((3, 1), value));
        }
        for rule in self.0.iter().filter(|rule| rule.buffers.holds(open)) {
            let name = rule.key.name.as_str();
            let rank = match &rule.buffers {
                BufferMatch::Name(_) => (5, 0),
                BufferMatch::Under(directory) => (4, directory.components().count()),
                BufferMatch::Pattern(_) if name == GRAMMAR_SETTING => (3, 0),
                BufferMatch::Mode(mode) if open.modes().major.as_ref() != Some(mode) => (2, 0),
                BufferMatch::Mode(_) => (1, 0),
                _ => (0, 0),
            };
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
