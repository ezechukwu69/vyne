//! What the board holds besides cards, and the one trait through which it learns of
//! Vyne's projects (docs/vyne-integration.md).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ProjectId;

macro_rules! id {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);
    )*};
}

id!(
    /// A card, as the store numbers it.
    CardId,
    /// A live agent session.
    SessionId,
    StepId,
    QuestionId,
    KnowledgeId,
    /// Something the user attached to a card or a draft.
    AttachmentId
);

/// Where a session runs, which the board shows on its cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    VyneAcp,
    VyneTerminal,
    External,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::VyneAcp => "vyne_acp",
            Origin::VyneTerminal => "vyne_terminal",
            Origin::External => "external",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "vyne_acp" => Origin::VyneAcp,
            "vyne_terminal" => Origin::VyneTerminal,
            "external" => Origin::External,
            _ => return None,
        })
    }
}

/// A live agent session: the agent, its model, where it works and when it was last heard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    /// The agent's kind, as it names itself (`claude-code`, say). Cards are assigned to it.
    pub agent: String,
    pub origin: Origin,
    pub model: Option<String>,
    pub cwd: String,
    pub project: Option<ProjectId>,
    pub started_ms: u64,
    pub heartbeat_ms: u64,
    pub ended_ms: Option<u64>,
    /// The Vyne terminal tab the agent runs in (`board_core::TAB_ENV`), for a session of
    /// origin `vyne_terminal`: what "Jump to terminal" shows.
    #[serde(default)]
    pub tab: Option<String>,
}

impl Session {
    /// Whether the session has not ended and was heard from within `timeout_ms`.
    pub fn live(&self, now_ms: u64, timeout_ms: u64) -> bool {
        self.ended_ms.is_none() && self.heartbeat_ms.saturating_add(timeout_ms) >= now_ms
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Edit,
    Command,
    Test,
    Visual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Done,
    Failed,
}

/// A progress event of a card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    pub card: crate::CardId,
    pub session: SessionId,
    pub title: String,
    pub detail: String,
    pub kind: StepKind,
    pub status: StepStatus,
    /// The path of a screenshot, on visual steps.
    pub screenshot: Option<String>,
    pub at_ms: u64,
}

/// What an attachment is: a picture or a file kept in the project, a piece of text, or a
/// link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
    File,
    Text,
    Link,
}

impl AttachmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AttachmentKind::Image => "image",
            AttachmentKind::File => "file",
            AttachmentKind::Text => "text",
            AttachmentKind::Link => "link",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Image, Self::File, Self::Text, Self::Link]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

/// Context the user gave a card or a draft, which its agent reads with it. `body` is the
/// absolute path of the kept copy for an image or a file, the text itself, or the URL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: AttachmentId,
    pub card: crate::CardId,
    pub project: ProjectId,
    pub kind: AttachmentKind,
    pub title: String,
    pub body: String,
    pub at_ms: u64,
}

/// A Needs You item raised by an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub id: QuestionId,
    pub card: crate::CardId,
    pub session: SessionId,
    pub text: String,
    pub answer: Option<String>,
    pub asked_ms: u64,
    pub answered_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeKind {
    Decision,
    Convention,
    ImplementedFeature,
    ModuleNote,
    KnownIssue,
}

impl KnowledgeKind {
    /// What an entry of this kind becomes when a newer entry replaces it: a known issue
    /// is resolved, anything else is superseded.
    pub fn closed_as(self) -> KnowledgeStatus {
        match self {
            Self::KnownIssue => KnowledgeStatus::Resolved,
            _ => KnowledgeStatus::Superseded,
        }
    }
}

/// Whether an entry still holds. Only active entries are injected and searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeStatus {
    Active,
    Resolved,
    Superseded,
}

impl KnowledgeStatus {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "active" => Some(Self::Active),
            "resolved" => Some(Self::Resolved),
            "superseded" => Some(Self::Superseded),
            _ => None,
        }
    }
}

/// An entry of a project's shared knowledge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knowledge {
    pub id: KnowledgeId,
    pub project: ProjectId,
    pub kind: KnowledgeKind,
    pub status: KnowledgeStatus,
    pub title: String,
    pub body: String,
    pub card: Option<crate::CardId>,
    pub files: Vec<String>,
    pub at_ms: u64,
}

/// A project as the board sees it. Its id is its root, as Vyne's known projects are
/// kept: a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub id: ProjectId,
    pub name: String,
    pub root: PathBuf,
}

/// What the board needs to know of Vyne's projects. Implemented by Vyne over its known
/// projects (M19), so that the board keeps no copy. Called from engine threads, so it
/// must not wait on the Scheme thread.
pub trait ProjectRegistry: Send + Sync {
    /// Every project Vyne knows, the latest first.
    fn projects(&self) -> Vec<ProjectInfo>;

    /// One project by its id.
    fn project(&self, id: &ProjectId) -> Option<ProjectInfo> {
        self.projects()
            .into_iter()
            .find(|project| &project.id == id)
    }

    /// The project that holds a path, found as Vyne finds roots.
    fn project_for_path(&self, path: &Path) -> Option<ProjectInfo>;

    /// Adds a project connected from the board's UI.
    fn add_project(&self, root: &Path) -> Result<ProjectInfo, String>;

    /// Removes a project from the known ones. Nothing on disk is touched.
    fn remove_project(&self, id: &ProjectId) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use KnowledgeKind::*;
    use KnowledgeStatus::*;

    #[test]
    fn a_replaced_entry_is_resolved_if_an_issue_and_superseded_otherwise() {
        for (kind, closed) in [
            (Decision, Superseded),
            (Convention, Superseded),
            (ImplementedFeature, Superseded),
            (ModuleNote, Superseded),
            (KnownIssue, Resolved),
        ] {
            assert_eq!(kind.closed_as(), closed, "{kind:?}");
        }
    }

    #[test]
    fn a_status_is_parsed_from_what_it_is_stored_as() {
        for (text, status) in [
            ("active", Some(Active)),
            ("resolved", Some(Resolved)),
            ("superseded", Some(Superseded)),
            ("gone", None),
        ] {
            assert_eq!(KnowledgeStatus::parse(text), status, "{text}");
        }
    }
}
