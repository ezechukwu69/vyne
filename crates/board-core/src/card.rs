//! The card lifecycle as a pure state machine, and claims (docs/board/CLAUDE.md, "Card
//! lifecycle"):
//!
//! ```text
//! Queued -> Assigned -> Claimed <-> NeedsYou -> Completed
//!                          \-> Failed (retryable, back to Queued)
//! Assigned -> WaitingForAgent   (no live session matches the assignment)
//! Queued -> NeedsYou            (the orchestrator is unsure: the user picks)
//! ```
//!
//! No IO and no clock: every function is given the time.

use serde::{Deserialize, Serialize};

use crate::node::{self, Actor, NodeAction, NodeError, NodeKind, NodeStatus};
use crate::{CardId, ProjectId, SessionId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Plan,
    Build,
    Test,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Plan => "plan",
            Stage::Build => "build",
            Stage::Test => "test",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Stage::Plan, Stage::Build, Stage::Test]
            .into_iter()
            .find(|stage| stage.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Not ready yet: no rule, orchestrator or agent sees it until the user promotes it.
    Draft,
    Queued,
    Assigned,
    WaitingForAgent,
    /// Held by a session; the board's "Ongoing".
    Claimed,
    NeedsYou,
    Completed,
    Failed,
}

impl Status {
    pub const ALL: [Status; 8] = [
        Status::Draft,
        Status::Queued,
        Status::Assigned,
        Status::WaitingForAgent,
        Status::Claimed,
        Status::NeedsYou,
        Status::Completed,
        Status::Failed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Queued => "queued",
            Status::Assigned => "assigned",
            Status::WaitingForAgent => "waiting_for_agent",
            Status::Claimed => "claimed",
            Status::NeedsYou => "needs_you",
            Status::Completed => "completed",
            Status::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Status::ALL
            .into_iter()
            .find(|status| status.as_str() == text)
    }
}

/// What can happen to a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Assign,
    /// No live session matches the assignment.
    NoAgent,
    AgentAppeared,
    /// The orchestrator cannot choose: the user picks.
    Escalate,
    /// The user picked an agent.
    Pick,
    Claim,
    Release,
    /// The holder stopped sending heartbeats.
    LeaseExpired,
    /// The holder asks the user something.
    Ask,
    Answer,
    Complete,
    Fail,
    Retry,
    /// The user stops the card: it fails, and may be retried.
    Cancel,
    /// The user puts an unheld card back among the drafts.
    Shelve,
    /// The user says a draft is ready: it joins the queue.
    Promote,
    /// The user moves the card to another stage: it is queued again, for the rules to route.
    Restage,
}

impl Action {
    pub const ALL: [Action; 17] = [
        Action::Assign,
        Action::NoAgent,
        Action::AgentAppeared,
        Action::Escalate,
        Action::Pick,
        Action::Claim,
        Action::Release,
        Action::LeaseExpired,
        Action::Ask,
        Action::Answer,
        Action::Complete,
        Action::Fail,
        Action::Retry,
        Action::Cancel,
        Action::Shelve,
        Action::Promote,
        Action::Restage,
    ];
}

/// The status an action leads to, or nothing if the lifecycle does not allow it.
pub fn next(status: Status, action: Action) -> Option<Status> {
    use Action::*;
    use Status::*;
    Some(match (status, action) {
        (Queued, Assign) => Assigned,
        (Queued, Escalate) => NeedsYou,
        (Assigned, NoAgent) => WaitingForAgent,
        (Assigned, Claim) => Claimed,
        (WaitingForAgent, AgentAppeared) => Assigned,
        (NeedsYou, Pick | LeaseExpired) => Assigned,
        (NeedsYou, Answer) => Claimed,
        (Claimed, Release | LeaseExpired) => Assigned,
        (Claimed, Ask) => NeedsYou,
        (Claimed, Complete) => Completed,
        (Claimed, Fail) => Failed,
        (Failed, Retry) => Queued,
        (Queued | Assigned | WaitingForAgent | Claimed | NeedsYou, Cancel) => Failed,
        (Queued | Assigned | WaitingForAgent | Failed, Shelve) => Draft,
        (Draft, Promote) => Queued,
        (Draft, Restage) => Draft,
        (Queued | Assigned | WaitingForAgent | Failed, Restage) => Queued,
        _ => return None,
    })
}

/// A session's lease on a card, kept alive by heartbeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub session: SessionId,
    pub until_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CardError {
    #[error("a {status:?} card cannot take {action:?}")]
    Illegal { status: Status, action: Action },
    #[error("the card is assigned to {assignee:?}, not to {agent:?}")]
    NotYours {
        assignee: Option<String>,
        agent: String,
    },
    #[error("the card is held by another session")]
    Held,
    #[error("the session does not hold the card")]
    NotHolder,
}

/// A card of the board. Its stage and status change only through the methods here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: CardId,
    pub project: ProjectId,
    pub stage: Stage,
    pub status: Status,
    pub title: String,
    pub detail: String,
    /// The kind of agent it is assigned to.
    pub assignee: Option<String>,
    pub claim: Option<Claim>,
    /// The files its holder said it works on.
    pub files: Vec<String>,
    /// How many times it has failed and been retried.
    pub attempt: u32,
    /// The slug of the deliverable it belongs to, whose worktree it works in.
    pub deliverable: Option<String>,
    pub created_ms: u64,
    pub updated_ms: u64,
    /// The cards it needs completed before an agent may take it.
    #[serde(default)]
    pub needs: Vec<CardId>,
    /// The machine its agent runs on, as the Board's Agents run on setting takes one; empty
    /// or none follows its deliverable, then that setting. `local` means this machine.
    #[serde(default)]
    pub host: Option<String>,
    /// Its status as a node of a goal's graph (M52), kept in step with `status`.
    #[serde(default = "open")]
    pub node: NodeStatus,
    #[serde(default = "work")]
    pub kind: NodeKind,
    /// The note it was last sent back with.
    #[serde(default)]
    pub review: Option<String>,
    /// What it passes down its edges once done.
    #[serde(default)]
    pub handoff: Option<String>,
}

fn open() -> NodeStatus {
    NodeStatus::Open
}

fn work() -> NodeKind {
    NodeKind::Work
}

impl Card {
    pub fn new(
        id: CardId,
        project: ProjectId,
        stage: Stage,
        title: &str,
        detail: &str,
        now: u64,
    ) -> Self {
        Self {
            id,
            project,
            stage,
            status: Status::Queued,
            title: title.to_owned(),
            detail: detail.to_owned(),
            assignee: None,
            claim: None,
            files: Vec::new(),
            attempt: 0,
            deliverable: None,
            created_ms: now,
            updated_ms: now,
            needs: Vec::new(),
            host: None,
            node: NodeStatus::Open,
            kind: NodeKind::Work,
            review: None,
            handoff: None,
        }
    }

    fn go(&mut self, action: Action, now: u64) -> Result<(), CardError> {
        let status = next(self.status, action).ok_or(CardError::Illegal {
            status: self.status,
            action,
        })?;
        self.status = status;
        // The node status follows: completing leaves the work for review, as nodes do.
        self.node = match action {
            Action::Complete => NodeStatus::NeedsReview,
            _ => NodeStatus::of_card(status),
        };
        self.updated_ms = now;
        Ok(())
    }

    /// Moves the card as a node of a goal (M52), by `actor`; `ready` is whether every node it
    /// needs is done. The old status follows. A node whose agent is gone loses its claim, and
    /// one to be worked on again counts an attempt.
    pub fn node_go(
        &mut self,
        action: NodeAction,
        actor: Actor,
        ready: bool,
        now: u64,
    ) -> Result<(), NodeError> {
        let to = node::next(self.node, action, actor, ready, self.attempt)?;
        if action.raises_attempt() {
            self.attempt += 1;
        }
        // Only a running node, or one whose agent asked something, still has its agent.
        if to != NodeStatus::Running && action != NodeAction::Ask {
            self.claim = None;
        }
        self.node = to;
        self.status = node::card_status_for(to, self.assignee.is_some());
        self.updated_ms = now;
        Ok(())
    }

    fn held_by(&self, session: SessionId) -> Result<(), CardError> {
        match self.claim {
            Some(claim) if claim.session == session => Ok(()),
            _ => Err(CardError::NotHolder),
        }
    }

    pub fn assign(&mut self, agent: &str, now: u64) -> Result<(), CardError> {
        self.go(Action::Assign, now)?;
        self.assignee = Some(agent.to_owned());
        Ok(())
    }

    pub fn no_agent(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::NoAgent, now)
    }

    pub fn agent_appeared(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::AgentAppeared, now)
    }

    pub fn escalate(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::Escalate, now)
    }

    /// The user picks an agent for a card that was waiting for them, with no holder.
    pub fn pick(&mut self, agent: &str, now: u64) -> Result<(), CardError> {
        if self.claim.is_some() {
            return Err(CardError::Illegal {
                status: self.status,
                action: Action::Pick,
            });
        }
        self.go(Action::Pick, now)?;
        self.assignee = Some(agent.to_owned());
        Ok(())
    }

    /// A session of `agent` takes the card for `lease_ms`, saying which `files` it works on.
    pub fn claim(
        &mut self,
        session: SessionId,
        agent: &str,
        files: Vec<String>,
        now: u64,
        lease_ms: u64,
    ) -> Result<(), CardError> {
        if self.assignee.as_deref() != Some(agent) {
            return Err(CardError::NotYours {
                assignee: self.assignee.clone(),
                agent: agent.to_owned(),
            });
        }
        if self.claim.is_some() {
            return Err(CardError::Held);
        }
        self.go(Action::Claim, now)?;
        self.claim = Some(Claim {
            session,
            until_ms: now.saturating_add(lease_ms),
        });
        self.files = files;
        Ok(())
    }

    /// A heartbeat of the holder extends the lease.
    pub fn heartbeat(
        &mut self,
        session: SessionId,
        now: u64,
        lease_ms: u64,
    ) -> Result<(), CardError> {
        self.held_by(session)?;
        if let Some(claim) = &mut self.claim {
            claim.until_ms = now.saturating_add(lease_ms);
        }
        Ok(())
    }

    fn drop_claim(&mut self) {
        self.claim = None;
        self.files.clear();
    }

    pub fn release(&mut self, session: SessionId, now: u64) -> Result<(), CardError> {
        self.held_by(session)?;
        self.go(Action::Release, now)?;
        self.drop_claim();
        Ok(())
    }

    /// Takes the card back if its lease ran out. Returns whether it did.
    pub fn expire(&mut self, now: u64) -> bool {
        let lapsed = self.claim.is_some_and(|claim| claim.until_ms < now);
        if lapsed && self.go(Action::LeaseExpired, now).is_ok() {
            self.drop_claim();
            return true;
        }
        false
    }

    pub fn ask(&mut self, session: SessionId, now: u64) -> Result<(), CardError> {
        self.held_by(session)?;
        self.go(Action::Ask, now)
    }

    /// The user answers: the holder carries on.
    pub fn answer(&mut self, now: u64) -> Result<(), CardError> {
        if self.claim.is_none() {
            return Err(CardError::Illegal {
                status: self.status,
                action: Action::Answer,
            });
        }
        self.go(Action::Answer, now)
    }

    pub fn complete(&mut self, session: SessionId, now: u64) -> Result<(), CardError> {
        self.held_by(session)?;
        self.go(Action::Complete, now)?;
        self.drop_claim();
        Ok(())
    }

    pub fn fail(&mut self, session: SessionId, now: u64) -> Result<(), CardError> {
        self.held_by(session)?;
        self.go(Action::Fail, now)?;
        self.drop_claim();
        Ok(())
    }

    /// The user stops the card, whoever holds it.
    pub fn cancel(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::Cancel, now)?;
        self.drop_claim();
        Ok(())
    }

    /// Back among the drafts: it loses its agent, and nothing picks it up until promoted.
    pub fn shelve(&mut self, now: u64) -> Result<(), CardError> {
        self.unheld(Action::Shelve)?;
        self.go(Action::Shelve, now)?;
        self.assignee = None;
        Ok(())
    }

    /// A draft is ready: it joins the queue, and goes straight to the agent chosen for it,
    /// if one was.
    pub fn promote(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::Promote, now)?;
        if self.assignee.is_some() {
            self.go(Action::Assign, now)?;
        }
        Ok(())
    }

    /// Names the agent a draft goes to once it is promoted. It stays a draft: nothing is
    /// offered or started until then.
    pub fn choose(&mut self, agent: &str, now: u64) -> Result<(), CardError> {
        if self.status != Status::Draft {
            return Err(CardError::Illegal {
                status: self.status,
                action: Action::Assign,
            });
        }
        self.assignee = Some(agent.to_owned());
        self.updated_ms = now;
        Ok(())
    }

    /// Moves the card to `stage`. A draft stays a draft; any other card is queued again
    /// with no agent, as the rules that chose its agent match on the stage.
    pub fn restage(&mut self, stage: Stage, now: u64) -> Result<(), CardError> {
        if stage == self.stage {
            return Ok(());
        }
        self.unheld(Action::Restage)?;
        self.go(Action::Restage, now)?;
        if self.status == Status::Queued {
            self.assignee = None;
        }
        self.stage = stage;
        Ok(())
    }

    fn unheld(&self, action: Action) -> Result<(), CardError> {
        match self.claim {
            Some(_) => Err(CardError::Illegal {
                status: self.status,
                action,
            }),
            None => Ok(()),
        }
    }

    pub fn retry(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::Retry, now)?;
        self.attempt += 1;
        self.assignee = None;
        Ok(())
    }
}

/// The cards `card` needs that are not completed yet, of `all`. A card that is not there
/// any more holds nothing up.
pub fn waiting_on(card: &Card, all: &[Card]) -> Vec<CardId> {
    card.needs
        .iter()
        .copied()
        .filter(|need| {
            all.iter()
                .any(|other| other.id == *need && other.status != Status::Completed)
        })
        .collect()
}

/// Whether an agent may be given `card` now, of `all` its project's cards: nothing it needs
/// is left to do, it names no file a held card of its project names, and it is not a node of
/// a goal that has a plan node, which the goal's master hands out.
pub fn takeable(card: &Card, all: &[Card]) -> bool {
    // A node of a goal with a plan node is its master's to hand out (M53), not anyone's.
    let mastered = card.deliverable.as_ref().is_some_and(|goal| {
        all.iter().any(|other| {
            other.kind == crate::node::NodeKind::Plan && other.deliverable.as_ref() == Some(goal)
        })
    });
    !mastered
        && waiting_on(card, all).is_empty()
        && !all.iter().any(|other| {
            other.id != card.id
                && other.claim.is_some()
                && other.project == card.project
                && !overlapping(&card.files, &other.files).is_empty()
        })
}

/// The files of `files` that `others` also names: equal paths, or one inside a directory
/// the other names.
pub fn overlapping(files: &[String], others: &[String]) -> Vec<String> {
    let inside = |path: &str, directory: &str| {
        path.strip_prefix(directory.trim_end_matches('/'))
            .is_some_and(|rest| rest.starts_with('/'))
    };
    files
        .iter()
        .filter(|file| {
            others
                .iter()
                .any(|other| file == &other || inside(file, other) || inside(other, file))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use Status::*;

    #[test]
    fn the_lifecycle_allows_exactly_these_moves() {
        let allowed: &[(Status, Action, Status)] = &[
            (Queued, Assign, Assigned),
            (Queued, Escalate, NeedsYou),
            (Assigned, NoAgent, WaitingForAgent),
            (Assigned, Claim, Claimed),
            (WaitingForAgent, AgentAppeared, Assigned),
            (NeedsYou, Pick, Assigned),
            (NeedsYou, LeaseExpired, Assigned),
            (NeedsYou, Answer, Claimed),
            (Claimed, Release, Assigned),
            (Claimed, LeaseExpired, Assigned),
            (Claimed, Ask, NeedsYou),
            (Claimed, Complete, Completed),
            (Claimed, Fail, Failed),
            (Failed, Retry, Queued),
            (Queued, Cancel, Failed),
            (Assigned, Cancel, Failed),
            (WaitingForAgent, Cancel, Failed),
            (Claimed, Cancel, Failed),
            (Queued, Shelve, Draft),
            (Assigned, Shelve, Draft),
            (WaitingForAgent, Shelve, Draft),
            (Failed, Shelve, Draft),
            (Draft, Promote, Queued),
            (Draft, Restage, Draft),
            (Queued, Restage, Queued),
            (Assigned, Restage, Queued),
            (WaitingForAgent, Restage, Queued),
            (Failed, Restage, Queued),
            (NeedsYou, Cancel, Failed),
        ];
        for status in Status::ALL {
            for action in Action::ALL {
                let expected = allowed
                    .iter()
                    .find(|(from, how, _)| *from == status && *how == action)
                    .map(|(_, _, to)| *to);
                assert_eq!(next(status, action), expected, "{status:?} {action:?}");
            }
        }
    }

    #[test]
    fn a_completed_card_is_final() {
        assert!(Action::ALL.iter().all(|&a| next(Completed, a).is_none()));
    }

    fn card() -> Card {
        Card::new(CardId(1), ProjectId("p".into()), Stage::Build, "t", "d", 0)
    }

    fn assigned() -> Card {
        let mut card = card();
        card.assign("claude", 1).unwrap();
        card
    }

    const ME: SessionId = SessionId(7);
    const LEASE: u64 = 1000;

    #[test]
    fn the_agents_tools_move_the_node_status_too() {
        use crate::node::NodeStatus as N;
        let mut card = assigned();
        assert_eq!(card.node, N::Open);
        type Step = fn(&mut Card) -> Result<(), CardError>;
        let steps: Vec<(&str, Step, N)> = vec![
            (
                "claim",
                |c| c.claim(ME, "claude", vec![], 2, LEASE),
                N::Running,
            ),
            ("ask", |c| c.ask(ME, 3), N::Blocked),
            ("answer", |c| c.answer(4), N::Running),
            ("complete", |c| c.complete(ME, 5), N::NeedsReview),
        ];
        for (name, step, want) in steps {
            step(&mut card).unwrap();
            assert_eq!(card.node, want, "after {name}");
        }
        let mut failed = assigned();
        failed.claim(ME, "claude", vec![], 2, LEASE).unwrap();
        failed.fail(ME, 3).unwrap();
        assert_eq!(failed.node, N::Failed);
        failed.retry(4).unwrap();
        assert_eq!(failed.node, N::Open);
    }

    #[test]
    fn a_node_action_moves_the_old_status_and_lost_runs_count() {
        use crate::node::{Actor, NodeAction, NodeStatus as N};
        let mut card = assigned();
        for attempt in 0..crate::node::LOST_LIMIT {
            card.claim(ME, "claude", vec![], 2, LEASE).unwrap();
            assert_eq!(card.attempt, attempt);
            card.node_go(NodeAction::Lost, Actor::Engine, true, 3)
                .unwrap();
            assert_eq!(card.claim, None);
            if attempt + 1 < crate::node::LOST_LIMIT {
                assert_eq!((card.node, card.status), (N::Open, Status::Assigned));
            }
        }
        assert_eq!((card.node, card.status), (N::Blocked, Status::NeedsYou));
        assert_eq!(card.attempt, crate::node::LOST_LIMIT);
    }

    #[test]
    fn only_the_assigned_kind_of_agent_may_claim() {
        let mut card = assigned();
        let wrong = card.claim(ME, "codex", vec![], 2, LEASE).unwrap_err();
        assert!(matches!(wrong, CardError::NotYours { .. }));
        assert_eq!(card.status, Assigned);
        card.claim(ME, "claude", vec!["a.rs".into()], 2, LEASE)
            .unwrap();
        assert_eq!(card.status, Claimed);
        assert_eq!(
            card.claim,
            Some(super::Claim {
                session: ME,
                until_ms: 1002
            })
        );
    }

    #[test]
    fn a_held_card_is_not_claimed_again() {
        let mut card = assigned();
        card.claim(ME, "claude", vec![], 2, LEASE).unwrap();
        assert!(
            card.claim(SessionId(8), "claude", vec![], 3, LEASE)
                .is_err()
        );
    }

    #[test]
    fn only_the_holder_acts_on_a_claimed_card() {
        type Act = fn(&mut Card, SessionId) -> Result<(), CardError>;
        let acts: [Act; 5] = [
            |c, s| c.release(s, 5),
            |c, s| c.ask(s, 5),
            |c, s| c.complete(s, 5),
            |c, s| c.fail(s, 5),
            |c, s| c.heartbeat(s, 5, LEASE),
        ];
        for act in acts {
            let mut card = assigned();
            card.claim(ME, "claude", vec![], 2, LEASE).unwrap();
            assert_eq!(act(&mut card, SessionId(9)), Err(CardError::NotHolder));
            assert_eq!(card.status, Claimed);
        }
    }

    #[test]
    fn a_heartbeat_extends_the_lease_and_silence_ends_it() {
        let mut card = assigned();
        card.claim(ME, "claude", vec!["a".into()], 0, LEASE)
            .unwrap();
        card.heartbeat(ME, 900, LEASE).unwrap();
        assert!(!card.expire(1500), "the heartbeat extended it to 1900");
        assert!(card.expire(1901));
        assert_eq!(
            (card.status, card.claim, card.files.len()),
            (Assigned, None, 0)
        );
        assert!(!card.expire(5000), "nothing is left to expire");
    }

    #[test]
    fn asking_and_answering_keeps_the_holder() {
        let mut card = assigned();
        card.claim(ME, "claude", vec![], 0, LEASE).unwrap();
        card.ask(ME, 1).unwrap();
        assert_eq!(card.status, NeedsYou);
        card.answer(2).unwrap();
        assert_eq!(
            (card.status, card.claim.map(|c| c.session)),
            (Claimed, Some(ME))
        );
    }

    #[test]
    fn a_question_to_a_dead_holder_goes_back_to_the_pool_of_work() {
        let mut card = assigned();
        card.claim(ME, "claude", vec![], 0, LEASE).unwrap();
        card.ask(ME, 1).unwrap();
        assert!(card.expire(LEASE + 1));
        assert_eq!(card.status, Assigned);
    }

    #[test]
    fn the_user_picks_for_a_card_the_orchestrator_could_not_place() {
        let mut card = card();
        card.escalate(1).unwrap();
        assert!(card.answer(2).is_err(), "no holder to carry on");
        card.pick("codex", 2).unwrap();
        assert_eq!(
            (card.status, card.assignee.as_deref()),
            (Assigned, Some("codex"))
        );
    }

    #[test]
    fn a_failed_card_retries_from_the_queue() {
        let mut card = assigned();
        card.claim(ME, "claude", vec![], 0, LEASE).unwrap();
        card.fail(ME, 1).unwrap();
        assert_eq!(card.claim, None);
        card.retry(2).unwrap();
        assert_eq!(
            (card.status, card.attempt, card.assignee),
            (Queued, 1, None)
        );
    }

    #[test]
    fn overlap_means_the_same_file_or_one_inside_a_directory() {
        let a = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        for (mine, theirs, expected) in [
            (&["src/a.rs"][..], &["src/a.rs"][..], &["src/a.rs"][..]),
            (&["src/a.rs"], &["src"], &["src/a.rs"]),
            (&["src/"], &["src/a.rs"], &["src/"]),
            (&["src/a.rs"], &["src/ab.rs"], &[]),
            (&["srcs/a.rs"], &["src"], &[]),
            (&[], &["x"], &[]),
        ] {
            assert_eq!(
                overlapping(&a(mine), &a(theirs)),
                a(expected),
                "{mine:?} {theirs:?}"
            );
        }
    }

    #[test]
    fn drafts_and_stage_moves_leave_held_cards_alone() {
        let mut card = Card::new(CardId(1), ProjectId("/p".into()), Stage::Plan, "t", "", 0);
        card.assign("claude", 1).unwrap();
        card.restage(Stage::Build, 2).unwrap();
        assert_eq!(
            (card.stage, card.status, card.assignee.as_deref()),
            (Stage::Build, Queued, None)
        );
        card.assign("claude", 3).unwrap();
        card.shelve(4).unwrap();
        assert_eq!((card.status, card.assignee.as_deref()), (Draft, None));
        card.restage(Stage::Test, 5).unwrap();
        assert_eq!((card.stage, card.status), (Stage::Test, Draft));
        card.promote(6).unwrap();
        card.assign("claude", 7).unwrap();
        card.claim(SessionId(1), "claude", vec![], 8, 10).unwrap();
        assert!(card.shelve(9).is_err());
        assert!(card.restage(Stage::Plan, 9).is_err());
        assert_eq!(card.stage, Stage::Test);
    }
}
