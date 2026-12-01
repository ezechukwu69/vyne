//! Named commands: everything a user can do.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;

use crate::commands;
use crate::editor::Context;
use crate::script::{Definition, Runs};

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
    /// A definition names a Rust helper that does not exist.
    NoHelper(String),
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHelper(name) => write!(f, "there is no helper named {name:?}"),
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
    /// The commands that act on a search under way rather than ending it.
    searching: BTreeSet<String>,
    /// Those that leave completion standing.
    completing: BTreeSet<String>,
}

impl Registry {
    pub fn register(&mut self, command: Command) -> Result<(), RegisterError> {
        if self.commands.contains_key(&command.name) {
            return Err(RegisterError::Duplicate(command.name));
        }
        self.replace(command)
    }

    /// Adds a command a script declares, in place of any other with its name.
    pub fn define(&mut self, definition: Definition) -> Result<(), RegisterError> {
        let Definition {
            name,
            description,
            category,
            example,
            interactive,
            runs,
        } = definition;
        let run = match &runs {
            Runs::Script => Run::Script,
            Runs::Helper(helper) => match commands::helper(helper) {
                Some(run) => Run::Rust(run),
                None => return Err(RegisterError::NoHelper(helper.clone())),
            },
        };
        let searching = matches!(&runs, Runs::Helper(helper) if commands::searches(helper));
        let completing = matches!(&runs, Runs::Helper(helper) if commands::completes(helper));
        self.replace(Command {
            name: name.clone(),
            description,
            category,
            example,
            interactive,
            run,
        })?;
        if searching {
            self.searching.insert(name.clone());
        }
        if completing {
            self.completing.insert(name);
        }
        Ok(())
    }

    /// Forgets the command of a name, if there is one.
    pub(crate) fn remove(&mut self, name: &str) {
        self.searching.remove(name);
        self.completing.remove(name);
        self.commands.remove(name);
    }

    /// Whether running the command leaves a search under way.
    pub(crate) fn searching(&self, name: &str) -> bool {
        self.searching.contains(name)
    }

    /// Whether running the command leaves completion standing.
    pub(crate) fn completing(&self, name: &str) -> bool {
        self.completing.contains(name)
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
        self.searching.remove(&command.name);
        self.completing.remove(&command.name);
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
