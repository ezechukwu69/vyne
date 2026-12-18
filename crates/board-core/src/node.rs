//! The goal graph (M52): a goal's nodes, their statuses and who may move them, the edges
//! between them, the goal's own status, and an agent's live state. See
//! docs/board/graph-plan.md, "The model". No IO and no clock.
//!
//! Nodes are stored as cards. Until the kanban goes (M57), a card keeps its old status for the
//! old screens and the claim tools, and its node status beside it: [`card_status_for`] gives
//! the old status a node status stands for, and the card's methods move both.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{CardId, Status};

/// A node's stored status. *Pending* and *ready* are not stored: an `Open` node is one or the
/// other, as its edges say ([`Shown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    Open,
    Running,
    Blocked,
    NeedsReview,
    Done,
    Failed,
    /// Taken out of the graph (`revise_graph`, cancel): kept for the log, it holds up nothing
    /// and counts for nothing.
    Removed,
}

impl NodeStatus {
    pub const ALL: [NodeStatus; 7] = [
        NodeStatus::Open,
        NodeStatus::Running,
        NodeStatus::Blocked,
        NodeStatus::NeedsReview,
        NodeStatus::Done,
        NodeStatus::Failed,
        NodeStatus::Removed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            NodeStatus::Open => "open",
            NodeStatus::Running => "running",
            NodeStatus::Blocked => "blocked",
            NodeStatus::NeedsReview => "needs_review",
            NodeStatus::Done => "done",
            NodeStatus::Failed => "failed",
            NodeStatus::Removed => "removed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        NodeStatus::ALL
            .into_iter()
            .find(|status| status.as_str() == text)
    }

    /// The node status an old card status stands for: what the migration of M52 wrote.
    pub fn of_card(status: Status) -> Self {
        match status {
            Status::Draft | Status::Queued | Status::Assigned | Status::WaitingForAgent => {
                NodeStatus::Open
            }
            Status::Claimed => NodeStatus::Running,
            Status::NeedsYou => NodeStatus::Blocked,
            Status::Completed => NodeStatus::Done,
            Status::Failed => NodeStatus::Failed,
        }
    }
}

/// The old card status a node status stands for, so the claim tools and the old screens go on
/// working until M57.
pub fn card_status_for(node: NodeStatus, assigned: bool) -> Status {
    match node {
        NodeStatus::Open if assigned => Status::Assigned,
        NodeStatus::Open => Status::Queued,
        NodeStatus::Running => Status::Claimed,
        NodeStatus::Blocked => Status::NeedsYou,
        NodeStatus::NeedsReview | NodeStatus::Done => Status::Completed,
        NodeStatus::Failed | NodeStatus::Removed => Status::Failed,
    }
}

/// A node's status as shown: the stored one, with `Open` told apart by the edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    Pending,
    Ready,
    Running,
    Blocked,
    NeedsReview,
    Done,
    Failed,
    Removed,
}

impl Shown {
    pub fn of(status: NodeStatus, ready: bool) -> Self {
        match status {
            NodeStatus::Open if ready => Shown::Ready,
            NodeStatus::Open => Shown::Pending,
            NodeStatus::Running => Shown::Running,
            NodeStatus::Blocked => Shown::Blocked,
            NodeStatus::NeedsReview => Shown::NeedsReview,
            NodeStatus::Done => Shown::Done,
            NodeStatus::Failed => Shown::Failed,
            NodeStatus::Removed => Shown::Removed,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Shown::Pending => "pending",
            Shown::Ready => "ready",
            Shown::Running => "running",
            Shown::Blocked => "blocked",
            Shown::NeedsReview => "needs_review",
            Shown::Done => "done",
            Shown::Failed => "failed",
            Shown::Removed => "removed",
        }
    }
}

/// What a node is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// The master's planning of the goal.
    Plan,
    Work,
    /// A check of other nodes' work: tests, a review.
    Check,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Plan => "plan",
            NodeKind::Work => "work",
            NodeKind::Check => "check",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [NodeKind::Plan, NodeKind::Work, NodeKind::Check]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

/// What can happen to a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeAction {
    /// A ready node is started: dispatched by the engine or the master, or claimed by an agent.
    Start,
    /// The agent asks something (`ask_user`).
    Ask,
    /// The master or the user answers.
    Answer,
    /// SIGSTOP and SIGCONT: the node stays running, shown paused.
    Pause,
    Resume,
    /// The agent says it is done (`complete_card`).
    Complete,
    /// The work is accepted and merged into the goal's branch.
    Accept,
    /// Merging into the goal's branch conflicted.
    MergeConflict,
    /// The work goes back, with a note.
    SendBack,
    /// `fail_card`, an exit that is not 0, or the user kills the agent.
    Fail,
    /// The run's host and agent are gone.
    Lost,
    /// The agent exited 0 without saying done or failed.
    EndedSilently,
    Retry,
    Cancel,
}

impl NodeAction {
    /// Whether the node's attempt goes up: it is to be worked on again.
    pub fn raises_attempt(self) -> bool {
        matches!(self, NodeAction::SendBack | NodeAction::Lost)
    }
}

/// Who acts on a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Actor {
    User,
    /// The goal's master agent; `held` while the user holds it (`H`).
    Master {
        held: bool,
    },
    /// The agent that works on the node.
    Agent,
    /// The engine itself: dispatch, the reconciler, merging.
    Engine,
}

/// How many lost runs block a node: the run lost this many times leaves it blocked, not ready.
pub const LOST_LIMIT: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NodeError {
    #[error("a {} node cannot take {action:?}", status.as_str())]
    Illegal {
        status: NodeStatus,
        action: NodeAction,
    },
    #[error("the node waits on nodes that are not done")]
    NotReady,
    #[error("{actor:?} may not {action:?} a node")]
    NotAllowed { actor: Actor, action: NodeAction },
    #[error("the master is held by the user: nothing changes until they let it go")]
    Held,
    #[error("a {} node is the user's to change: ask them", status.as_str())]
    WaitsForUser { status: NodeStatus },
}

/// Who may take each action.
fn allowed(actor: Actor, action: NodeAction) -> bool {
    use NodeAction::*;
    match actor {
        Actor::User => !matches!(action, Complete | Lost | EndedSilently | MergeConflict),
        Actor::Master { .. } => matches!(
            action,
            Start | Answer | Pause | Resume | Accept | SendBack | Retry | Cancel
        ),
        Actor::Agent => matches!(action, Start | Ask | Complete | Fail),
        Actor::Engine => matches!(
            action,
            Start | Accept | MergeConflict | Fail | Lost | EndedSilently
        ),
    }
}

/// The status an action leads to. `ready` is whether every node it needs is done; `attempt`
/// is how many times it has been worked on again so far (before this action).
pub fn next(
    status: NodeStatus,
    action: NodeAction,
    actor: Actor,
    ready: bool,
    attempt: u32,
) -> Result<NodeStatus, NodeError> {
    use NodeAction::*;
    use NodeStatus::*;
    if !allowed(actor, action) {
        return Err(NodeError::NotAllowed { actor, action });
    }
    if let Actor::Master { held } = actor {
        if held {
            return Err(NodeError::Held);
        }
        // The master leaves a running or done node to the user, but for steering its agent.
        if matches!(status, Running | Done) && !matches!(action, Pause | Resume) {
            return Err(NodeError::WaitsForUser { status });
        }
    }
    let to = match (status, action) {
        (Open, Start) if !ready => return Err(NodeError::NotReady),
        (Open, Start) => Running,
        (Running, Ask) => Blocked,
        (Blocked, Answer) => Running,
        (Running, Pause | Resume) => Running,
        (Running, Complete) => NeedsReview,
        (NeedsReview, Accept) => Done,
        (NeedsReview, MergeConflict) => Blocked,
        (NeedsReview, SendBack) => Open,
        (Running, Fail) => Failed,
        // `attempt` is before this loss raises it: the LOST_LIMIT-th loss blocks the node.
        (Running, Lost) if attempt + 1 < LOST_LIMIT => Open,
        (Running, Lost) => Blocked,
        (Running, EndedSilently) => Blocked,
        (Failed | Blocked, Retry) => Open,
        (Open | Running | Blocked | NeedsReview | Failed, Cancel) => Removed,
        _ => return Err(NodeError::Illegal { status, action }),
    };
    Ok(to)
}

/// What an agent's exit does to its node. A node the agent already moved, by completing or
/// failing it, only records the exit. A running node whose agent exited 0 without a word is
/// blocked; any other exit, or a signal, fails it.
pub fn on_exit(status: NodeStatus, code: Option<i32>) -> Option<NodeAction> {
    match (status, code) {
        (NodeStatus::Running, Some(0)) => Some(NodeAction::EndedSilently),
        (NodeStatus::Running, _) => Some(NodeAction::Fail),
        _ => None,
    }
}

/// The nodes of `needs` that are not done, given the statuses of the goal's nodes. A node that
/// is not there any more, or was removed, holds nothing up.
pub fn waiting_on(needs: &[CardId], statuses: &BTreeMap<CardId, NodeStatus>) -> Vec<CardId> {
    needs
        .iter()
        .copied()
        .filter(|need| {
            statuses
                .get(need)
                .is_some_and(|s| !matches!(s, NodeStatus::Done | NodeStatus::Removed))
        })
        .collect()
}

/// Whether adding the edge "`from` needs `to`" would close a cycle, given `edges` as node →
/// the nodes it needs.
pub fn would_cycle(edges: &BTreeMap<CardId, Vec<CardId>>, from: CardId, to: CardId) -> bool {
    // A cycle if `from` is reached from `to` along what each node needs.
    let mut seen = BTreeSet::new();
    let mut stack = vec![to];
    while let Some(at) = stack.pop() {
        if at == from {
            return true;
        }
        if seen.insert(at) {
            stack.extend(edges.get(&at).into_iter().flatten().copied());
        }
    }
    false
}

/// A goal's status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// The master is planning: there are no nodes yet.
    Planning,
    /// The graph waits for the user's approval.
    Proposed,
    Running,
    /// A node is blocked or needs review.
    NeedsYou,
    /// The master called `complete_goal`.
    Done,
    /// A node failed and nothing runs.
    Failed,
}

impl GoalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            GoalStatus::Planning => "planning",
            GoalStatus::Proposed => "proposed",
            GoalStatus::Running => "running",
            GoalStatus::NeedsYou => "needs_you",
            GoalStatus::Done => "done",
            GoalStatus::Failed => "failed",
        }
    }
}

/// A goal's status from what is stored: whether the master called it complete, whether a
/// proposed graph waits for approval, and its nodes' statuses. Removed nodes count for nothing.
pub fn goal_status(completed: bool, proposed: bool, nodes: &[NodeStatus]) -> GoalStatus {
    let nodes: Vec<NodeStatus> = nodes
        .iter()
        .copied()
        .filter(|node| *node != NodeStatus::Removed)
        .collect();
    if completed {
        GoalStatus::Done
    } else if proposed {
        GoalStatus::Proposed
    } else if nodes.is_empty() {
        GoalStatus::Planning
    } else if nodes
        .iter()
        .any(|node| matches!(node, NodeStatus::Blocked | NodeStatus::NeedsReview))
    {
        GoalStatus::NeedsYou
    } else if nodes.contains(&NodeStatus::Failed) && !nodes.contains(&NodeStatus::Running) {
        GoalStatus::Failed
    } else {
        GoalStatus::Running
    }
}

/// The swarm's event kinds, in the event log beside the old ones.
pub mod events {
    /// The master decided something, with its reason.
    pub const DECISION: &str = "decision";
    /// A worker asked something; it goes to the master first.
    pub const QUESTION: &str = "question";
    /// A worker found work outside its node.
    pub const NEW_WORK: &str = "new_work";
    /// Two running nodes change the same files.
    pub const OVERLAP: &str = "overlap";
    /// Merging a node into the goal's branch conflicted.
    pub const CONFLICT: &str = "conflict";
    /// The user or the master said something to an agent, or an agent to them.
    pub const MESSAGE: &str = "message";
    /// The user acted on the goal or a node.
    pub const USER_ACTION: &str = "user_action";
    pub const ALL: [&str; 7] = [
        DECISION,
        QUESTION,
        NEW_WORK,
        OVERLAP,
        CONFLICT,
        MESSAGE,
        USER_ACTION,
    ];
}

/// What an agent is doing, beside its node's status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveState {
    Starting,
    Working,
    Thinking,
    WaitingForPermission,
    /// It asked something and waits for the answer.
    Asked,
    Paused,
    /// Nothing for [`QUIET_MS`] or more, or its tool says it stopped.
    Quiet,
    Exited,
}

impl LiveState {
    pub fn as_str(self) -> &'static str {
        match self {
            LiveState::Starting => "starting",
            LiveState::Working => "working",
            LiveState::Thinking => "thinking",
            LiveState::WaitingForPermission => "waiting_for_permission",
            LiveState::Asked => "asked",
            LiveState::Paused => "paused",
            LiveState::Quiet => "quiet",
            LiveState::Exited => "exited",
        }
    }
}

/// An agent is quiet after this long with no sign of it.
pub const QUIET_MS: u64 = 120_000;
/// A sign of it this recent is the agent working; older, and not yet quiet, thinking.
pub const WORKING_MS: u64 = 5_000;

/// The last hook event an agent's tool sent, as far as its live state goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hook {
    /// A tool ran, or is about to.
    ToolUse,
    /// It waits for the user to allow something.
    Permission,
    /// It stopped and waits for the user's next word.
    Stop,
}

impl Hook {
    pub fn as_str(self) -> &'static str {
        match self {
            Hook::ToolUse => "tool_use",
            Hook::Permission => "permission",
            Hook::Stop => "stop",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [Hook::ToolUse, Hook::Permission, Hook::Stop]
            .into_iter()
            .find(|hook| hook.as_str() == name)
    }

    /// What a Claude Code or Codex hook event says of the agent, if anything: a notification
    /// counts only when it asks for a permission.
    pub fn of_event(event: &str, message: &str) -> Option<Self> {
        match event {
            "PreToolUse" | "PostToolUse" | "UserPromptSubmit" => Some(Hook::ToolUse),
            "PermissionRequest" => Some(Hook::Permission),
            "Notification" if message.contains("permission") => Some(Hook::Permission),
            "Stop" => Some(Hook::Stop),
            _ => None,
        }
    }
}

/// What is known of a run, for its live state. Times are in ms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub exited: bool,
    pub paused: bool,
    /// Its node is blocked on a question it asked.
    pub asked: bool,
    /// When it last called `report_status`.
    pub reported_ms: Option<u64>,
    /// Its tool's last hook event, and when.
    pub hook: Option<(Hook, u64)>,
    /// When it last printed anything.
    pub output_ms: Option<u64>,
}

/// An agent's live state, from its own report, its tool's last hook event and its output. A
/// permission prompt or a stop counts while nothing newer came after it; otherwise the newest
/// sign of any kind says how long it has been.
pub fn live_state(seen: &Seen, now: u64) -> LiveState {
    if seen.exited {
        return LiveState::Exited;
    }
    if seen.paused {
        return LiveState::Paused;
    }
    if seen.asked {
        return LiveState::Asked;
    }
    let output = seen.output_ms.unwrap_or(0);
    let report = seen.reported_ms.unwrap_or(0);
    let hook_at = seen.hook.map_or(0, |(_, at)| at);
    match seen.hook {
        Some((Hook::Permission, at)) if at >= report && at >= output => {
            return LiveState::WaitingForPermission;
        }
        // A stop holds until it reports or its tool sends a newer hook: Claude Code repaints
        // its screen while it waits, so output after a stop is not work.
        Some((Hook::Stop, at)) if at >= report => return LiveState::Quiet,
        _ => {}
    }
    let last = output.max(report).max(hook_at);
    if last == 0 {
        LiveState::Starting
    } else if now.saturating_sub(last) >= QUIET_MS {
        LiveState::Quiet
    } else if now.saturating_sub(last) <= WORKING_MS {
        LiveState::Working
    } else {
        LiveState::Thinking
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NodeAction::*;
    use NodeStatus::*;

    const USER: Actor = Actor::User;
    const MASTER: Actor = Actor::Master { held: false };
    const AGENT: Actor = Actor::Agent;
    const ENGINE: Actor = Actor::Engine;

    #[test]
    fn every_row_of_the_plans_table() {
        // (from, action, by, ready, attempt, to)
        let rows: &[(NodeStatus, NodeAction, Actor, bool, u32, NodeStatus)] = &[
            (Open, Start, ENGINE, true, 0, Running),
            (Open, Start, MASTER, true, 0, Running),
            (Open, Start, AGENT, true, 0, Running),
            (Running, Ask, AGENT, true, 0, Blocked),
            (Blocked, Answer, MASTER, true, 0, Running),
            (Blocked, Answer, USER, true, 0, Running),
            (Running, Pause, USER, true, 0, Running),
            (Running, Pause, MASTER, true, 0, Running),
            (Running, Resume, MASTER, true, 0, Running),
            (Running, Complete, AGENT, true, 0, NeedsReview),
            (NeedsReview, Accept, USER, true, 0, Done),
            (NeedsReview, Accept, MASTER, true, 0, Done),
            (NeedsReview, Accept, ENGINE, true, 0, Done),
            (NeedsReview, MergeConflict, ENGINE, true, 0, Blocked),
            (NeedsReview, SendBack, USER, true, 0, Open),
            (NeedsReview, SendBack, MASTER, true, 0, Open),
            (Running, Fail, AGENT, true, 0, Failed),
            (Running, Fail, ENGINE, true, 0, Failed),
            (Running, Fail, USER, true, 0, Failed),
            (Running, Lost, ENGINE, true, 0, Open),
            (Running, Lost, ENGINE, true, LOST_LIMIT - 2, Open),
            (Running, Lost, ENGINE, true, LOST_LIMIT - 1, Blocked),
            (Running, EndedSilently, ENGINE, true, 0, Blocked),
            (Failed, Retry, USER, true, 0, Open),
            (Blocked, Retry, MASTER, true, 0, Open),
            (Open, Cancel, MASTER, true, 0, Removed),
            (Running, Cancel, USER, true, 0, Removed),
            (NeedsReview, Cancel, USER, true, 0, Removed),
            (Failed, Cancel, MASTER, true, 0, Removed),
        ];
        for &(from, action, by, ready, attempt, to) in rows {
            assert_eq!(
                next(from, action, by, ready, attempt),
                Ok(to),
                "{from:?} {action:?} by {by:?} at attempt {attempt}"
            );
        }
    }

    #[test]
    fn what_is_refused_and_why() {
        let illegal = |status, action| NodeError::Illegal { status, action };
        let not = |actor, action| NodeError::NotAllowed { actor, action };
        let rows: Vec<(NodeStatus, NodeAction, Actor, bool, NodeError)> = vec![
            (Open, Start, ENGINE, false, NodeError::NotReady),
            (Running, Start, ENGINE, true, illegal(Running, Start)),
            (Done, Cancel, USER, true, illegal(Done, Cancel)),
            (Done, Retry, USER, true, illegal(Done, Retry)),
            (Removed, Retry, USER, true, illegal(Removed, Retry)),
            (Removed, Start, ENGINE, true, illegal(Removed, Start)),
            (Running, Complete, USER, true, not(USER, Complete)),
            (NeedsReview, Accept, AGENT, true, not(AGENT, Accept)),
            (Running, Fail, MASTER, true, not(MASTER, Fail)),
            (Running, Lost, USER, true, not(USER, Lost)),
            (
                Blocked,
                Answer,
                Actor::Master { held: true },
                true,
                NodeError::Held,
            ),
            (
                Running,
                Cancel,
                MASTER,
                true,
                NodeError::WaitsForUser { status: Running },
            ),
            (
                Done,
                Retry,
                MASTER,
                true,
                NodeError::WaitsForUser { status: Done },
            ),
        ];
        for (from, action, by, ready, error) in rows {
            assert_eq!(
                next(from, action, by, ready, 0),
                Err(error),
                "{from:?} {action:?} by {by:?}"
            );
        }
    }

    #[test]
    fn a_node_status_and_its_old_card_status_agree() {
        for node in NodeStatus::ALL {
            let back = NodeStatus::of_card(card_status_for(node, true));
            // Needs review is the old completed, which the migration took for done; removed
            // is the old failed.
            let want = match node {
                NeedsReview => Done,
                Removed => Failed,
                node => node,
            };
            assert_eq!(back, want, "{node:?}");
            assert_eq!(NodeStatus::parse(node.as_str()), Some(node));
        }
        assert_eq!(card_status_for(Open, false), Status::Queued);
    }

    #[test]
    fn an_exit_moves_only_a_node_still_running() {
        let rows = [
            (Running, Some(0), Some(EndedSilently)),
            (Running, Some(2), Some(Fail)),
            (Running, None, Some(Fail)),
            (NeedsReview, Some(0), None),
            (Failed, Some(1), None),
            (Blocked, Some(0), None),
        ];
        for (status, code, want) in rows {
            assert_eq!(on_exit(status, code), want, "{status:?} {code:?}");
            if let Some(action) = want {
                assert!(next(status, action, ENGINE, true, 0).is_ok());
            }
        }
    }

    #[test]
    fn pending_and_ready_come_from_the_edges() {
        let statuses = BTreeMap::from([
            (CardId(1), Done),
            (CardId(2), NeedsReview),
            (CardId(3), Removed),
        ]);
        assert!(waiting_on(&[CardId(1), CardId(9), CardId(3)], &statuses).is_empty());
        assert_eq!(waiting_on(&[CardId(2)], &statuses), [CardId(2)]);
        assert_eq!(Shown::of(Open, false), Shown::Pending);
        assert_eq!(Shown::of(Open, true), Shown::Ready);
    }

    #[test]
    fn an_edge_that_closes_a_cycle_is_found() {
        // 3 needs 2, 2 needs 1.
        let edges = BTreeMap::from([(CardId(3), vec![CardId(2)]), (CardId(2), vec![CardId(1)])]);
        assert!(would_cycle(&edges, CardId(1), CardId(3)), "1 needs 3");
        assert!(would_cycle(&edges, CardId(1), CardId(1)), "itself");
        assert!(!would_cycle(&edges, CardId(3), CardId(1)), "3 needs 1 too");
        assert!(!would_cycle(&edges, CardId(4), CardId(3)));
    }

    #[test]
    fn a_goals_status_comes_from_its_master_and_nodes() {
        let rows: &[(bool, bool, &[NodeStatus], GoalStatus)] = &[
            (true, false, &[Blocked], GoalStatus::Done),
            (false, true, &[Open], GoalStatus::Proposed),
            (false, false, &[], GoalStatus::Planning),
            (false, false, &[Running, Open], GoalStatus::Running),
            (false, false, &[Running, NeedsReview], GoalStatus::NeedsYou),
            (false, false, &[Done, Blocked], GoalStatus::NeedsYou),
            (false, false, &[Failed, Done], GoalStatus::Failed),
            (false, false, &[Failed, Running], GoalStatus::Running),
            // The master replaced two nodes; the rest wait for a running one.
            (false, false, &[Removed, Open, Removed], GoalStatus::Running),
            (false, false, &[Removed, Done], GoalStatus::Running),
        ];
        for (completed, proposed, nodes, want) in rows {
            assert_eq!(
                goal_status(*completed, *proposed, nodes),
                *want,
                "{nodes:?}"
            );
        }
    }

    #[test]
    fn an_agents_live_state_comes_from_report_hook_and_output() {
        let now = 1_000_000;
        let seen = Seen::default();
        let rows: &[(&str, Seen, LiveState)] = &[
            ("nothing yet", seen, LiveState::Starting),
            (
                "exited wins",
                Seen {
                    exited: true,
                    paused: true,
                    ..seen
                },
                LiveState::Exited,
            ),
            (
                "paused",
                Seen {
                    paused: true,
                    output_ms: Some(now),
                    ..seen
                },
                LiveState::Paused,
            ),
            (
                "asked",
                Seen {
                    asked: true,
                    ..seen
                },
                LiveState::Asked,
            ),
            (
                "printing",
                Seen {
                    output_ms: Some(now - 1_000),
                    ..seen
                },
                LiveState::Working,
            ),
            (
                "a while since",
                Seen {
                    output_ms: Some(now - 30_000),
                    ..seen
                },
                LiveState::Thinking,
            ),
            (
                "quiet",
                Seen {
                    output_ms: Some(now - QUIET_MS),
                    ..seen
                },
                LiveState::Quiet,
            ),
            (
                "a fresh report keeps it working",
                Seen {
                    output_ms: Some(now - QUIET_MS - 1),
                    reported_ms: Some(now - 10),
                    ..seen
                },
                LiveState::Working,
            ),
            (
                "waiting for permission",
                Seen {
                    output_ms: Some(now - 2_000),
                    hook: Some((Hook::Permission, now - 1_000)),
                    ..seen
                },
                LiveState::WaitingForPermission,
            ),
            (
                "output after the prompt: it was allowed",
                Seen {
                    output_ms: Some(now - 500),
                    hook: Some((Hook::Permission, now - 1_000)),
                    ..seen
                },
                LiveState::Working,
            ),
            (
                "its tool stopped",
                Seen {
                    hook: Some((Hook::Stop, now - 1_000)),
                    output_ms: Some(now - 1_500),
                    ..seen
                },
                LiveState::Quiet,
            ),
            (
                "its screen repaints after it stopped",
                Seen {
                    hook: Some((Hook::Stop, now - 60_000)),
                    output_ms: Some(now - 500),
                    ..seen
                },
                LiveState::Quiet,
            ),
            (
                "it reported after it stopped",
                Seen {
                    hook: Some((Hook::Stop, now - 60_000)),
                    reported_ms: Some(now - 500),
                    ..seen
                },
                LiveState::Working,
            ),
        ];
        for (name, seen, want) in rows {
            assert_eq!(live_state(seen, now), *want, "{name}");
        }
    }
}
