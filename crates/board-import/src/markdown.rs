//! The planning docs and the plan files agents leave in a repository: headings, and the
//! checklists under them.
//!
//! Agent plan files (checked 2026-12-02, they move between versions): Claude Code writes
//! its plans to `~/.claude/plans`, outside the repository, but projects keep their own in
//! `.claude/`; Cursor uses `.cursor/plans/`, Kiro `.kiro/specs/*/tasks.md`, Task Master
//! `.taskmaster/`, Vyne `.vyne/`. So a Markdown file below one of those dot directories,
//! with `plan`, `todo` or `task` in its path, is a plan file. A directory that
//! `.gitignore` hides is not read, as for every scanner.

use board_core::{KnowledgeKind, Stage};

use crate::candidate::{Class, ImportCandidate, Provenance, Source, Target, normalize};
use crate::{Options, Repo, Result, Scanner};

const AGENT_DIRS: &[&str] = &[
    ".claude",
    ".vyne",
    ".cursor",
    ".kiro",
    ".codex",
    ".windsurf",
    ".agent",
    ".agents",
    ".taskmaster",
    ".gemini",
];
const PLAN_NAMES: &[&str] = &["roadmap", "todo", "plan", "backlog"];
/// Headings of `CLAUDE.md` and `AGENTS.md` that hold tasks.
const TASK_HEADINGS: &[&str] = &["task", "todo", "roadmap", "backlog", "plan", "next", "work"];

/// One list item of a document.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub text: String,
    pub done: bool,
    pub line: usize,
    pub headings: Vec<String>,
}

/// What counts as an item.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `- [ ]` and `- [x]` only.
    Checklist,
    /// Also numbered steps, which plans written by agents use.
    Steps,
    /// Also plain bullets, which a changelog's entries are.
    Bullets,
}

pub(crate) fn parse(text: &str, mode: Mode) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    let mut headings: Vec<(usize, String)> = Vec::new();
    let mut fenced = false;
    // The indent of the item that continuation lines may extend.
    let mut open: Option<usize> = None;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            open = None;
            continue;
        }
        if fenced {
            continue;
        }
        let indent = line.len() - trimmed.len();
        if let Some((level, title)) = heading(trimmed) {
            headings.retain(|(have, _)| *have < level);
            headings.push((level, title));
            open = None;
            continue;
        }
        if let Some((done, body)) = item(trimmed, mode) {
            items.push(Item {
                text: body.to_owned(),
                done,
                line: index + 1,
                headings: headings.iter().map(|(_, title)| title.clone()).collect(),
            });
            open = Some(indent);
            continue;
        }
        match (open, items.last_mut()) {
            (Some(at), Some(last)) if !trimmed.is_empty() && indent > at => {
                last.text.push(' ');
                last.text.push_str(trimmed);
            }
            _ => open = None,
        }
    }
    items
}

fn heading(line: &str) -> Option<(usize, String)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = line[level..].strip_prefix(' ')?;
    (1..=6)
        .contains(&level)
        .then(|| (level, rest.trim().trim_end_matches('#').trim().to_owned()))
}

fn item(line: &str, mode: Mode) -> Option<(bool, &str)> {
    let rest = ["- ", "* ", "+ "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark));
    if let Some(rest) = rest {
        for (box_, done) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
            if let Some(body) = rest.strip_prefix(box_) {
                return Some((done, body.trim()));
            }
        }
        return (mode == Mode::Bullets && !rest.trim().is_empty()).then(|| (true, rest.trim()));
    }
    if mode == Mode::Steps {
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        if digits > 0
            && let Some(body) = line[digits..].strip_prefix(". ")
        {
            return Some((false, body.trim()));
        }
    }
    None
}

fn components(path: &str) -> impl Iterator<Item = &str> {
    path.split('/')
}

fn stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_lowercase()
}

fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase())
}

fn is_markdown(path: &str) -> bool {
    matches!(extension(path).as_str(), "md" | "markdown")
}

fn candidate(source: Source, file: &str, item: &Item, confidence: u8) -> ImportCandidate {
    let (class, target) = if item.done {
        (
            Class::Done,
            Target::Knowledge {
                kind: KnowledgeKind::ImplementedFeature,
            },
        )
    } else {
        (Class::Todo, Target::Card { stage: Stage::Plan })
    };
    // The box is left out of the key, so that ticking an item changes it and does not
    // make a second one.
    let key = format!(
        "{file}|{}|{}",
        item.headings.join(">"),
        normalize(&item.text)
    );
    let mut provenance = Provenance::file(source, file, item.line);
    provenance.headings = item.headings.clone();
    ImportCandidate::new(
        source,
        &key,
        class,
        target,
        &item.text,
        item.text.clone(),
        confidence,
        provenance,
    )
}

pub(crate) struct PlanningDocs;

impl PlanningDocs {
    /// How a file is read, if it is a planning doc.
    fn kind(path: &str) -> Option<DocKind> {
        if components(path).any(|part| part.starts_with('.')) || !is_markdown_like(path) {
            return None;
        }
        let stem = stem(path);
        if stem.starts_with("changelog") {
            return Some(DocKind::Changelog);
        }
        if PLAN_NAMES.iter().any(|name| stem.starts_with(name)) {
            return Some(DocKind::Plan);
        }
        if matches!(stem.as_str(), "claude" | "agents") {
            return Some(DocKind::Instructions);
        }
        (path.starts_with("docs/") && is_markdown(path)).then_some(DocKind::Plan)
    }
}

fn is_markdown_like(path: &str) -> bool {
    is_markdown(path) || matches!(extension(path).as_str(), "txt" | "") || !path.contains('.')
}

#[derive(Clone, Copy)]
enum DocKind {
    Plan,
    Changelog,
    Instructions,
}

impl Scanner for PlanningDocs {
    fn name(&self) -> &'static str {
        "planning docs"
    }

    fn source(&self) -> Source {
        Source::PlanningDoc
    }

    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>> {
        let mut found = Vec::new();
        for path in repo.files(options.max_files)? {
            let Some(kind) = Self::kind(path) else {
                continue;
            };
            let Some(text) = repo.read(path, options.max_file_bytes)? else {
                continue;
            };
            let mode = if matches!(kind, DocKind::Changelog) {
                Mode::Bullets
            } else {
                Mode::Checklist
            };
            for item in parse(&text, mode) {
                let keep = match kind {
                    DocKind::Plan => true,
                    DocKind::Changelog => item
                        .headings
                        .iter()
                        .any(|heading| heading.to_lowercase().contains("unreleased")),
                    DocKind::Instructions => item.headings.iter().any(|heading| {
                        let heading = heading.to_lowercase();
                        TASK_HEADINGS.iter().any(|word| heading.contains(word))
                    }),
                };
                if keep {
                    let sure = if matches!(kind, DocKind::Changelog) {
                        70
                    } else {
                        85
                    };
                    found.push(candidate(Source::PlanningDoc, path, &item, sure));
                }
            }
        }
        Ok(found)
    }
}

pub(crate) struct AgentPlans;

impl AgentPlans {
    fn is_plan(path: &str) -> bool {
        let first = components(path).next().unwrap_or_default();
        let lower = path.to_lowercase();
        AGENT_DIRS.contains(&first)
            && is_markdown(path)
            && ["plan", "todo", "task"]
                .iter()
                .any(|word| lower.contains(word))
    }
}

impl Scanner for AgentPlans {
    fn name(&self) -> &'static str {
        "agent plan files"
    }

    fn source(&self) -> Source {
        Source::AgentPlan
    }

    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>> {
        let mut found = Vec::new();
        for path in repo.files(options.max_files)? {
            if !Self::is_plan(path) {
                continue;
            }
            let Some(text) = repo.read(path, options.max_file_bytes)? else {
                continue;
            };
            for item in parse(&text, Mode::Steps) {
                found.push(candidate(Source::AgentPlan, path, &item, 80));
            }
        }
        Ok(found)
    }
}
