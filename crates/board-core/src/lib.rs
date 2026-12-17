//! The board's types. No IO, no GPUI, and no crate of Vyne's editor.

use serde::{Deserialize, Serialize};

mod acp;
mod card;
mod deliverable;
pub mod git;
pub mod layout;
mod model;
pub mod node;
mod orchestrator;
mod remote;
mod rules;
mod terminal;
mod worktree;

pub use acp::{AcpError, AcpModel, AcpRequest, AcpResponse, Cancel, McpServer, VyneAcpAgent};
pub use card::{
    Action, Card, CardError, Claim, Stage, Status, next, overlapping, takeable, waiting_on,
};
pub use deliverable::{Deliverable, DeliverableError, slug_of, valid_host};
pub use model::{
    Attachment, AttachmentId, AttachmentKind, CardId, Knowledge, KnowledgeId, KnowledgeKind,
    KnowledgeStatus, Origin, ProjectInfo, ProjectRegistry, Question, QuestionId, Session,
    SessionId, Step, StepId, StepKind, StepStatus,
};
pub use orchestrator::*;
pub use remote::{Auth, Remote};
pub use rules::{
    Entry, Fleet, Live, Resolution, Resolved, Rule, RuleError, RuleStatus, Scope, Subject,
    first_match, glob_match, resolve,
};
pub use terminal::{
    TAB_ENV, TerminalError, TerminalHandle, TerminalLauncher, TerminalRequest, TerminalStatus,
};
pub use worktree::{
    Changes, Commit, DIFF_MAX, branch_of, follow_up, inside, valid_slug, worktree_dir,
};

/// Names a project, as the board and `vyne board --project` say it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProjectId(pub String);

/// The screens of the Board window, in the order of its sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Section {
    Projects,
    Agents,
    Rules,
    Deliverables,
    Workflow,
    Knowledge,
    Settings,
}

impl Section {
    /// Every screen, in the order of the sidebar.
    pub const ALL: [Section; 7] = [
        Section::Projects,
        Section::Agents,
        Section::Rules,
        Section::Deliverables,
        Section::Workflow,
        Section::Knowledge,
        Section::Settings,
    ];

    /// What the sidebar calls it.
    pub fn label(self) -> &'static str {
        match self {
            Section::Projects => "Projects",
            Section::Agents => "Agents",
            Section::Rules => "Rules",
            Section::Deliverables => "Deliverables",
            Section::Workflow => "Workflow",
            Section::Knowledge => "Knowledge",
            Section::Settings => "Settings",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_lists_the_seven_screens_in_order() {
        let labels: Vec<_> = Section::ALL.iter().map(|section| section.label()).collect();
        assert_eq!(
            labels,
            [
                "Projects",
                "Agents",
                "Rules",
                "Deliverables",
                "Workflow",
                "Knowledge",
                "Settings"
            ]
        );
    }
}
