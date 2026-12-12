//! Major and minor modes: what a buffer is edited as. Scripts declare them; the core
//! keeps which are on in each buffer, so that looking a key up never waits for a
//! script. See `docs/features/modes.md`.

use std::collections::{BTreeMap, BTreeSet};

use crate::argument::ARGUMENT_KEYS;
use crate::editor::COMPLETION_KEYS;
use crate::prompt::MINIBUFFER;
use crate::search::SEARCH_KEYS;
use crate::status::STATUS_HOOK;

/// The hook run for a buffer that the user is saving, before it is written.
pub const BEFORE_SAVE_HOOK: &str = "before-save-hook";

/// The hook run for a buffer once it has been written to its file, unless it was
/// hooks that asked for the write.
pub const FILE_SAVED_HOOK: &str = "file-saved-hook";

/// The hook run for a buffer made for a file that was opened.
pub const FILE_OPENED_HOOK: &str = "file-opened-hook";

/// The hook run for a session when a client attaches.
pub const SESSION_STARTED_HOOK: &str = "session-started-hook";

/// The hook run for a session once the buffer its keyboard is on has changed.
pub const BUFFER_SWITCHED_HOOK: &str = "buffer-switched-hook";

/// The hook run for the session that killed a buffer.
pub const BUFFER_KILLED_HOOK: &str = "buffer-killed-hook";

/// Run after the text a session looks at has changed.
pub const TEXT_CHANGED_HOOK: &str = "text-changed-hook";
/// Run after a session's cursor has moved, or its window has turned to another buffer.
pub const CURSOR_MOVED_HOOK: &str = "cursor-moved-hook";
/// Run once what is said to be wrong, in a buffer or a file, has changed.
pub const DIAGNOSTICS_CHANGED_HOOK: &str = "diagnostics-changed-hook";
/// Run once a user who was doing something has paused.
/// Run for what a debug adapter says, other than output, and when a debug session ends.
pub const DEBUG_EVENT_HOOK: &str = "debug-event-hook";
pub const IDLE_HOOK: &str = "idle-hook";
/// Run after a command, with the name of the last one as its data.
pub const POST_COMMAND_HOOK: &str = "post-command-hook";
/// Run when a directory a shown buffer watches has changed, with the buffer's name
/// and the directory.
pub const DIRECTORY_CHANGED_HOOK: &str = "directory-changed-hook";
/// Those that follow typing, and run beside it.
pub(crate) const BESIDE: [&str; 5] = [
    TEXT_CHANGED_HOOK,
    CURSOR_MOVED_HOOK,
    POST_COMMAND_HOOK,
    IDLE_HOOK,
    STATUS_HOOK,
];

/// The hooks there are besides those of modes ([`mode_hook`] and [`exit_hook`]).
pub const HOOKS: [&str; 14] = [
    TEXT_CHANGED_HOOK,
    CURSOR_MOVED_HOOK,
    POST_COMMAND_HOOK,
    IDLE_HOOK,
    SESSION_STARTED_HOOK,
    BUFFER_SWITCHED_HOOK,
    BUFFER_KILLED_HOOK,
    FILE_OPENED_HOOK,
    BEFORE_SAVE_HOOK,
    FILE_SAVED_HOOK,
    DIRECTORY_CHANGED_HOOK,
    STATUS_HOOK,
    DEBUG_EVENT_HOOK,
    DIAGNOSTICS_CHANGED_HOOK,
];

/// A hook that is to run, with what it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueHook {
    pub name: String,
    pub data: Vec<String>,
}

impl DueHook {
    pub(crate) fn plain(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data: Vec::new(),
        }
    }
}

/// The hook run for a buffer when a mode is turned on in it, and for a session when
/// it comes into an input mode.
pub fn mode_hook(mode: &str) -> String {
    format!("{mode}-hook")
}

/// The hook run for a buffer when a mode is turned off in it, and for a session once
/// it has left an input mode.
pub fn exit_hook(mode: &str) -> String {
    format!("{mode}-exit-hook")
}

/// The input modes there are: what a session's keys go to for a while, whatever buffer
/// it is on. Each is named as its keymap is.
pub const INPUT_MODES: [&str; 4] = [MINIBUFFER, SEARCH_KEYS, ARGUMENT_KEYS, COMPLETION_KEYS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeKind {
    /// One to a buffer: what its text is.
    Major,
    /// Any number to a buffer, each on or off.
    Minor,
    /// One of [`INPUT_MODES`], which the core puts a session in and takes it out of.
    Input,
}

/// A mode as a script declares it. Its keys are those of the keymap of its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub name: String,
    /// What the status line calls it.
    pub title: String,
    pub kind: ModeKind,
    pub description: String,
}

/// Something a script declares about modes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModeChange {
    /// Declares a mode, replacing any of its name.
    Define(Mode),
    /// Buffers of files that match `pattern` are edited in this major mode. The
    /// pattern is a file's whole name, `*` and an ending such as `*.rs`, or `*` for
    /// whatever nothing else matches.
    Files { pattern: String, mode: String },
    /// A script has something to run for this hook.
    Hooked(String),
}

/// The modes there are.
#[derive(Clone, Debug, Default)]
pub struct Modes {
    modes: BTreeMap<String, Mode>,
    /// Patterns and their modes, the latest declared last.
    files: Vec<(String, String)>,
    hooked: BTreeSet<String>,
}

impl Modes {
    pub fn get(&self, name: &str) -> Option<&Mode> {
        self.modes.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mode> {
        self.modes.values()
    }

    /// Whether a script has anything to run for a hook.
    pub fn is_hooked(&self, hook: &str) -> bool {
        self.hooked.contains(hook)
    }

    /// Forgets that a script has anything to run for a hook, until it says so again.
    pub(crate) fn unhook(&mut self, hook: &str) {
        self.hooked.remove(hook);
    }

    /// Makes this a buffer's major mode, and returns the one it had, if another.
    pub(crate) fn set_major(
        &self,
        on: &mut BufferModes,
        name: &str,
    ) -> Result<Option<String>, String> {
        match self.get(name) {
            Some(mode) if mode.kind == ModeKind::Major => {
                let left = on.major.replace(name.to_owned());
                Ok(left.filter(|left| left != name))
            }
            _ => Err(format!("no major mode named {name}")),
        }
    }

    /// Turns a minor mode on or off in a buffer, or the other way round from how it
    /// is, and returns whether it has been turned on or off, if either.
    pub(crate) fn set_minor(
        &self,
        on: &mut BufferModes,
        name: &str,
        wanted: Option<bool>,
    ) -> Result<Option<bool>, String> {
        let minor = self.get(name).filter(|mode| mode.kind == ModeKind::Minor);
        if minor.is_none() {
            return Err(format!("no minor mode named {name}"));
        }
        let is = on.minor.iter().any(|mode| mode == name);
        let wanted = wanted.unwrap_or(!is);
        if wanted == is {
            return Ok(None);
        }
        if wanted {
            on.minor.insert(0, name.to_owned());
        } else {
            on.minor.retain(|mode| mode != name);
        }
        Ok(Some(wanted))
    }

    /// Takes a declaration. Returns whether the mode some file gets may be different.
    pub(crate) fn apply(&mut self, change: ModeChange) -> bool {
        match change {
            ModeChange::Define(mode) => {
                self.modes.insert(mode.name.clone(), mode);
                true
            }
            ModeChange::Files { pattern, mode } => {
                let entry = (pattern, mode);
                self.files.retain(|earlier| *earlier != entry);
                self.files.push(entry);
                true
            }
            ModeChange::Hooked(hook) => {
                self.hooked.insert(hook);
                false
            }
        }
    }

    /// The major mode for the file of this name, or the buffer of this name if it has
    /// no file. A whole name counts before an ending, a longer ending before a
    /// shorter one, and of two alike the later declared.
    pub fn for_name(&self, name: &str) -> Option<&str> {
        self.files
            .iter()
            .filter_map(|(pattern, mode)| {
                let major = self.get(mode)?.kind == ModeKind::Major;
                // A whole name may start with `*` too, as `*scratch*` does.
                let weight = if pattern == name {
                    usize::MAX
                } else {
                    let ending = pattern.strip_prefix('*')?;
                    name.ends_with(ending).then_some(ending.len())?
                };
                major.then_some((weight, mode.as_str()))
            })
            .max_by_key(|&(weight, _)| weight)
            .map(|(_, mode)| mode)
    }
}

/// The modes on in a buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BufferModes {
    pub major: Option<String>,
    /// The minor modes on, the latest turned on first.
    pub minor: Vec<String>,
}

impl BufferModes {
    /// The modes whose keys apply, the one looked in first first.
    pub fn layers(&self) -> impl Iterator<Item = &str> {
        self.minor
            .iter()
            .chain(self.major.as_ref())
            .map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_pattern_chooses_the_mode() {
        let mut modes = Modes::default();
        for name in ["any", "text", "notes", "readme", "scratch"] {
            modes.apply(ModeChange::Define(Mode {
                name: name.to_owned(),
                title: name.to_owned(),
                kind: ModeKind::Major,
                description: String::new(),
            }));
        }
        for (pattern, mode) in [
            ("*", "any"),
            ("*.md", "text"),
            ("*.notes.md", "notes"),
            ("README.md", "readme"),
            ("*scratch*", "scratch"),
            ("*.none", "missing"),
        ] {
            modes.apply(ModeChange::Files {
                pattern: pattern.to_owned(),
                mode: mode.to_owned(),
            });
        }
        assert_eq!(modes.for_name("a.rs"), Some("any"));
        assert_eq!(modes.for_name("a.md"), Some("text"));
        assert_eq!(modes.for_name("a.notes.md"), Some("notes"));
        assert_eq!(modes.for_name("README.md"), Some("readme"));
        assert_eq!(modes.for_name("*scratch*"), Some("scratch"));
        assert_eq!(modes.for_name("a.none"), Some("any"));
    }
}
