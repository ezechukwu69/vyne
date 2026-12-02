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
    pub const ALL: [Status; 7] = [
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
}

impl Action {
    pub const ALL: [Action; 14] = [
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
        }
    }

    fn go(&mut self, action: Action, now: u64) -> Result<(), CardError> {
        let status = next(self.status, action).ok_or(CardError::Illegal {
            status: self.status,
            action,
        })?;
        self.status = status;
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

    pub fn retry(&mut self, now: u64) -> Result<(), CardError> {
        self.go(Action::Retry, now)?;
        self.attempt += 1;
        self.assignee = None;
        Ok(())
    }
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
}
