//! Named commands: everything a user can do.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use crate::editor::Context;
use crate::script::Definition;

/// Why a command did nothing, in words for the message area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandError(pub String);

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for CommandError {}

/// The code of a command. It runs on the core thread, so it must not block.
pub type CommandFn = fn(&mut Context<'_>) -> Result<(), CommandError>;

/// What runs a command.
#[derive(Clone, Copy, Debug)]
pub enum Run {
    /// Rust code, which the core runs itself.
    Rust(CommandFn),
    /// A script, which the core asks for and whose outcome it waits for.
    Script,
}

#[derive(Clone, Debug)]
pub struct Command {
    pub name: String,
    /// One sentence saying what it does.
    pub description: String,
    /// The group it is documented under.
    pub category: String,
    /// How it is used, shown with the description in help.
    pub example: String,
    /// Whether it is offered to users, as with Emacs `(interactive)`.
    pub interactive: bool,
    pub run: Run,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterError {
    /// Another command has this name.
    Duplicate(String),
    /// A name, description, category or example is missing.
    Undocumented(String),
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(name) => write!(f, "command {name:?} already exists"),
            Self::Undocumented(name) => {
                write!(
                    f,
                    "command {name:?} needs a name, a description, a category and an example"
                )
            }
        }
    }
}

impl Error for RegisterError {}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    commands: BTreeMap<String, Command>,
}

impl Registry {
    pub fn register(&mut self, command: Command) -> Result<(), RegisterError> {
        if self.commands.contains_key(&command.name) {
            return Err(RegisterError::Duplicate(command.name));
        }
        self.replace(command)
    }

    /// Adds a script's command, in place of any other with its name.
    pub fn define(&mut self, definition: Definition) -> Result<(), RegisterError> {
        let Definition {
            name,
            description,
            category,
            example,
            interactive,
        } = definition;
        self.replace(Command {
            name,
            description,
            category,
            example,
            interactive,
            run: Run::Script,
        })
    }

    fn replace(&mut self, command: Command) -> Result<(), RegisterError> {
        let fields = [
            &command.name,
            &command.description,
            &command.category,
            &command.example,
        ];
        if fields.iter().any(|field| field.trim().is_empty()) {
            return Err(RegisterError::Undocumented(command.name));
        }
        self.commands.insert(command.name.clone(), command);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Command> {
        self.commands.get(name)
    }

    /// Every command, by name.
    pub fn iter(&self) -> impl Iterator<Item = &Command> {
        self.commands.values()
    }
}
