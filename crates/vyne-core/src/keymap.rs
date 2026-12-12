//! Which key sequences run which commands.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use crate::key::{Key, KeyParseError};

/// What a key sequence leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup<'a> {
    /// The sequence runs this command.
    Command(&'a str),
    /// More keys are needed.
    Prefix,
    Unbound,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindError {
    Key(KeyParseError),
    /// A shorter sequence already runs a command, or longer ones start with this.
    Overlaps(String),
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(error) => error.fmt(f),
            Self::Overlaps(keys) => write!(f, "{keys} overlaps another binding"),
        }
    }
}

impl Error for BindError {}

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    /// No sequence here is the start of another.
    bindings: BTreeMap<Vec<Key>, String>,
    /// What the key hints call the sequences that start some way, each with the `+`
    /// it was bound with.
    names: BTreeMap<Vec<Key>, String>,
}

impl Keymap {
    /// Binds a sequence such as `C-x C-s`, replacing what the same sequence ran. A
    /// command beginning with `+`, such as `+project`, runs nothing: it names the
    /// prefix the sequence is, for the key hints.
    pub fn bind(&mut self, keys: &str, command: impl Into<String>) -> Result<(), BindError> {
        let sequence = Key::sequence(keys).map_err(BindError::Key)?;
        let command = command.into();
        if command.len() > 1 && command.starts_with('+') {
            self.names.insert(sequence, command);
            return Ok(());
        }
        let shorter = (1..sequence.len()).any(|end| self.bindings.contains_key(&sequence[..end]));
        if shorter || self.has_longer(&sequence) {
            return Err(BindError::Overlaps(keys.to_owned()));
        }
        self.bindings.insert(sequence, command);
        Ok(())
    }

    /// Takes back what a sequence runs. One that runs nothing is left alone.
    pub fn unbind(&mut self, keys: &str) -> Result<(), BindError> {
        let sequence = Key::sequence(keys).map_err(BindError::Key)?;
        self.bindings.remove(&sequence);
        self.names.remove(&sequence);
        Ok(())
    }

    /// The name of the prefix a sequence is, `+` included, if it was given one.
    pub fn prefix_name(&self, sequence: &[Key]) -> Option<&str> {
        self.names.get(sequence).map(String::as_str)
    }

    pub fn lookup(&self, sequence: &[Key]) -> Lookup<'_> {
        match self.bindings.get(sequence) {
            Some(command) => Lookup::Command(command),
            None if self.has_longer(sequence) => Lookup::Prefix,
            None => Lookup::Unbound,
        }
    }

    /// Every binding, in a fixed order.
    pub fn bindings(&self) -> impl Iterator<Item = (&[Key], &str)> {
        self.bindings
            .iter()
            .map(|(keys, command)| (keys.as_slice(), command.as_str()))
    }

    fn has_longer(&self, sequence: &[Key]) -> bool {
        // Sequences that start with this one sort directly after it.
        self.bindings
            .range(sequence.to_vec()..)
            .find(|(keys, _)| keys.as_slice() != sequence)
            .is_some_and(|(keys, _)| keys.starts_with(sequence))
    }
}
