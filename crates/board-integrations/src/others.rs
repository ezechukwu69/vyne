//! The other agents: Codex and ChatGPT desktop, Gemini CLI, Copilot CLI, Cursor, Amp, Goose,
//! OpenCode and Aider. One [`Tool`] with a [`Kind`] each, because what differs is only where the
//! file is, what it is written in and what an entry looks like.
//!
//! # What was checked (2026-12-02)
//!
//! From each tool's own documentation, read through a fetch tool (pages are summaries of
//! it, not the raw text). Nothing was run against a live tool: see "Not verified" in
//! docs/board/wiring.md.
//!
//! | Tool | MCP file (user / project) | Shape | Source |
//! |---|---|---|---|
//! | Codex CLI, ChatGPT desktop, Codex IDE extension | `~/.codex/config.toml` / `.codex/config.toml` (trusted projects only) | TOML `[mcp_servers.<name>]` with `command`, `args`, `env` | learn.chatgpt.com/docs/extend/mcp: "The ChatGPT desktop app, Codex CLI, and IDE extension share this configuration" |
//! | Gemini CLI | `~/.gemini/settings.json` / `.gemini/settings.json` | JSON `mcpServers.<name>` with `command`, `args`, `env` | gemini-cli docs `tools/mcp-server.md` |
//! | Copilot CLI | `~/.copilot/mcp-config.json` (no project file confirmed) | JSON `mcpServers.<name>` with `type: "local"`, `command`, `args`, `env`, `tools: ["*"]` | docs.github.com, "Adding MCP servers" for Copilot CLI |
//! | Cursor | `~/.cursor/mcp.json` / `.cursor/mcp.json` | JSON `mcpServers.<name>` with `command`, `args`, `env` | cursor.com/docs/mcp (through a search result: the page itself redirected away) |
//! | Amp | `~/.config/amp/settings.json` / `.amp/settings.json` (workspace servers need `amp mcp approve`) | JSON, the literal key `amp.mcpServers`, entries `command`, `args`, `env` | ampcode.com/docs/customize/mcp |
//! | Goose | `~/.config/goose/config.yaml` (no project file confirmed) | YAML `extensions.<id>` with `name`, `type: stdio`, `cmd`, `args`, `enabled`, `timeout` | goose-docs.ai, "Using extensions" |
//! | OpenCode | `~/.config/opencode/opencode.jsonc` if there is one, else `opencode.json` / `opencode.json` in the project | JSON `mcp.<name>` with `type: "local"`, `command` (the program and its arguments, one list), `enabled` | working files on the owner's machine (2026-12-02), with `$schema` `https://opencode.ai/config.json` |
//!
//! The entry is always the absolute `vyne` with `mcp` as its argument, named `vyne-board`.
//!
//! **Instructions fallback.** Only Amp's was confirmed: `~/.config/amp/AGENTS.md` is always
//! included. Amp therefore also gets a managed block there (HTML-comment markers) that
//! tells the agent to use the board's tools. The instruction files of Codex, Gemini,
//! Copilot, Cursor and Goose were not confirmed from what was read, so none is written.
//!
//! **Codex's hooks** (learn.chatgpt.com/docs/hooks, 2026-12-08): `~/.codex/hooks.json` or
//! `.codex/hooks.json`, in Claude Code's shape, with `cwd` on standard input. `UserPromptSubmit`
//! and `Stop` get `vyne hook <Event> codex`. Codex runs a new hook only once the user trusted
//! it with `/hooks`; Vyne does not write that trust. Its MCP servers get a few variables only,
//! so the entry names `VYNE_BOARD_TERMINAL` in `env_vars`.
//!
//! **Other hooks.** Gemini CLI has them (`SessionStart`, `AfterTool`, `SessionEnd` and others,
//! in `settings.json`), but the JSON a hook is given on standard input was not readable,
//! and `vyne hook` understands Claude Code's and Codex's. Cursor's, Copilot's, Amp's and
//! Goose's could not be read. **No hooks are installed for any of these**; their progress comes through the board's MCP tools
//! (`report_step`), and `vyne hook` needs a per-tool payload reader first.
//!
//! **Aider** has no MCP support (as the spec says; its MCP page returned 404): nothing is
//! written. It is detected, and its progress comes from the worktree and git log.
//!
//! **OpenCode** is written as the files OpenCode reads today put it: servers directly under
//! `mcp`. Its documentation also shows a "V2" layout (`mcp.servers.<name>`); that is not
//! written. A `.jsonc` with comments does not parse as JSON, so it is refused, not rewritten.
//!
//! **Left out.** A generic ACP adapter: an ACP agent is configured per session by its
//! client (`vyne-acp`, M41), not by a file.
//!
//! JSON files keep their key order, indentation and final newline. TOML and YAML are not
//! parsed: Vyne owns a block of lines between two marker lines (see `text.rs`), added at
//! the end of the file (inside `extensions:` for Goose, if the file has that section as a
//! plain line) and taken out again byte for byte. An entry of the same name written by hand
//! in TOML or YAML is refused rather than duplicated.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::claude_code::{SERVER, edit_hooks, member, prune};
use crate::text::{self, EDITOR, HASH, HTML};
use crate::{Adapter, Change, Detection, Document, Error, Scope, Server, Status};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Codex CLI, the Codex IDE extension and ChatGPT desktop.
    Codex,
    Gemini,
    Copilot,
    Cursor,
    Amp,
    Goose,
    OpenCode,
    Aider,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Codex,
        Kind::Gemini,
        Kind::Copilot,
        Kind::Cursor,
        Kind::Amp,
        Kind::Goose,
        Kind::OpenCode,
        Kind::Aider,
    ];

    /// The name `vyne integrations --agent` takes.
    pub fn slug(self) -> &'static str {
        match self {
            Kind::Codex => "codex",
            Kind::Gemini => "gemini",
            Kind::Copilot => "copilot",
            Kind::Cursor => "cursor",
            Kind::Amp => "amp",
            Kind::Goose => "goose",
            Kind::OpenCode => "opencode",
            Kind::Aider => "aider",
        }
    }

    fn programs(self) -> &'static [&'static str] {
        match self {
            Kind::Codex => &["codex"],
            Kind::Gemini => &["gemini"],
            Kind::Copilot => &["copilot"],
            Kind::Cursor => &["cursor", "cursor-agent"],
            Kind::Amp => &["amp"],
            Kind::Goose => &["goose"],
            Kind::OpenCode => &["opencode"],
            Kind::Aider => &["aider"],
        }
    }

    /// Things in the home directory (or applications) that say the tool is there.
    fn traces(self) -> &'static [&'static str] {
        match self {
            Kind::Codex => &[".codex", "/Applications/ChatGPT.app"],
            Kind::Gemini => &[".gemini"],
            Kind::Copilot => &[".copilot"],
            Kind::Cursor => &[".cursor", "/Applications/Cursor.app"],
            Kind::Amp => &[".config/amp"],
            Kind::Goose => &[".config/goose"],
            Kind::OpenCode => &[".config/opencode"],
            Kind::Aider => &[".aider.conf.yml"],
        }
    }
}

pub struct Tool {
    pub kind: Kind,
    pub home: PathBuf,
    pub project: PathBuf,
    /// The `vyne` that is written: absolute.
    pub vyne: PathBuf,
    /// Whose entry is written.
    pub server: Server,
}

/// Codex's arguments that add the board's MCP server to one run: `vyne` with `args`. Codex gives
/// a server few variables, so it is told of those that bind the server to its run and its tab.
pub fn codex_server(vyne: &str, args: &[&str]) -> [String; 6] {
    // `-c key=value`, the value as TOML, which a JSON string or array of strings is.
    let told = |key: &str, value: Value| format!("mcp_servers.{SERVER}.{key}={value}");
    let variables = ["VYNE_BOARD_RUN", "VYNE_BOARD_ROLE", "VYNE_BOARD_TERMINAL"];
    [
        "-c".to_owned(),
        told("command", json!(vyne)),
        "-c".to_owned(),
        told("args", json!(args)),
        "-c".to_owned(),
        told("env_vars", json!(variables)),
    ]
}

/// Every adapter of this module, for a home, a project and a `vyne`.
pub fn all(home: &Path, project: &Path, vyne: &Path) -> Vec<Tool> {
    Kind::ALL
        .into_iter()
        .map(|kind| Tool {
            kind,
            home: home.to_owned(),
            project: project.to_owned(),
            vyne: vyne.to_owned(),
            server: Server::Board,
        })
        .collect()
}

enum Target {
    Json {
        path: PathBuf,
        key: &'static str,
    },
    /// Codex's `hooks.json`.
    Hooks(PathBuf),
    /// TOML, YAML or Markdown, as a block.
    Block {
        path: PathBuf,
        kind: Kind,
    },
}

impl Target {
    fn path(&self) -> &Path {
        match self {
            Target::Json { path, .. } | Target::Block { path, .. } | Target::Hooks(path) => path,
        }
    }
}

impl Tool {
    fn vyne_text(&self) -> Result<&str, Error> {
        match self.vyne.to_str() {
            Some(text) if self.vyne.is_absolute() => Ok(text),
            _ => Err(Error::Path(self.vyne.clone())),
        }
    }

    /// The files that are written: for the editor, those of the MCP entry alone.
    fn targets(&self, scope: Scope) -> Vec<Target> {
        let mut all = self.files(scope);
        if self.server == Server::Editor {
            // shortcut: no Goose, whose two blocks would both have to share `extensions:`.
            all.retain(|target| {
                !matches!(
                    target,
                    Target::Hooks(_)
                        | Target::Block {
                            kind: Kind::Amp | Kind::Goose,
                            ..
                        }
                )
            });
        }
        all
    }

    fn files(&self, scope: Scope) -> Vec<Target> {
        let (h, p) = (&self.home, &self.project);
        let json = |path: PathBuf, key| Target::Json { path, key };
        let block = |path: PathBuf, kind| Target::Block { path, kind };
        match (self.kind, scope) {
            (Kind::Codex, Scope::User) => vec![
                block(h.join(".codex/config.toml"), Kind::Codex),
                Target::Hooks(h.join(".codex/hooks.json")),
            ],
            (Kind::Codex, Scope::Project) => vec![
                block(p.join(".codex/config.toml"), Kind::Codex),
                Target::Hooks(p.join(".codex/hooks.json")),
            ],
            (Kind::Gemini, Scope::User) => {
                vec![json(h.join(".gemini/settings.json"), "mcpServers")]
            }
            (Kind::Gemini, Scope::Project) => {
                vec![json(p.join(".gemini/settings.json"), "mcpServers")]
            }
            (Kind::Copilot, Scope::User) => {
                vec![json(h.join(".copilot/mcp-config.json"), "mcpServers")]
            }
            (Kind::Cursor, Scope::User) => vec![json(h.join(".cursor/mcp.json"), "mcpServers")],
            (Kind::Cursor, Scope::Project) => vec![json(p.join(".cursor/mcp.json"), "mcpServers")],
            (Kind::Amp, Scope::User) => vec![
                json(h.join(".config/amp/settings.json"), "amp.mcpServers"),
                block(h.join(".config/amp/AGENTS.md"), Kind::Amp),
            ],
            (Kind::Amp, Scope::Project) => {
                vec![json(p.join(".amp/settings.json"), "amp.mcpServers")]
            }
            (Kind::Goose, Scope::User) => {
                vec![block(h.join(".config/goose/config.yaml"), Kind::Goose)]
            }
            (Kind::OpenCode, Scope::User) => {
                let dir = h.join(".config/opencode");
                let jsonc = dir.join("opencode.jsonc");
                let path = if jsonc.exists() {
                    jsonc
                } else {
                    dir.join("opencode.json")
                };
                vec![json(path, "mcp")]
            }
            (Kind::OpenCode, Scope::Project) => vec![json(p.join("opencode.json"), "mcp")],
            // No file confirmed, or no MCP at all.
            (Kind::Copilot | Kind::Goose | Kind::Aider, _) => Vec::new(),
        }
    }

    fn entry(&self) -> Result<Value, Error> {
        let vyne = self.vyne_text()?;
        let args = self.server.args(self.kind.slug());
        Ok(match self.kind {
            Kind::Copilot => json!({
                "type": "local", "command": vyne, "args": args, "env": {}, "tools": ["*"]
            }),
            Kind::OpenCode => {
                let command: Vec<&str> = [vyne].into_iter().chain(args).collect();
                // It gives a tool 5 seconds unless told otherwise, and the board's may take 60.
                json!({ "type": "local", "command": command, "enabled": true, "timeout": 120_000 })
            }
            _ => json!({ "command": vyne, "args": args }),
        })
    }

    /// The marker lines of this server's TOML or YAML block.
    fn markers(&self) -> text::Markers {
        match self.server {
            Server::Board => HASH,
            Server::Editor => EDITOR,
        }
    }

    /// The lines and markers of a block of `kind`, for a file whose other text is `rest`.
    fn block(
        &self,
        kind: Kind,
        rest: &str,
    ) -> Result<(text::Markers, String, Option<&'static str>), Error> {
        let vyne = serde_json::to_string(self.vyne_text()?).unwrap_or_default();
        Ok(match kind {
            Kind::Codex => (
                self.markers(),
                format!(
                    "[mcp_servers.{}]\ncommand = {vyne}\nargs = {}\n{}",
                    self.server.name(),
                    serde_json::to_string(&self.server.args(self.kind.slug())).unwrap_or_default(),
                    // Codex gives an MCP server few variables: the board needs the Vyne
                    // terminal's tab (`board_core::TAB_ENV`). Not its run: the board's own runs
                    // have [`codex_server`], and a Codex started by hand in an agent's shell
                    // would take that agent's run.
                    if self.server == Server::Board {
                        "env_vars = [\"VYNE_BOARD_TERMINAL\"]\n"
                    } else {
                        ""
                    }
                ),
                None,
            ),
            Kind::Goose => {
                let entry = format!(
                    "  {SERVER}:\n    name: Vyne Board\n    type: stdio\n    cmd: {vyne}\n    args: [mcp]\n    enabled: true\n    timeout: 300\n"
                );
                if rest.lines().any(|l| l.starts_with("extensions:")) {
                    (HASH, entry, Some("extensions:"))
                } else {
                    (HASH, format!("extensions:\n{entry}"), None)
                }
            }
            _ => (
                HTML,
                format!(
                    "Vyne Board coordinates the coding agents on this project. Use its MCP server \
                     `{SERVER}`: call `sync_start` first, then `next_work`, `claim`, `report_step` and \
                     `complete_card`.\n"
                ),
                None,
            ),
        })
    }

    fn change(&self, target: &Target, install: bool) -> Result<Change, Error> {
        let path = target.path().to_owned();
        match target {
            Target::Json { key, .. } => {
                let document = Document::read(&path)?;
                let mut root = document.value.clone();
                let shape = |what| Error::Shape {
                    path: path.clone(),
                    what,
                };
                let original = root.get(*key).cloned();
                let top = root.as_object_mut().ok_or_else(|| shape("the file"))?;
                if let Some(servers) = member(top, key, install, key, &path)? {
                    if install {
                        servers.insert(self.server.name().to_owned(), self.entry()?);
                    } else {
                        servers.shift_remove(self.server.name());
                    }
                }
                prune(top, key, original.as_ref());
                Ok(Change {
                    after: document.render(&root, false),
                    before: document.text,
                    path,
                })
            }
            Target::Hooks(_) => {
                let document = Document::read(&path)?;
                let mut root = document.value.clone();
                // What `board.wake` needs: when Codex waits at its prompt, and when not.
                let events = ["UserPromptSubmit", "Stop"];
                let vyne = self.vyne_text()?;
                edit_hooks(&mut root, &path, vyne, &events, " codex", install)?;
                Ok(Change {
                    after: document.render(&root, false),
                    before: document.text,
                    path,
                })
            }
            Target::Block { kind, .. } => {
                let before = match fs::read_to_string(&path) {
                    Ok(text) => Some(text),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(source) => return Err(Error::Io { path, source }),
                };
                let current = before.as_deref().unwrap_or_default();
                let rest = text::remove(current, self.markers()).unwrap_or_default();
                let (markers, body, anchor) = self.block(*kind, &rest)?;
                let after = if install {
                    if *kind != Kind::Amp
                        && text::has_outside(
                            current,
                            markers,
                            &format!("[mcp_servers.{}", self.server.name()),
                        )
                    {
                        let name = self.server.name();
                        return Err(Error::Foreign { path, name });
                    }
                    if *kind == Kind::Goose
                        && text::has_outside(current, markers, &format!("{SERVER}:"))
                    {
                        let name = self.server.name();
                        return Err(Error::Foreign { path, name });
                    }
                    Some(text::install(
                        &path,
                        before.as_deref(),
                        markers,
                        &body,
                        anchor,
                    )?)
                } else {
                    before.as_deref().and_then(|t| text::remove(t, markers))
                };
                Ok(Change {
                    path,
                    before,
                    after,
                })
            }
        }
    }
}

impl Adapter for Tool {
    fn name(&self) -> &'static str {
        match self.kind {
            Kind::Codex => "Codex and ChatGPT desktop",
            Kind::Gemini => "Gemini CLI",
            Kind::Copilot => "Copilot CLI",
            Kind::Cursor => "Cursor",
            Kind::Amp => "Amp",
            Kind::Goose => "Goose",
            Kind::OpenCode => "OpenCode",
            Kind::Aider => "Aider",
        }
    }

    fn detect(&self) -> Detection {
        let mut found = Vec::new();
        let path = std::env::var_os("PATH").unwrap_or_default();
        for program in self.kind.programs() {
            if std::env::split_paths(&path).any(|d| d.join(program).is_file()) {
                found.push(format!("`{program}` on PATH"));
            }
        }
        for trace in self.kind.traces() {
            let at = if trace.starts_with('/') {
                PathBuf::from(trace)
            } else {
                self.home.join(trace)
            };
            if at.exists() {
                found.push(format!("{}", at.display()));
            }
        }
        Detection { found }
    }

    fn status(&self, scope: Scope) -> Result<Status, Error> {
        if self.targets(scope).is_empty() {
            // Nothing to write for this scope: nothing to be out of date.
            return Ok(Status::Installed);
        }
        let on = self.config_diff(scope, true)?;
        if on.iter().all(Change::is_noop) {
            return Ok(Status::Installed);
        }
        let off = self.config_diff(scope, false)?;
        if off.iter().all(Change::is_noop) {
            return Ok(Status::NotInstalled);
        }
        Ok(Status::Stale(
            on.iter()
                .filter(|c| !c.is_noop())
                .map(|c| {
                    let name = self.server.name();
                    format!("{}: `{name}` is missing or out of date", c.path.display())
                })
                .collect(),
        ))
    }

    fn config_diff(&self, scope: Scope, install: bool) -> Result<Vec<Change>, Error> {
        self.targets(scope)
            .iter()
            .map(|target| self.change(target, install))
            .collect()
    }
}

#[cfg(test)]
mod tests;
