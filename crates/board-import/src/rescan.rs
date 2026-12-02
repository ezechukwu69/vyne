//! Grouping without an orchestrator, and what a re-scan found.

use serde::{Deserialize, Serialize};

use crate::candidate::{ImportCandidate, Source};

/// Where a candidate stands in review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pending,
    Accepted,
    Rejected,
    /// Folded into another candidate by the user.
    Merged,
    /// Replaced by the parts the user split it into.
    Split,
    /// The source is gone, and the user had not decided.
    Vanished,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Accepted => "accepted",
            State::Rejected => "rejected",
            State::Merged => "merged",
            State::Split => "split",
            State::Vanished => "vanished",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [
            State::Pending,
            State::Accepted,
            State::Rejected,
            State::Merged,
            State::Split,
            State::Vanished,
        ]
        .into_iter()
        .find(|state| state.as_str() == text)
    }
}

/// What the store remembers of a candidate, as far as diffing needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub fingerprint: String,
    pub content_hash: String,
    pub state: State,
}

/// What a re-scan found, by fingerprint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Diff {
    pub new: Vec<String>,
    /// Same item, changed source, or an item that came back.
    pub changed: Vec<String>,
    pub vanished: Vec<String>,
}

/// Compares a scan with what is known. Rejected, merged and split items are not new, and
/// are not proposed again unless their source changed; an item already gone is not
/// reported gone twice.
pub fn diff(known: &[Known], scanned: &[ImportCandidate]) -> Diff {
    let by_fingerprint: std::collections::HashMap<_, _> =
        known.iter().map(|k| (k.fingerprint.as_str(), k)).collect();
    let mut out = Diff::default();
    let mut present = std::collections::HashSet::new();
    for candidate in scanned {
        present.insert(candidate.fingerprint.as_str());
        match by_fingerprint.get(candidate.fingerprint.as_str()) {
            None => out.new.push(candidate.fingerprint.clone()),
            Some(old) => {
                if old.content_hash != candidate.content_hash || old.state == State::Vanished {
                    out.changed.push(candidate.fingerprint.clone());
                }
            }
        }
    }
    for old in known {
        if !present.contains(old.fingerprint.as_str())
            && matches!(old.state, State::Pending | State::Accepted)
        {
            out.vanished.push(old.fingerprint.clone());
        }
    }
    out
}

/// The state a known item moves to when it is scanned again. Whatever the user decided
/// holds, unless the source changed: then a rejected, merged or split item is proposed
/// again, and so is one that vanished and came back.
pub fn next_state(old: State, changed: bool) -> State {
    match old {
        State::Accepted | State::Pending => old,
        _ if changed => State::Pending,
        _ => old,
    }
}

/// The heading or module a candidate belongs to.
pub(crate) fn heuristic_group(candidate: &ImportCandidate) -> String {
    let Some(first) = candidate.provenance.first() else {
        return String::new();
    };
    match first.source {
        Some(Source::PlanningDoc | Source::AgentPlan) => {
            let file = first.file.as_deref().unwrap_or_default();
            match first.headings.last() {
                Some(heading) => format!("{file} > {heading}"),
                None => file.to_owned(),
            }
        }
        Some(Source::CodeMarker | Source::SkippedTest) => {
            module(first.file.as_deref().unwrap_or_default())
        }
        Some(Source::Branch) => "Branches".to_owned(),
        Some(Source::History) => "History".to_owned(),
        None => String::new(),
    }
}

/// The module path of a file: its directory, down to three components.
fn module(file: &str) -> String {
    let parts: Vec<&str> = file.split('/').collect();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    if dirs.is_empty() {
        return "(root)".to_owned();
    }
    dirs[..dirs.len().min(3)].join("/")
}

/// A cluster proposed as one deliverable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Group {
    pub name: String,
    pub fingerprints: Vec<String>,
}

/// Clusters candidates by their heading or module path, in the order they were found.
pub fn group(candidates: &[ImportCandidate]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for candidate in candidates {
        match groups
            .iter_mut()
            .find(|group| group.name == candidate.group)
        {
            Some(group) => group.fingerprints.push(candidate.fingerprint.clone()),
            None => groups.push(Group {
                name: candidate.group.clone(),
                fingerprints: vec![candidate.fingerprint.clone()],
            }),
        }
    }
    groups
}
