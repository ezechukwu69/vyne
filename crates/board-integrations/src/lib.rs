//! What puts Vyne Board in a coding agent's configuration, and takes it out again.
//!
//! Every agent has an [`Adapter`]: `detect`, `install`, `uninstall`, `status` and
//! `config_diff`. Installs write the absolute path of `vyne`, merge into what is already
//! there, change nothing when repeated, can be previewed (`config_diff` returns the
//! [`Change`]s without writing them) and are undone exactly by `uninstall`. [`claude_code`] and [`others`] (Codex and ChatGPT desktop, Gemini CLI, Copilot CLI,
//! Cursor, Amp, Goose, OpenCode and Aider) are the adapters.
//!
//! The files an adapter is given are paths of its [`claude_code::ClaudeCode`] or of the tools in [`others`]; nothing
//! here reads `$HOME`, so tests run on copies of fixtures.

pub mod claude_code;
pub mod others;
mod text;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value, ser::PrettyFormatter};

/// Which of Vyne's MCP servers an adapter writes an entry for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Server {
    /// Vyne Board's `vyne mcp`, with its hooks and instructions.
    #[default]
    Board,
    /// The editor's own API, `vyne mcp --editor`: an MCP entry and nothing else.
    Editor,
}

impl Server {
    /// The name of its entry.
    pub fn name(self) -> &'static str {
        match self {
            Server::Board => claude_code::SERVER,
            Server::Editor => "vyne-editor",
        }
    }

    /// What `vyne` is run with in the configuration of the agent `slug`. The editor's
    /// server takes the permissions the user granted under that name.
    pub(crate) fn args(self, slug: &str) -> Vec<&str> {
        match self {
            Server::Board => vec!["mcp"],
            Server::Editor => vec!["mcp", "--editor", "--as", slug],
        }
    }
}

/// Where a configuration applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every project of the user.
    User,
    /// The project in the current directory.
    Project,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The file is not JSON. It is never overwritten: the user fixes it first.
    #[error("{path} is not valid JSON ({why}); fix or move it, and nothing was changed")]
    Parse { path: PathBuf, why: String },
    #[error("{path}: {what} is not an object, so the board's entry cannot be merged into it")]
    Shape { path: PathBuf, what: &'static str },
    /// A hand-written entry of the same name: the board will not write a second one.
    #[error(
        "{path} already has a `{name}` entry that Vyne did not write; remove or rename it first"
    )]
    Foreign { path: PathBuf, name: &'static str },
    #[error("the path of vyne is not valid UTF-8: {0}")]
    Path(PathBuf),
}

/// What one file becomes: `after` of `None` is a file that goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl Change {
    pub fn is_noop(&self) -> bool {
        self.before == self.after
    }

    /// The lines that differ, `-` and `+`, around the unchanged lines they sit among: the
    /// diff to show before writing.
    pub fn diff(&self) -> String {
        let (old, new) = (
            self.before.as_deref().unwrap_or_default(),
            self.after.as_deref().unwrap_or_default(),
        );
        let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(new[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let mut out = format!(
            "--- {}\n+++ {}\n",
            if self.before.is_some() {
                "before"
            } else {
                "(new file)"
            },
            if self.after.is_some() {
                "after"
            } else {
                "(removed)"
            },
        );
        out.push_str(&format!("@@ {} @@\n", self.path.display()));
        let context = |lines: &[&str]| lines.iter().map(|l| format!("  {l}\n")).collect::<String>();
        out.push_str(&context(&old[head.saturating_sub(2)..head]));
        for line in &old[head..old.len() - tail] {
            out.push_str(&format!("- {line}\n"));
        }
        for line in &new[head..new.len() - tail] {
            out.push_str(&format!("+ {line}\n"));
        }
        out.push_str(&context(
            &old[old.len() - tail..old.len().min(old.len() - tail + 2)],
        ));
        out
    }
}

/// How much of the board an agent's configuration has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    /// Everything is there, with this `vyne`.
    Installed,
    /// Entries are there, but some with another path of `vyne` or some are missing:
    /// `install` mends it.
    Stale(Vec<String>),
}

/// What was found of an agent on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detection {
    /// Each thing found, in words: `claude on PATH`, `~/.claude.json`.
    pub found: Vec<String>,
}

impl Detection {
    pub fn is_found(&self) -> bool {
        !self.found.is_empty()
    }
}

pub trait Adapter {
    fn name(&self) -> &'static str;
    fn detect(&self) -> Detection;
    fn status(&self, scope: Scope) -> Result<Status, Error>;
    /// What `install` would write, without writing it.
    fn config_diff(&self, scope: Scope, install: bool) -> Result<Vec<Change>, Error>;
    fn install(&self, scope: Scope) -> Result<Vec<Change>, Error> {
        let changes = self.config_diff(scope, true)?;
        write(&changes)?;
        Ok(changes)
    }
    fn uninstall(&self, scope: Scope) -> Result<Vec<Change>, Error> {
        let changes = self.config_diff(scope, false)?;
        write(&changes)?;
        Ok(changes)
    }
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// A JSON file as it was read, with how it was laid out so that it is written back alike.
pub(crate) struct Document {
    pub text: Option<String>,
    pub value: Value,
    indent: Vec<u8>,
    newline: bool,
}

impl Document {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let text = match fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(io_error(path)(error)),
        };
        let value = match text.as_deref().filter(|t| !t.trim().is_empty()) {
            None => Value::Object(Map::new()),
            Some(t) => serde_json::from_str(t).map_err(|e| Error::Parse {
                path: path.to_owned(),
                why: e.to_string(),
            })?,
        };
        // The first indented line says whether it is tabs or how many spaces.
        let indent = text
            .as_deref()
            .and_then(|t| t.lines().find(|l| l.starts_with([' ', '\t'])))
            .map(|l| {
                l.bytes()
                    .take_while(|b| matches!(b, b' ' | b'\t'))
                    .collect()
            })
            .unwrap_or_else(|| b"  ".to_vec());
        let newline = text.as_deref().is_none_or(|t| t.ends_with('\n'));
        Ok(Self {
            text,
            value,
            indent,
            newline,
        })
    }

    /// The text of `value`: `None` for a file that held nothing and still holds nothing,
    /// and for an object that was emptied (the file is then removed).
    pub fn render(&self, value: &Value, keep_empty: bool) -> Option<String> {
        if *value == self.value {
            return self.text.clone();
        }
        if !keep_empty && value.as_object().is_some_and(Map::is_empty) {
            return None;
        }
        let mut out = Vec::new();
        let format = PrettyFormatter::with_indent(&self.indent);
        let mut serializer = serde_json::Serializer::with_formatter(&mut out, format);
        value.serialize(&mut serializer).ok()?;
        let mut text = String::from_utf8(out).ok()?;
        if self.newline {
            text.push('\n');
        }
        Some(text)
    }
}

/// The path of `vyne` that agents' configurations name: the `~/.local/bin/vyne` link
/// scripts/install.sh makes, when it leads to `exe`, so that a window started from
/// Vyne.app and the command line write and check the same path; else `exe` itself.
pub fn vyne_path(home: &Path, exe: PathBuf) -> PathBuf {
    let link = home.join(".local/bin/vyne");
    match (link.canonicalize(), exe.canonicalize()) {
        (Ok(led), Ok(this)) if led == this => link,
        _ => exe,
    }
}

/// Writes what `changes` say: a file in one step (a temporary beside it, then renamed), with
/// the mode it had; a file that goes, with the directory it leaves empty.
pub fn write(changes: &[Change]) -> Result<(), Error> {
    for change in changes.iter().filter(|c| !c.is_noop()) {
        let path = &change.path;
        match &change.after {
            Some(text) => {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(io_error(parent))?;
                }
                let temporary = path.with_extension("vyne-tmp");
                fs::write(&temporary, text).map_err(io_error(&temporary))?;
                if let Ok(meta) = fs::metadata(path) {
                    let _ = fs::set_permissions(&temporary, meta.permissions());
                }
                fs::rename(&temporary, path).map_err(io_error(path))?;
            }
            None => {
                fs::remove_file(path).map_err(io_error(path))?;
                // Best effort, and only if empty: `remove_dir` refuses otherwise. Only dot
                // directories and those in one (`goose` in `.config`), never a project's
                // root that holds a file such as `opencode.json`.
                let dotted = |dir: &Path| {
                    dir.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                };
                let mut parent = path.parent();
                let mut first = true;
                while let Some(dir) = parent {
                    let in_dotted = first && dir.parent().is_some_and(dotted);
                    if !(dotted(dir) || in_dotted) || fs::remove_dir(dir).is_err() {
                        break;
                    }
                    first = false;
                    parent = dir.parent();
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod vyne_path_tests {
    use super::*;

    #[test]
    fn the_link_is_named_only_when_it_leads_to_this_program() {
        let home = std::env::temp_dir().join(format!("vyne-path-{}", std::process::id()));
        let bin = home.join(".local/bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = home.join("vyne-program");
        let other = home.join("another");
        fs::write(&exe, "").unwrap();
        fs::write(&other, "").unwrap();
        // No link: the program itself.
        assert_eq!(vyne_path(&home, exe.clone()), exe);
        std::os::unix::fs::symlink(&exe, bin.join("vyne")).unwrap();
        assert_eq!(vyne_path(&home, exe.clone()), bin.join("vyne"));
        // A link to another program is not this one's.
        assert_eq!(vyne_path(&home, other.clone()), other);
        let _ = fs::remove_dir_all(&home);
    }
}
