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
    /// Shift, written only on RET (`S-RET`): on other keys it is part of the character.
    pub shift: bool,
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
    if pressed.shift && base == "RET" && !pressed.control && !pressed.meta {
        return Some("S-RET".to_owned());
    }
    let control = if pressed.control { "C-" } else { "" };
    let meta = if pressed.meta { "M-" } else { "" };
    Some(format!("{control}{meta}{base}"))
}

/// A key of a web page, as its `KeyboardEvent` has it, as the protocol writes it, or
/// `None` for one the editor has no name for (Command's, modifiers alone, F-keys). The
/// page's script sends only Control, Option and Escape chords; `flags` is its `ctrl`,
/// `alt`, `shift` and `meta` as four characters of 0 and 1.
///
/// shortcut: shifted punctuation follows the US layout, which Option's own characters
/// (Option+Shift+comma is not `<` in the page) are mapped back through; use the layout's
/// when it matters.
pub fn from_web(flags: &str, code: &str, key: &str) -> Option<String> {
    let [control, alt, shift, command] =
        <[bool; 4]>::try_from(flags.chars().map(|flag| flag == '1').collect::<Vec<_>>()).ok()?;
    if command {
        return None;
    }
    let named = [
        ("Escape", "escape"),
        ("Enter", "enter"),
        (" ", "space"),
        ("Backspace", "backspace"),
        ("Tab", "tab"),
        ("Delete", "delete"),
        ("ArrowLeft", "left"),
        ("ArrowRight", "right"),
        ("ArrowUp", "up"),
        ("ArrowDown", "down"),
        ("Home", "home"),
        ("End", "end"),
        ("PageUp", "pageup"),
        ("PageDown", "pagedown"),
    ];
    let mut shown = String::new();
    let gpui = match named.iter().find(|(theirs, _)| *theirs == key) {
        Some(&(_, ours)) => ours,
        None => {
            // Option types characters of its own, so the key is read from its place.
            let from_place = alt.then(|| unmodified(code, shift)).flatten();
            let character = from_place.or_else(|| single(key))?;
            shown.extend(character.to_lowercase());
            &shown
        }
    };
    name(Pressed {
        key: gpui,
        typed: None,
        control,
        meta: alt,
        command: false,
        shift: false,
    })
}

/// The character of a key by its place, as on a US keyboard, with Shift or without.
fn unmodified(code: &str, shift: bool) -> Option<char> {
    let letter = code
        .strip_prefix("Key")
        .and_then(|rest| rest.chars().next());
    let digit = code
        .strip_prefix("Digit")
        .and_then(|rest| rest.chars().next());
    let pair = match code {
        "Comma" => (',', '<'),
        "Period" => ('.', '>'),
        "Slash" => ('/', '?'),
        "Semicolon" => (';', ':'),
        "Quote" => ('\'', '"'),
        "BracketLeft" => ('[', '{'),
        "BracketRight" => (']', '}'),
        "Backslash" => ('\\', '|'),
        "Minus" => ('-', '_'),
        "Equal" => ('=', '+'),
        "Backquote" => ('`', '~'),
        _ => {
            let shifted =
                digit.and_then(|digit| ")!@#$%^&*(".chars().nth(digit.to_digit(10)? as usize));
            return letter
                .or(digit.filter(|_| !shift))
                .or(shifted.filter(|_| shift));
        }
    };
    Some(if shift { pair.1 } else { pair.0 })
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
    fn shift_is_written_on_return_alone() {
        let enter = Pressed {
            key: "enter",
            shift: true,
            ..Pressed::default()
        };
        assert_eq!(written(enter), "S-RET");
        assert_eq!(
            written(Pressed {
                control: true,
                ..enter
            }),
            "C-RET"
        );
        assert_eq!(
            written(Pressed {
                key: "tab",
                ..enter
            }),
            "TAB"
        );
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

    #[test]
    fn a_web_page_key_is_written_as_the_editor_reads_it() {
        let web = |flags: &str, code: &str, key: &str| from_web(flags, code, key);
        assert_eq!(web("1000", "KeyX", "x").as_deref(), Some("C-x"));
        assert_eq!(web("1010", "KeyX", "X").as_deref(), Some("C-x"));
        assert_eq!(web("1000", "KeyG", "g").as_deref(), Some("C-g"));
        assert_eq!(web("1000", "Space", " ").as_deref(), Some("C-SPC"));
        assert_eq!(web("0000", "Escape", "Escape").as_deref(), Some("ESC"));
        // Option's own characters are read from the key's place.
        assert_eq!(web("0100", "KeyX", "\u{2248}").as_deref(), Some("M-x"));
        assert_eq!(web("0110", "Comma", "\u{af}").as_deref(), Some("M-<"));
        assert_eq!(
            web("0100", "Backspace", "Backspace").as_deref(),
            Some("M-DEL")
        );
        assert_eq!(web("0100", "Digit1", "\u{a1}").as_deref(), Some("M-1"));
        assert_eq!(web("1100", "KeyF", "\u{192}").as_deref(), Some("C-M-f"));
        assert_eq!(
            web("1000", "ArrowLeft", "ArrowLeft").as_deref(),
            Some("C-<left>")
        );
        // Command's keys are the page's or the system's; modifiers alone and F-keys
        // have no name.
        assert_eq!(web("1001", "KeyC", "c"), None);
        assert_eq!(web("1000", "ControlLeft", "Control"), None);
        assert_eq!(web("0000", "F1", "F1"), None);
        assert_eq!(web("10", "KeyX", "x"), None);
        for flags in ["1000", "0100", "1100"] {
            for (code, key) in [("KeyA", "a"), ("Slash", "/"), ("Tab", "Tab")] {
                if let Some(name) = web(flags, code, key) {
                    assert!(name.parse::<Key>().is_ok(), "{name}");
                }
            }
        }
    }
}
