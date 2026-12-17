//! Repeat maps: after a command that one of them holds, its keys work alone until any
//! other key is pressed, and that key then does what it always does. A map is a
//! keymap named `repeat:` and its name, and what it holds are the commands bound in it.
//! See `docs/site/repeat-maps.md`.

use std::collections::BTreeMap;

use super::{Editor, SessionId};
use crate::{Key, Keymap, Lookup, Setting};

/// What the name of every repeat map begins with.
pub const PREFIX: &str = "repeat:";

/// The setting that says whether repeat maps work.
pub const SETTING: &str = "repeat-mode";

/// The repeat map a command is bound in, by the name of its keymap.
pub fn map_of<'a>(maps: &'a BTreeMap<String, Keymap>, command: &str) -> Option<&'a str> {
    maps.iter()
        .filter(|(name, _)| name.starts_with(PREFIX))
        .find(|(_, map)| map.bindings().any(|(_, bound)| bound == command))
        .map(|(name, _)| name.as_str())
}

/// The command a key runs in a repeat map.
pub fn command_of<'a>(maps: &'a BTreeMap<String, Keymap>, map: &str, key: Key) -> Option<&'a str> {
    match maps.get(map)?.lookup(&[key]) {
        Lookup::Command(command) => Some(command),
        _ => None,
    }
}

/// What the echo area says while a map is active: its keys.
pub fn hint(map: &Keymap) -> String {
    let keys: Vec<String> = map
        .bindings()
        .map(|(keys, _)| {
            keys.iter()
                .map(Key::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    format!("Repeat with {}", keys.join(", "))
}

impl Editor {
    /// Whether keys may be taken by a repeat map just now: it is on, nothing else is
    /// reading keys, and the buffer is not in one of Evil's states, whose keys are the
    /// letters a map would take.
    fn repeating_allowed(&self, session: SessionId) -> bool {
        let Some(state) = self.sessions.get(&session) else {
            return false;
        };
        let evil = self.buffers.get(&state.window.buffer).is_some_and(|open| {
            open.modes
                .layers()
                .any(|mode| mode.starts_with("evil-") && mode != "evil-emacs-mode")
        });
        self.style.setting(SETTING) != Some(&Setting::Bool(false))
            && !evil
            && state.prompt.is_none()
            && state.search.is_none()
            && state.menu.is_none()
            && state.reading.is_none()
            && state.pending.is_empty()
    }

    /// The command a key runs in the repeat map that is active, if there is one.
    pub(super) fn repeat_key(&self, session: SessionId, map: &str, key: Key) -> Option<String> {
        if !self.repeating_allowed(session) {
            return None;
        }
        command_of(&self.keymaps, map, key).map(str::to_owned)
    }

    /// Makes the map a command that has just run is in the active one.
    pub(super) fn repeat_enter(&mut self, session: SessionId, command: &str) {
        if !self.repeating_allowed(session) {
            return;
        }
        let Some(map) = map_of(&self.keymaps, command).map(str::to_owned) else {
            return;
        };
        let text = hint(&self.keymaps[&map]);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        // A command that said something keeps the line.
        if state.echo.is_none() {
            state.echo = Some(text);
        }
        state.repeating = Some(map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maps() -> BTreeMap<String, Keymap> {
        let mut windows = Keymap::default();
        windows.bind("o", "other-window").unwrap();
        windows.bind("O", "other-window-backward").unwrap();
        let mut undo = Keymap::default();
        undo.bind("u", "undo").unwrap();
        // A keymap that is not a repeat map holds commands too.
        let mut other = Keymap::default();
        other.bind("q", "quit-window").unwrap();
        BTreeMap::from([
            ("repeat:windows".to_owned(), windows),
            ("repeat:undo".to_owned(), undo),
            ("other".to_owned(), other),
        ])
    }

    #[test]
    fn a_command_enters_the_map_it_is_bound_in_and_no_other() {
        let maps = maps();
        assert_eq!(map_of(&maps, "other-window"), Some("repeat:windows"));
        assert_eq!(map_of(&maps, "undo"), Some("repeat:undo"));
        assert_eq!(map_of(&maps, "quit-window"), None);
        assert_eq!(map_of(&maps, "kill-line"), None);
    }

    #[test]
    fn the_keys_of_the_active_map_run_and_others_are_not_taken() {
        let maps = maps();
        let key = |text: &str| Key::sequence(text).unwrap()[0];
        assert_eq!(
            command_of(&maps, "repeat:windows", key("o")),
            Some("other-window")
        );
        assert_eq!(
            command_of(&maps, "repeat:windows", key("O")),
            Some("other-window-backward")
        );
        // The key of another map, and one nothing is bound to, are left to run as usual.
        assert_eq!(command_of(&maps, "repeat:windows", key("u")), None);
        assert_eq!(command_of(&maps, "repeat:windows", key("x")), None);
        assert_eq!(command_of(&maps, "repeat:gone", key("o")), None);
    }

    #[test]
    fn the_hint_lists_the_keys() {
        assert_eq!(hint(&maps()["repeat:windows"]), "Repeat with O, o");
    }
}
