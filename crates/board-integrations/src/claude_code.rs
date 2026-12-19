//! Claude Code, the command line and the desktop app.
//!
//! # What was checked (2026-12-02)
//!
//! Against code.claude.com/docs/en/mcp and /hooks (the pages were read up to the part the
//! fetch tool returned: the per-event input schemas of the hooks page were cut off, so the
//! fields below are the ones its examples and common-field list name). Not run against a
//! live `claude` here: see the "not verified" list in docs/board/wiring.md.
//!
//! **MCP servers.** Three scopes. *User*: `~/.claude.json`, top-level `mcpServers`.
//! *Local* (the default of `claude mcp add`): the same file, under
//! `projects.<project path>.mcpServers`. *Project*: `.mcp.json` in the project root, top-level
//! `mcpServers`, which Claude asks the user to approve before using. An entry for a stdio
//! server is `{ "type": "stdio", "command": ..., "args": [...], "env": {...} }`; `type` may be
//! left out (stdio is the default), and `claude mcp add-json` takes the same object.
//!
//! **Hooks.** In `settings.json`: `~/.claude/settings.json` (all projects),
//! `.claude/settings.json` (shared, committed) and `.claude/settings.local.json` (the
//! project, gitignored). Entries from these merge. The shape is
//! `{ "hooks": { "<Event>": [ { "matcher"?: "...", "hooks": [ { "type": "command",
//! "command": "...", "timeout"?: seconds } ] } ] } }`. Events include `SessionStart`,
//! `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification`, `Stop`,
//! `SubagentStop`, `PreCompact` and `SessionEnd` (34 are listed). A command gets the event as
//! JSON on standard input with `session_id`, `transcript_path`, `cwd` and
//! `hook_event_name` (`tool_name`, `tool_input` for the tool events; `model` on
//! `SessionStart`). Exit 0 with a JSON object on standard output is read as its answer;
//! exit 2 blocks (a tool, or stopping); other codes are shown as a non-blocking error.
//! An identical handler in several files runs once. `SessionEnd` hooks have a 1.5 second
//! budget, so `vyne hook` is quick and never blocks.
//!
//! **The desktop app.** Claude Desktop's chat reads `claude_desktop_config.json`
//! (`~/Library/Application Support/Claude/` on macOS, `%APPDATA%\Claude\` on Windows) with
//! the same `mcpServers` shape, and has no hooks. The docs say that servers there are not
//! shared with Claude Code. So the desktop file gets the MCP entry only, and only if it
//! exists; whether the desktop app's own Code tab reads `~/.claude.json` and `settings.json`
//! as the command line does is not something the documentation says, and it is assumed.
//!
//! # What is written
//!
//! | Scope | MCP entry `vyne-board` | Hooks |
//! |---|---|---|
//! | user | `~/.claude.json`, plus the desktop config if there is one | `~/.claude/settings.json` |
//! | project | `<project>/.mcp.json` | `<project>/.claude/settings.local.json` |
//!
//! Project hooks go in the `local` file, not the shared one, because they hold the absolute
//! path of this machine's `vyne`; `.mcp.json` is meant to be committed, so it carries that
//! path too, and the diff shows it. The entry is `command: <absolute vyne>, args: ["mcp"]`.
//! The hooks are `<absolute vyne> hook <Event>` for [`EVENTS`], each as its own group, with
//! a timeout of ten seconds. A handler is ours if its command ends in ` hook <Event>` and
//! runs a program called `vyne`, so a moved binary is found and its path rewritten.
//!
//! Files keep their key order and indentation, and their final newline. A file that held
//! nothing but the board's entries is removed on uninstall, with its directory if that is
//! left empty. A file that is not valid JSON is never written.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::{Adapter, Change, Detection, Document, Error, Scope, Server, Status};

/// The name of the MCP entry.
pub const SERVER: &str = "vyne-board";

/// The hook events that report to the board.
pub const EVENTS: [&str; 5] = [
    "SessionStart",
    "UserPromptSubmit",
    "PostToolUse",
    "Stop",
    "SessionEnd",
];

/// Marks a hook the engine gave a run itself ([`run_hooks`]), as `vyne hook` is told of it.
pub const INJECTED: &str = "--injected";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mcp,
    Hooks,
}

pub struct ClaudeCode {
    /// The user's home directory.
    pub home: PathBuf,
    /// The project of `Scope::Project`.
    pub project: PathBuf,
    /// The `vyne` that is written: absolute.
    pub vyne: PathBuf,
    /// Whose entry is written.
    pub server: Server,
}

impl ClaudeCode {
    fn targets(&self, scope: Scope) -> Vec<(PathBuf, Kind)> {
        let mut all = self.files(scope);
        // Only the board is told what the agent does.
        all.retain(|(_, kind)| self.server == Server::Board || *kind == Kind::Mcp);
        all
    }

    fn files(&self, scope: Scope) -> Vec<(PathBuf, Kind)> {
        match scope {
            Scope::User => {
                let mut all = vec![
                    (self.home.join(".claude.json"), Kind::Mcp),
                    (self.home.join(".claude/settings.json"), Kind::Hooks),
                ];
                let desktop = self.desktop_config();
                if desktop.exists() {
                    all.push((desktop, Kind::Mcp));
                }
                all
            }
            Scope::Project => vec![
                (self.project.join(".mcp.json"), Kind::Mcp),
                (
                    self.project.join(".claude/settings.local.json"),
                    Kind::Hooks,
                ),
            ],
        }
    }

    fn desktop_config(&self) -> PathBuf {
        if cfg!(target_os = "windows") {
            std::env::var_os("APPDATA")
                .map_or_else(|| self.home.join("AppData/Roaming"), PathBuf::from)
                .join("Claude/claude_desktop_config.json")
        } else {
            self.home
                .join("Library/Application Support/Claude/claude_desktop_config.json")
        }
    }

    fn vyne_text(&self) -> Result<&str, Error> {
        match self.vyne.to_str() {
            Some(text) if self.vyne.is_absolute() => Ok(text),
            _ => Err(Error::Path(self.vyne.clone())),
        }
    }

    /// Edits `root`; what in it is missing or out of date, in words, when `install` is
    /// false nothing is added and what is there of ours is removed.
    fn edit(&self, path: &Path, root: &mut Value, kind: Kind, install: bool) -> Result<(), Error> {
        let shape = |what| Error::Shape {
            path: path.to_owned(),
            what,
        };
        let original = root.clone();
        let top = root.as_object_mut().ok_or_else(|| shape("the file"))?;
        match kind {
            Kind::Mcp => {
                let args = self.server.args("claude-code");
                let want = json!({ "type": "stdio", "command": self.vyne_text()?, "args": args });
                let servers = member(top, "mcpServers", install, "mcpServers", path)?;
                if let Some(servers) = servers {
                    if install {
                        servers.insert(self.server.name().to_owned(), want);
                    } else {
                        servers.shift_remove(self.server.name());
                    }
                }
                prune(top, "mcpServers", original.get("mcpServers"));
            }
            Kind::Hooks => edit_hooks(root, path, self.vyne_text()?, &EVENTS, "", install)?,
        }
        Ok(())
    }

    /// What is wrong with `root`, as `install` would mend it.
    fn problems(&self, root: &Value, kind: Kind) -> Result<Vec<String>, Error> {
        let mut mended = root.clone();
        self.edit(Path::new(""), &mut mended, kind, true)?;
        if mended == *root {
            return Ok(Vec::new());
        }
        Ok(match kind {
            Kind::Mcp => vec![format!(
                "`{}` is missing or out of date",
                self.server.name()
            )],
            Kind::Hooks => EVENTS
                .iter()
                .filter(|event| {
                    let mut one = root.clone();
                    let _ = self.edit(Path::new(""), &mut one, kind, true);
                    one["hooks"][**event] != root["hooks"][**event]
                })
                .map(|event| format!("hook {event} is missing or out of date"))
                .collect(),
        })
    }
}

/// Puts `<vyne> hook <Event><agent>` in the `hooks` of `root` for each of `events`, or takes
/// it out. Codex's `hooks.json` has the same shape; `agent` is empty for Claude Code.
pub(crate) fn edit_hooks(
    root: &mut Value,
    path: &Path,
    vyne: &str,
    events: &[&str],
    agent: &str,
    install: bool,
) -> Result<(), Error> {
    let original = root.clone();
    let top = root.as_object_mut().ok_or_else(|| Error::Shape {
        path: path.to_owned(),
        what: "the file",
    })?;
    if let Some(hooks) = member(top, "hooks", install, "hooks", path)? {
        for event in events {
            let tail = format!("{event}{agent}");
            let command = format!("{} hook {tail}", quote(vyne));
            if let Some(groups) = member_array(hooks, event, install, path)? {
                edit_groups(groups, &tail, &command, install);
            }
            prune(hooks, event, original["hooks"].get(event));
        }
    }
    prune(top, "hooks", original.get("hooks"));
    Ok(())
}

/// The settings that give one run of Claude Code (`--settings`) the board's hooks, and nothing
/// else: `vyne` tells the engine at `socket` of each of [`EVENTS`]. With `remote`, `vyne` and
/// `socket` are paths on the other machine the agent runs on, and the socket the forwarded one.
pub fn run_hooks(vyne: &str, socket: &str, remote: bool) -> Option<String> {
    let remote = if remote { " --remote" } else { "" };
    let tail = format!(" {INJECTED}{remote} --socket {}", quote(socket));
    let mut settings = json!({});
    edit_hooks(&mut settings, Path::new(""), vyne, &EVENTS, &tail, true).ok()?;
    Some(settings.to_string())
}

/// `top[name]` as an object, made if there is none and `make`; `None` if there is none.
pub(crate) fn member<'a>(
    top: &'a mut Map<String, Value>,
    name: &str,
    make: bool,
    what: &'static str,
    path: &Path,
) -> Result<Option<&'a mut Map<String, Value>>, Error> {
    if !top.contains_key(name) {
        if !make {
            return Ok(None);
        }
        top.insert(name.to_owned(), Value::Object(Map::new()));
    }
    top.get_mut(name)
        .and_then(Value::as_object_mut)
        .map(Some)
        .ok_or_else(|| Error::Shape {
            path: path.to_owned(),
            what,
        })
}

fn member_array<'a>(
    top: &'a mut Map<String, Value>,
    name: &str,
    make: bool,
    path: &Path,
) -> Result<Option<&'a mut Vec<Value>>, Error> {
    if !top.contains_key(name) {
        if !make {
            return Ok(None);
        }
        top.insert(name.to_owned(), Value::Array(Vec::new()));
    }
    top.get_mut(name)
        .and_then(Value::as_array_mut)
        .map(Some)
        .ok_or_else(|| Error::Shape {
            path: path.to_owned(),
            what: "a hook event",
        })
}

/// Removes `name` if it is an empty object or array that this edit emptied: it is not
/// `original`, what was there before. One that was empty already stays.
pub(crate) fn prune(map: &mut Map<String, Value>, name: &str, original: Option<&Value>) {
    let empty = match map.get(name) {
        Some(Value::Object(m)) => m.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    };
    if empty && map.get(name) != original {
        map.shift_remove(name);
    }
}

/// Puts our handler for `event` in `groups`, or takes it out.
fn edit_groups(groups: &mut Vec<Value>, event: &str, command: &str, install: bool) {
    let mut found = false;
    for group in groups.iter_mut() {
        let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            continue;
        };
        let before = handlers.len();
        if install {
            for handler in handlers.iter_mut().filter(|h| is_ours(h, event)) {
                found = true;
                handler["command"] = json!(command);
            }
        } else {
            handlers.retain(|h| !is_ours(h, event));
        }
        if handlers.len() != before && handlers.is_empty() {
            *group = Value::Null;
        }
    }
    groups.retain(|group| !group.is_null());
    if install && !found {
        groups.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": 10 }] }));
    }
}

/// Whether `handler` runs `<something called vyne> hook <event>`.
fn is_ours(handler: &Value, event: &str) -> bool {
    let command = handler["command"].as_str().unwrap_or_default();
    let Some(program) = command.strip_suffix(&format!(" hook {event}")) else {
        return false;
    };
    let program = program
        .strip_prefix('\'')
        .and_then(|p| p.strip_suffix('\''))
        .map_or_else(|| program.to_owned(), |p| p.replace("'\\''", "'"));
    handler["type"] == "command" && Path::new(&program).file_name().is_some_and(|n| n == "vyne")
}

/// `text` as one shell word.
fn quote(text: &str) -> String {
    if text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@:~".contains(c))
    {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

impl Adapter for ClaudeCode {
    fn name(&self) -> &'static str {
        "Claude Code"
    }

    fn detect(&self) -> Detection {
        let mut found = Vec::new();
        let on_path = std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|d| d.join("claude").is_file()));
        if on_path {
            found.push("`claude` on PATH".to_owned());
        }
        for (what, path) in [
            ("~/.claude.json", self.home.join(".claude.json")),
            ("~/.claude/", self.home.join(".claude")),
            ("Claude Desktop's config", self.desktop_config()),
        ] {
            if path.exists() {
                found.push(what.to_owned());
            }
        }
        Detection { found }
    }

    fn status(&self, scope: Scope) -> Result<Status, Error> {
        let mut stale = Vec::new();
        let mut any = false;
        for (path, kind) in self.targets(scope) {
            let document = Document::read(&path)?;
            for problem in self.problems(&document.value, kind)? {
                stale.push(format!("{}: {problem}", path.display()));
            }
            // Empty if nothing of ours is in it.
            let mut cleaned = document.value.clone();
            self.edit(&path, &mut cleaned, kind, false)?;
            any |= cleaned != document.value;
        }
        Ok(match (any, stale.is_empty()) {
            (_, true) => Status::Installed,
            (false, _) => Status::NotInstalled,
            (true, false) => Status::Stale(stale),
        })
    }

    fn config_diff(&self, scope: Scope, install: bool) -> Result<Vec<Change>, Error> {
        let mut changes = Vec::new();
        for (path, kind) in self.targets(scope) {
            let document = Document::read(&path)?;
            let mut value = document.value.clone();
            self.edit(&path, &mut value, kind, install)?;
            changes.push(Change {
                // The desktop app's own file is never removed, only emptied.
                after: document.render(&value, path == self.desktop_config()),
                before: document.text,
                path,
            });
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests;
