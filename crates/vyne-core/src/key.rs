//! Keys as every client reports them, written as Emacs writes them.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

/// Which key was pressed, apart from modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeyCode {
    /// A key that types a character, as typed: shift is part of the character.
    Char(char),
    Enter,
    /// Shift with RET, which only some clients can tell from RET.
    ShiftEnter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Names used when writing keys. Space is a `Char` with a name.
const NAMES: [(&str, KeyCode); 15] = [
    ("SPC", KeyCode::Char(' ')),
    ("RET", KeyCode::Enter),
    ("S-RET", KeyCode::ShiftEnter),
    ("DEL", KeyCode::Backspace),
    ("TAB", KeyCode::Tab),
    ("ESC", KeyCode::Escape),
    ("<delete>", KeyCode::Delete),
    ("<left>", KeyCode::Left),
    ("<right>", KeyCode::Right),
    ("<up>", KeyCode::Up),
    ("<down>", KeyCode::Down),
    ("<home>", KeyCode::Home),
    ("<end>", KeyCode::End),
    ("<prior>", KeyCode::PageUp),
    ("<next>", KeyCode::PageDown),
];

/// One key press. It describes only what both graphical and terminal clients can
/// tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub code: KeyCode,
    pub control: bool,
    pub meta: bool,
}

impl Key {
    pub fn new(code: KeyCode) -> Self {
        Self {
            code,
            control: false,
            meta: false,
        }
    }

    pub fn control(mut self) -> Self {
        self.control = true;
        self
    }

    pub fn meta(mut self) -> Self {
        self.meta = true;
        self
    }

    /// The character this key types when no command is bound to it.
    pub fn typed(self) -> Option<char> {
        match self.code {
            KeyCode::Char(c) if !self.control && !self.meta && !c.is_control() => Some(c),
            _ => None,
        }
    }

    /// Reads a sequence such as `C-x C-s`.
    pub fn sequence(text: &str) -> Result<Vec<Key>, KeyParseError> {
        let keys: Vec<Key> = text
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        if keys.is_empty() {
            return Err(KeyParseError(text.to_owned()));
        }
        Ok(keys)
    }
}

/// Text that does not name a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyParseError(pub String);

impl fmt::Display for KeyParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a key: {:?}", self.0)
    }
}

impl Error for KeyParseError {}

impl FromStr for Key {
    type Err = KeyParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut rest = text;
        let mut key = Key::new(KeyCode::Escape);
        if let Some(after) = rest.strip_prefix("C-")
            && !after.is_empty()
        {
            key.control = true;
            rest = after;
        }
        if let Some(after) = rest.strip_prefix("M-")
            && !after.is_empty()
        {
            key.meta = true;
            rest = after;
        }
        let mut chars = rest.chars();
        key.code = match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_control() && c != ' ' => KeyCode::Char(c),
            _ => NAMES
                .iter()
                .find(|(name, _)| *name == rest)
                .map(|&(_, code)| code)
                .ok_or_else(|| KeyParseError(text.to_owned()))?,
        };
        Ok(key)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.control {
            f.write_str("C-")?;
        }
        if self.meta {
            f.write_str("M-")?;
        }
        match NAMES.iter().find(|(_, code)| *code == self.code) {
            Some((name, _)) => f.write_str(name),
            None => match self.code {
                KeyCode::Char(c) => write!(f, "{c}"),
                _ => unreachable!("every other key has a name"),
            },
        }
    }
}
