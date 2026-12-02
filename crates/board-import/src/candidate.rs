//! What a scanner proposes, where it came from, and how it is told from the rest.

use board_core::{KnowledgeKind, Stage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Which scanner found a candidate. The order is the order a duplicate is settled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    PlanningDoc,
    AgentPlan,
    CodeMarker,
    SkippedTest,
    Branch,
    History,
}

/// Whether the work is still to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Todo,
    InProgress,
    Done,
}

/// What an accepted candidate becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    Card { stage: Stage },
    Knowledge { kind: KnowledgeKind },
}

/// Where a candidate was found. Whatever applies is set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    pub source: Option<Source>,
    pub file: Option<String>,
    pub line: Option<u32>,
    /// The headings above it, outermost first.
    #[serde(default)]
    pub headings: Vec<String>,
    pub commit: Option<String>,
    pub branch: Option<String>,
    pub worktree: Option<String>,
}

impl Provenance {
    pub fn file(source: Source, file: &str, line: usize) -> Self {
        Self {
            source: Some(source),
            file: Some(file.to_owned()),
            line: u32::try_from(line).ok(),
            ..Self::default()
        }
    }

    /// As a person reads it: `file:line`, with the heading path, commit or branch.
    pub fn show(&self) -> String {
        let mut text = match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("{file}:{line}"),
            (Some(file), None) => file.clone(),
            _ => String::new(),
        };
        let mut add = |part: String| {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str(&part);
        };
        if !self.headings.is_empty() {
            add(self.headings.join(" > "));
        }
        if let Some(branch) = &self.branch {
            add(format!("branch {branch}"));
        }
        if let Some(commit) = &self.commit {
            add(format!("commit {commit}"));
        }
        if let Some(worktree) = &self.worktree {
            add(format!("worktree {worktree}"));
        }
        text
    }
}

/// One proposed card or knowledge entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportCandidate {
    /// Names the item across scans: it does not change when a line moves.
    pub fingerprint: String,
    /// Changes when the item's own text, class or target does. A re-scan reads it.
    pub content_hash: String,
    pub class: Class,
    pub target: Target,
    pub title: String,
    pub detail: String,
    /// The heading or module this belongs to, for grouping.
    pub group: String,
    /// Tags the orchestrator suggested; scanners leave it empty.
    #[serde(default)]
    pub tags: Vec<String>,
    /// How sure the scanner is that this is real work, in percent.
    pub confidence: u8,
    pub provenance: Vec<Provenance>,
}

impl ImportCandidate {
    /// `key` is what makes the item itself, apart from where it sits: the fingerprint
    /// is its hash with the source.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        source: Source,
        key: &str,
        class: Class,
        target: Target,
        title: &str,
        detail: String,
        confidence: u8,
        provenance: Provenance,
    ) -> Self {
        let title = truncate(title, 160);
        let content_hash = hash(&[&format!("{class:?}{target:?}"), &title, &detail]);
        Self {
            fingerprint: hash(&[&format!("{source:?}"), key]),
            content_hash,
            class,
            target,
            title,
            detail,
            group: String::new(),
            tags: Vec::new(),
            confidence,
            provenance: vec![provenance],
        }
    }

    /// The detail, then where the item came from.
    pub fn body(&self) -> String {
        let mut body = self.detail.clone();
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str("Found in:");
        for from in &self.provenance {
            body.push_str("\n- ");
            body.push_str(&from.show());
        }
        body
    }
}

/// A short, stable digest of `parts`.
pub fn hash(parts: &[&str]) -> String {
    let mut sha = Sha256::new();
    for part in parts {
        sha.update(part.as_bytes());
        sha.update([0x1f]);
    }
    sha.finalize()
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Lower case letters and digits only, so that wording-neutral edits do not change identity.
pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// At most `most` characters, with an ellipsis if cut.
pub fn truncate(text: &str, most: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let cut: String = text.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}
