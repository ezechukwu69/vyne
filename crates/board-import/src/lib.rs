//! Initial sync (M40): scans a codebase for work that is planned, in progress or done, and
//! proposes it as [`ImportCandidate`]s. Nothing here writes to the repository (except
//! [`write_back`], which is opt-in and commits in a new worktree) or to the board: the
//! engine reviews the candidates and commits the accepted ones.
//!
//! The pieces: [`Repo`] reads a project here or on a remote host; each [`Scanner`] finds
//! one kind of source; [`scan`] runs them and removes duplicates across sources;
//! [`group`] clusters candidates by heading or module when no orchestrator does it;
//! [`diff`] says what a re-scan found new, changed or vanished.
//!
//! Every scanner lists files with `git ls-files --cached --others --exclude-standard`, so
//! `.gitignore` applies. Outside a repository, a local project is walked, skipping hidden
//! and build directories. Files over [`Options::max_file_bytes`] are skipped.

mod candidate;
mod git;
mod markdown;
mod markers;
mod repo;
mod rescan;
mod writeback;

pub use candidate::{
    Class, ImportCandidate, Provenance, Source, Target, hash, normalize, truncate,
};
pub use repo::Repo;
pub use rescan::{Diff, Group, Known, State, diff, group, next_state};
pub use writeback::{WriteBack, write_back};

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Exec(#[from] board_exec::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("git: {0}")]
    Git(String),
    #[error("{0}")]
    Refused(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the user set for importing, kept by the engine as one setting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which sources to scan; empty means all.
    pub sources: Vec<Source>,
    /// How many commits of history to read; 0 reads none.
    pub depth: usize,
    /// The confidence, in percent, from which bulk accept and auto-accept take a candidate.
    pub threshold: u8,
    /// Accept new candidates above the threshold without review.
    pub auto_accept: bool,
    /// Allow [`write_back`]. Off: importing never changes the repository.
    pub write_back: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            depth: 200,
            threshold: 80,
            auto_accept: false,
            write_back: false,
        }
    }
}

/// How a scan runs.
#[derive(Clone, Debug)]
pub struct Options {
    pub sources: Vec<Source>,
    pub history_depth: usize,
    pub max_file_bytes: u64,
    pub max_files: usize,
    /// The branch others are measured against; found from the repository when absent.
    pub default_branch: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            history_depth: 200,
            max_file_bytes: 512 * 1024,
            max_files: 50_000,
            default_branch: None,
        }
    }
}

impl Options {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            sources: settings.sources.clone(),
            history_depth: settings.depth,
            ..Self::default()
        }
    }

    fn wants(&self, source: Source) -> bool {
        self.sources.is_empty() || self.sources.contains(&source)
    }
}

/// How far a scan is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// The scanner now running, or that just finished.
    pub scanner: &'static str,
    pub finished: usize,
    pub total: usize,
    /// Candidates found so far, before duplicates are removed.
    pub found: usize,
}

/// One kind of source.
pub trait Scanner: Send + Sync {
    fn name(&self) -> &'static str;
    fn source(&self) -> Source;
    fn scan(&self, repo: &Repo, options: &Options) -> Result<Vec<ImportCandidate>>;
}

/// Every scanner, in the order whose candidate wins a duplicate.
pub fn scanners() -> Vec<Box<dyn Scanner>> {
    vec![
        Box::new(markdown::PlanningDocs),
        Box::new(markdown::AgentPlans),
        Box::new(markers::CodeMarkers),
        Box::new(markers::SkippedTests),
        Box::new(git::Branches),
        Box::new(git::History),
    ]
}

/// Runs the scanners the options ask for, removes duplicates across sources and groups
/// what is left. A scanner that fails stops the scan: a half-read repository would make
/// the re-scan call everything it missed vanished.
pub fn scan(
    repo: &Repo,
    options: &Options,
    progress: &mut dyn FnMut(Progress),
) -> Result<Vec<ImportCandidate>> {
    let all: Vec<_> = scanners()
        .into_iter()
        .filter(|scanner| options.wants(scanner.source()))
        .collect();
    let total = all.len();
    let mut found = Vec::new();
    for (finished, scanner) in all.iter().enumerate() {
        progress(Progress {
            scanner: scanner.name(),
            finished,
            total,
            found: found.len(),
        });
        found.extend(scanner.scan(repo, options)?);
    }
    let mut candidates = dedupe(found);
    for candidate in &mut candidates {
        candidate.group = rescan::heuristic_group(candidate);
    }
    progress(Progress {
        scanner: "done",
        finished: total,
        total,
        found: candidates.len(),
    });
    Ok(candidates)
}

/// Merges candidates that say the same thing, such as a TODO comment and a roadmap line:
/// the earlier source keeps the candidate and gains the other's provenance. Only
/// candidates of one class merge, and short titles never do.
fn dedupe(found: Vec<ImportCandidate>) -> Vec<ImportCandidate> {
    let mut kept: Vec<ImportCandidate> = Vec::new();
    let mut by_title = std::collections::HashMap::new();
    let mut by_fingerprint = std::collections::HashSet::new();
    for candidate in found {
        if !by_fingerprint.insert(candidate.fingerprint.clone()) {
            continue;
        }
        let key = (candidate.class, normalize(&candidate.title));
        if key.1.len() >= 12
            && let Some(&at) = by_title.get(&key)
        {
            let first: &mut ImportCandidate = &mut kept[at];
            first.provenance.extend(candidate.provenance);
            first.confidence = first.confidence.max(candidate.confidence);
            continue;
        }
        by_title.insert(key, kept.len());
        kept.push(candidate);
    }
    kept
}

#[cfg(test)]
mod tests;
