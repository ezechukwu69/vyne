//! Keys as the window system reports them, written as the protocol wants them: `a`,
//! `C-x`, `M-<`, `RET`.

/// One key press, apart from what Vyne has no name for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pressed<'a> {
    /// The key itself, as GPUI names it, such as `x`, `<` or `pageup`. With control
    /// or option held it is what the key shows, already shifted if it is not a
    /// letter.
    pub key: &'a str,
    /// What the key would type, if anything.
    pub typed: Option<&'a str>,
    pub control: bool,
    /// Option on macOS.
    pub meta: bool,
    /// Command on macOS, which Vyne's keys cannot express.
    pub command: bool,
}

/// GPUI's names of the keys that Vyne names too.
const NAMED: [(&str, &str); 14] = [
    ("space", "SPC"),
    ("enter", "RET"),
    ("backspace", "DEL"),
    ("tab", "TAB"),
    ("escape", "ESC"),
    ("delete", "<delete>"),
    ("left", "<left>"),
    ("right", "<right>"),
    ("up", "<up>"),
    ("down", "<down>"),
    ("home", "<home>"),
    ("end", "<end>"),
    ("pageup", "<prior>"),
    ("pagedown", "<next>"),
];

/// The one character `text` holds, if it holds one that can be typed.
fn single(text: &str) -> Option<char> {
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(c), None) if !c.is_control() && c != ' ' => Some(c),
        _ => None,
    }
}

/// How the protocol writes a key, or `None` for a key it has no way to write.
///
/// Shift is not written: it is already part of the character typed. With control or
/// option held, a shifted letter counts as the letter.
pub fn name(pressed: Pressed<'_>) -> Option<String> {
    if pressed.command {
        return None;
    }
    let named = NAMED
        .iter()
        .find(|(theirs, _)| *theirs == pressed.key)
        .map(|&(_, ours)| ours.to_owned());
    let base = match named {
        Some(named) => named,
        None if pressed.control || pressed.meta => single(pressed.key)?.to_string(),
        None => single(pressed.typed?)?.to_string(),
    };
    let control = if pressed.control { "C-" } else { "" };
    let meta = if pressed.meta { "M-" } else { "" };
    Some(format!("{control}{meta}{base}"))
}

#[cfg(test)]
mod tests {
    use vyne_core::Key;

    use super::*;

    fn plain<'a>(key: &'a str, typed: &'a str) -> Pressed<'a> {
        Pressed {
            key,
            typed: Some(typed),
            ..Pressed::default()
        }
    }

    fn control(key: &str) -> Pressed<'_> {
        Pressed {
            key,
            control: true,
            ..Pressed::default()
        }
    }

    fn meta(key: &str) -> Pressed<'_> {
        Pressed {
            key,
            meta: true,
            ..Pressed::default()
        }
    }

    /// The name, checked to be one that the editor reads back as it is written.
    fn written(pressed: Pressed<'_>) -> String {
        let name = name(pressed).unwrap_or_else(|| panic!("no name: {pressed:?}"));
        let key: Key = name.parse().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(key.to_string(), name);
        name
    }

    #[test]
    fn typing_sends_what_is_typed() {
        assert_eq!(written(plain("a", "a")), "a");
        // Shift and the layout have had their say already.
        assert_eq!(written(plain("a", "A")), "A");
        assert_eq!(written(plain(",", "<")), "<");
        assert_eq!(written(plain("q", "ๆ")), "ๆ");
        assert_eq!(written(plain("-", "-")), "-");
        assert_eq!(written(plain("space", " ")), "SPC");
    }

    #[test]
    fn modifiers_are_written_before_the_key() {
        assert_eq!(written(control("x")), "C-x");
        assert_eq!(written(control("space")), "C-SPC");
        assert_eq!(written(control("/")), "C-/");
        assert_eq!(written(control("_")), "C-_");
        assert_eq!(written(control("-")), "C--");
        // Option+Shift+comma arrives as the character it shows.
        assert_eq!(written(meta("<")), "M-<");
        // Option types a character of its own, which counts as Meta instead.
        let option_f = Pressed {
            typed: Some("ƒ"),
            ..meta("f")
        };
        assert_eq!(written(option_f), "M-f");
        let both = Pressed {
            meta: true,
            ..control("f")
        };
        assert_eq!(written(both), "C-M-f");
        assert_eq!(written(meta("backspace")), "M-DEL");
        assert_eq!(written(control("left")), "C-<left>");
    }

    #[test]
    fn keys_with_names_are_written_by_name() {
        for (theirs, ours) in NAMED {
            assert_eq!(
                written(Pressed {
                    key: theirs,
                    ..Pressed::default()
                }),
                ours
            );
        }
        // Whatever they would type.
        assert_eq!(written(plain("enter", "\n")), "RET");
        assert_eq!(written(plain("tab", "\t")), "TAB");
    }

    #[test]
    fn what_cannot_be_written_has_no_name() {
        let command = Pressed {
            command: true,
            ..plain("q", "q")
        };
        for pressed in [
            command,
            control("f5"),
            meta("insert"),
            Pressed {
                key: "f1",
                ..Pressed::default()
            },
            // A dead key, which the input method composes with the next.
            plain("'", ""),
            Pressed {
                key: "e",
                ..Pressed::default()
            },
            // More than one character is entered as text.
            plain("a", "ab"),
        ] {
            assert_eq!(name(pressed), None, "{pressed:?}");
        }
    }
}
