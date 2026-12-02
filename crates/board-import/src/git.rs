//! Git: branches and worktrees that are ahead of the default branch (work in progress),
//! and the history (work done, and decisions taken), read conventional-commit aware.

use board_core::{KnowledgeKind, Stage};

use crate::candidate::{Class, ImportCandidate, Provenance, Source, Target};
use crate::{Options, Repo, Result, Scanner};

/// `git log` fields: the record ends with 0x1e, its parts are split by 0x1f.
const LOG: &str = "--format=%H%x1f%s%x1f%b%x1e";

fn quoted(text: &str) -> String {
    board_exec::quote(text)
}

/// The branch the others are measured against: asked for, else `origin`'s head, else
/// `main` or `master`.
fn default_branch(repo: &Repo, options: &Options) -> Option<String> {
    if let Some(name) = &options.default_branch {
        return Some(name.clone());
    }
    if let Ok(head) = repo.git("symbolic-ref --short refs/remotes/origin/HEAD") {
        let name = head.trim().strip_prefix("origin/").unwrap_or(head.trim());
        if repo
            .git(&format!(
                "rev-parse --verify -q {}",
                quoted(&format!("refs/heads/{name}"))
            ))
            .is_ok()
        {
            return Some(name.to_owned());
        }
    }
    ["main", "master"].into_iter().find_map(|name| {
        repo.git(&format!("rev-parse --verify -q refs/heads/{name}"))
            .ok()
            .map(|_| name.to_owned())
    })
}

struct Worktree {
    path: String,
    head: String,
    branch: Option<String>,
}

/// The linked worktrees: the first block of `git worktree list` is the main one.
fn worktrees(repo: &Repo) -> Vec<Worktree> {
    let Ok(text) = repo.git("worktree list --porcelain") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for block in text.split("\n\n").skip(1) {
        let mut tree = Worktree {
            path: String::new(),
            head: String::new(),
            branch: None,
        };
        for line in block.lines() {
            if let Some(path) = line.strip_prefix("worktree ") {
                tree.path = path.to_owned();
            } else if let Some(head) = line.strip_prefix("HEAD ") {
                tree.head = head.to_owned();
            } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
                tree.branch = Some(branch.to_owned());
            }
        }
        if !tree.path.is_empty() && !tree.head.is_empty() {
            found.push(tree);
        }
    }
    found
}

pub(crate) struct Branches;

impl Scanner for Branches {
    fn name(&self) -> &'static str {
        "git branches and worktrees"
    }

    fn source(&self) -> Source {
        Source::Branch
    }

    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>> {
        if !repo.is_git() {
            return Ok(Vec::new());
        }
        let Some(default) = default_branch(repo, options) else {
            return Ok(Vec::new());
        };
        let trees = worktrees(repo);
        let refs = repo.git("for-each-ref refs/heads '--format=%(refname:short)'")?;
        let mut found = Vec::new();
        for branch in refs
            .lines()
            .map(str::trim)
            .filter(|b| !b.is_empty() && *b != default)
        {
            let tree = trees
                .iter()
                .find(|tree| tree.branch.as_deref() == Some(branch));
            let mut provenance = Provenance {
                source: Some(Source::Branch),
                ..Provenance::default()
            };
            provenance.branch = Some(branch.to_owned());
            provenance.worktree = tree.map(|tree| tree.path.clone());
            if let Some(candidate) = ahead(
                repo,
                &default,
                branch,
                &format!("branch:{branch}"),
                branch,
                provenance,
            )? {
                found.push(candidate);
            }
        }
        // A worktree on a detached head has no branch to name it.
        for tree in trees.iter().filter(|tree| tree.branch.is_none()) {
            let mut provenance = Provenance {
                source: Some(Source::Branch),
                ..Provenance::default()
            };
            provenance.worktree = Some(tree.path.clone());
            let label = format!(
                "worktree {}",
                tree.path.rsplit('/').next().unwrap_or(&tree.path)
            );
            if let Some(candidate) = ahead(
                repo,
                &default,
                &tree.head,
                &format!("worktree:{}", tree.path),
                &label,
                provenance,
            )? {
                found.push(candidate);
            }
        }
        Ok(found)
    }
}

/// A candidate for `tip` if it holds commits the default branch lacks.
fn ahead(
    repo: &Repo,
    default: &str,
    tip: &str,
    key: &str,
    label: &str,
    provenance: Provenance,
) -> Result<Option<ImportCandidate>> {
    let range = format!("{}..{}", quoted(default), quoted(tip));
    let count: usize = repo
        .git(&format!("rev-list --count {range}"))?
        .trim()
        .parse()
        .unwrap_or(0);
    if count == 0 {
        return Ok(None);
    }
    let log = repo.git(&format!("log -n 15 --format=%h%x20%s {range}"))?;
    let detail = format!("{count} commit(s) ahead of {default}:\n{}", log.trim_end());
    let title = format!("Finish {label}");
    Ok(Some(ImportCandidate::new(
        Source::Branch,
        key,
        Class::InProgress,
        Target::Card {
            stage: Stage::Build,
        },
        &title,
        detail,
        75,
        provenance,
    )))
}

pub(crate) struct History;

/// A conventional commit's type and description, if the subject is one.
fn conventional(subject: &str) -> Option<(&str, &str)> {
    let (head, description) = subject.split_once(": ")?;
    let kind = head.split(['(', '!']).next()?;
    let valid = !kind.is_empty() && kind.chars().all(|c| c.is_ascii_lowercase());
    (valid && head.len() <= kind.len() + 40).then_some((kind, description.trim()))
}

fn is_decision(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["switch to", "migrate to", "move to", "adopt ", "replace "]
        .iter()
        .any(|start| lower.starts_with(start))
        || lower.contains(" instead of ")
}

impl Scanner for History {
    fn name(&self) -> &'static str {
        "git history"
    }

    fn source(&self) -> Source {
        Source::History
    }

    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>> {
        if options.history_depth == 0 || !repo.is_git() {
            return Ok(Vec::new());
        }
        // A repository with no commit has no history, which `git log` calls an error.
        let Ok(log) = repo.git(&format!("log -n {} {LOG}", options.history_depth)) else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for record in log.split('\u{1e}') {
            let mut parts = record.trim().splitn(3, '\u{1f}');
            let (Some(sha), Some(subject)) = (parts.next(), parts.next()) else {
                continue;
            };
            let body = parts.next().unwrap_or_default().trim();
            let short: String = sha.chars().take(8).collect();
            let (title, kind, confidence) = match proposal(subject) {
                Some(found) => found,
                None => continue,
            };
            let mut provenance = Provenance {
                source: Some(Source::History),
                ..Provenance::default()
            };
            provenance.commit = Some(short.clone());
            let detail = if body.is_empty() {
                subject.to_owned()
            } else {
                format!("{subject}\n\n{body}")
            };
            found.push(ImportCandidate::new(
                Source::History,
                sha,
                Class::Done,
                Target::Knowledge { kind },
                &title,
                detail,
                confidence,
                provenance,
            ));
        }
        Ok(found)
    }
}

/// What a commit subject says was done: its title, the entry it makes and how sure we are.
fn proposal(subject: &str) -> Option<(String, KnowledgeKind, u8)> {
    if let Some(rest) = subject
        .strip_prefix("Merge branch ")
        .or_else(|| subject.strip_prefix("Merge pull request "))
    {
        return Some((
            format!("Merged {}", rest.trim()),
            KnowledgeKind::ImplementedFeature,
            60,
        ));
    }
    match conventional(subject) {
        Some((_, description)) if is_decision(description) => {
            Some((description.to_owned(), KnowledgeKind::Decision, 55))
        }
        Some(("feat", description)) => Some((
            description.to_owned(),
            KnowledgeKind::ImplementedFeature,
            70,
        )),
        Some(("perf", description)) => Some((
            description.to_owned(),
            KnowledgeKind::ImplementedFeature,
            60,
        )),
        Some(_) => None,
        None if is_decision(subject) => Some((subject.to_owned(), KnowledgeKind::Decision, 55)),
        None => {
            let first = subject.split_whitespace().next()?.to_lowercase();
            ["add", "implement", "introduce", "support"]
                .contains(&first.as_str())
                .then(|| (subject.to_owned(), KnowledgeKind::ImplementedFeature, 50))
        }
    }
}
