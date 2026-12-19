//! What a goal's master knows and does (M53), and the user's hold on it.
//!
//! Every master tool is called by a session bound to a master run (`VYNE_BOARD_RUN`, role
//! `master`): the goal is its plan node's. What the master does takes a `reason`, which is kept
//! in the event log as a `decision`, and is refused while the user holds the master. Changes go
//! through the same `node::next` as the user's, so a running or done node is left to the user,
//! but for steering its agent.
//!
//! Typing a message into an agent's terminal and signalling its process group happen after the
//! transaction, outside the one lock, through the run's host ([`Effect`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use board_core::node::{self, Actor, NodeAction, NodeKind, NodeStatus};
use board_core::{Card, CardId, ProjectId, SessionId};
use board_host::Client;
use board_store::{NewMessage, RunRow, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::goals::{GoalCommand, nodes};
use crate::master::MASTER;
use crate::orchestrator::name;
use crate::{Context, Engine, Error, Result, TEXT, TITLE, card_json, files, set_needs, text};

/// The setting of who accepts a finished node that is not marked for the user's review:
/// `master` (the default), `user`, or `master_except`, the master but for nodes that touch
/// [`ACCEPT_PATHS`]. A marked node is the user's whatever it says.
pub const WHO_ACCEPTS: &str = "who_accepts";
/// Paths, by commas, whose nodes the user accepts when [`WHO_ACCEPTS`] is `master_except`.
pub const ACCEPT_PATHS: &str = "accept_paths";
/// The setting (with `project:goal` after it) that marks every node a goal gets for the user's
/// review: its New goal form, or the user's key for the whole goal.
pub(crate) const REVIEW_ALL: &str = "review_all:";
/// The longest `wait_events` waits for an event.
pub const LONGEST_WAIT_SECS: u64 = 60;
/// The most events one `wait_events` returns.
const MOST_EVENTS: usize = 200;

/// A node the master adds with `revise_graph`.
#[derive(Clone, Debug, Deserialize)]
pub struct NewNode {
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub files: Vec<String>,
    /// `work` or `check`.
    pub kind: Option<String>,
    /// Nodes of the goal it needs.
    #[serde(default)]
    pub needs: Vec<CardId>,
    /// Nodes added in the same call that it needs, by their place in `add`, from 0.
    #[serde(default)]
    pub after: Vec<usize>,
    pub agent: Option<String>,
    pub model: Option<String>,
    /// The user reviews it, and not the master.
    #[serde(default)]
    pub user_review: bool,
}

/// The master's tools, and the user's hold on a master.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "tool", content = "args")]
pub enum SwarmCommand {
    #[serde(rename = "swarm_state")]
    SwarmState { session_id: SessionId },
    #[serde(rename = "wait_events")]
    WaitEvents {
        session_id: SessionId,
        wait_secs: Option<u64>,
    },
    #[serde(rename = "worker_output")]
    WorkerOutput {
        session_id: SessionId,
        node: CardId,
        lines: Option<usize>,
    },
    #[serde(rename = "assign_node")]
    AssignNode {
        session_id: SessionId,
        node: CardId,
        agent: String,
        model: Option<String>,
        reason: String,
    },
    #[serde(rename = "revise_graph")]
    ReviseGraph {
        session_id: SessionId,
        reason: String,
        #[serde(default)]
        add: Vec<NewNode>,
        #[serde(default)]
        remove: Vec<CardId>,
        /// What a node needs, in place of what it needed, by the node's id.
        #[serde(default)]
        needs: BTreeMap<String, Vec<CardId>>,
        /// Nodes the user is to review. There is no way to take the mark off: only they do.
        #[serde(default)]
        user_review: Vec<CardId>,
    },
    #[serde(rename = "accept_node")]
    AcceptNode {
        session_id: SessionId,
        node: CardId,
        reason: String,
    },
    #[serde(rename = "send_back")]
    SendBack {
        session_id: SessionId,
        node: CardId,
        note: String,
        reason: String,
    },
    #[serde(rename = "retry_node")]
    RetryNode {
        session_id: SessionId,
        node: CardId,
        note: String,
        reason: String,
    },
    #[serde(rename = "answer_worker")]
    AnswerWorker {
        session_id: SessionId,
        node: CardId,
        answer: String,
        reason: String,
    },
    #[serde(rename = "escalate")]
    Escalate {
        session_id: SessionId,
        node: CardId,
        question: String,
        reason: String,
    },
    #[serde(rename = "message_worker")]
    MessageWorker {
        session_id: SessionId,
        node: CardId,
        body: String,
        reason: String,
    },
    #[serde(rename = "pause_worker")]
    PauseWorker {
        session_id: SessionId,
        node: CardId,
        reason: String,
    },
    #[serde(rename = "resume_worker")]
    ResumeWorker {
        session_id: SessionId,
        node: CardId,
        reason: String,
    },
    #[serde(rename = "stop_worker")]
    StopWorker {
        session_id: SessionId,
        node: CardId,
        reason: String,
        /// `ready` (the default) to have it worked on again, or `failed`.
        then: Option<String>,
    },
    #[serde(rename = "complete_goal")]
    CompleteGoal {
        session_id: SessionId,
        summary: String,
        reason: String,
    },
    /// The user holds the goal's master (`H`), or lets it go.
    #[serde(rename = "board.hold_master")]
    HoldMaster {
        project: String,
        goal: String,
        held: bool,
    },
    /// Types a stored message into its agent's terminal, if it is not delivered yet.
    #[serde(rename = "board.deliver")]
    Deliver { message: i64 },
}

impl SwarmCommand {
    pub(crate) const TOOLS: [&'static str; 17] = [
        "retry_node",
        "swarm_state",
        "wait_events",
        "worker_output",
        "assign_node",
        "revise_graph",
        "accept_node",
        "send_back",
        "answer_worker",
        "escalate",
        "message_worker",
        "pause_worker",
        "resume_worker",
        "stop_worker",
        "complete_goal",
        "board.hold_master",
        "board.deliver",
    ];

    /// Whether the master's agent sends it, and so is stopped while syncing is paused.
    pub(crate) fn is_agents(&self) -> bool {
        !matches!(
            self,
            SwarmCommand::HoldMaster { .. } | SwarmCommand::Deliver { .. }
        )
    }
}

/// What happens through a run's host once the transaction is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Type the message into the agent's terminal, and mark it delivered.
    Deliver(i64),
    /// Signal the agent's process group: `STOP` or `CONT`.
    Signal { dir: String, signal: &'static str },
    /// Ask the agent to quit: `CONT` (it may be paused), `INT`, and `TERM` if it is still there.
    Stop { dir: String },
}

/// The master a session is, with its goal.
pub(crate) struct Master {
    pub run: RunRow,
    pub project: ProjectId,
    pub goal: String,
    pub session: SessionId,
}

/// How a finished node is accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Accepts {
    User,
    Master,
    MasterExcept(Vec<String>),
}

impl Accepts {
    pub(crate) fn read(tx: &Tx<'_>) -> Result<Self> {
        let read = tx.read();
        Ok(match read.setting(WHO_ACCEPTS)?.as_deref() {
            Some("user") => Accepts::User,
            Some("master_except") => Accepts::MasterExcept(
                read.setting(ACCEPT_PATHS)?
                    .unwrap_or_default()
                    .split(',')
                    .map(|path| path.trim().trim_end_matches('/').to_owned())
                    .filter(|path| !path.is_empty())
                    .collect(),
            ),
            _ => Accepts::Master,
        })
    }

    /// Whether the master's accept of a node that touches `touched` applies.
    fn by_master(&self, touched: &[String]) -> bool {
        match self {
            Accepts::User => false,
            Accepts::Master => true,
            Accepts::MasterExcept(paths) => !touched.iter().any(|file| {
                paths
                    .iter()
                    .any(|path| file == path || file.starts_with(&format!("{path}/")))
            }),
        }
    }
}

/// Whether every node the goal gets is marked for the user's review.
pub(crate) fn reviews_all(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<bool> {
    let key = format!("{REVIEW_ALL}{}:{goal}", project.0);
    Ok(tx.read().setting(&key)?.is_some())
}

/// How the master steers a worker's agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Steer {
    Pause,
    Resume,
    Stop { failed: bool },
}

/// The review note of a node the master removed, before its reason. The store's migration of
/// removed nodes keys on it too.
const REMOVED: &str = "removed by the master: ";

/// The live run of a node's worker, if it has one.
pub(crate) fn live_run(tx: &Tx<'_>, node: CardId) -> Result<Option<RunRow>> {
    Ok(tx
        .read()
        .live_runs()?
        .into_iter()
        .find(|run| run.node == node && run.role != MASTER))
}

/// A node about to be retried: its worker's live run, if any, is stopped as `K` stops it (its
/// worktree kept), else the dispatcher, which starts no node that has a live run, would wait on
/// it for ever. A running node fails first, as on `K`. Says the run and how to stop it.
pub(crate) fn stop_for_retry(
    tx: &Tx<'_>,
    card: &mut Card,
    now: u64,
) -> Result<Option<(i64, Effect)>> {
    let Some(run) = live_run(tx, card.id)? else {
        return Ok(None);
    };
    if card.node == NodeStatus::Running {
        card.node_go(NodeAction::Fail, Actor::Engine, true, now)
            .map_err(|error| Error::refused(error.to_string()))?;
    }
    tx.set_run_paused(run.id, None)?;
    Ok(Some((run.id, Effect::Stop { dir: run.dir })))
}

/// A node just accepted, removed or sent back: its worker, if still there, is stopped, its
/// worktree kept. Claude Code waits after `complete_card` rather than exit, and a live run holds
/// one of *Agents at once*, so nodes done or removed would keep the rest from starting; and the
/// dispatcher starts no node with a live run, so one sent back would stay ready for ever. Its
/// next worker is given the note as the node's review.
pub(crate) fn stop_when_done(tx: &Tx<'_>, card: &Card) -> Result<Option<Effect>> {
    if !matches!(
        card.node,
        NodeStatus::Done | NodeStatus::Removed | NodeStatus::Open
    ) {
        return Ok(None);
    }
    Ok(live_run(tx, card.id)?.map(|run| Effect::Stop { dir: run.dir }))
}

/// The newest run of a node's worker, live or not.
fn last_run(tx: &Tx<'_>, node: CardId) -> Result<Option<RunRow>> {
    Ok(tx
        .read()
        .runs()?
        .into_iter()
        .filter(|run| run.node == node && run.role != MASTER)
        .max_by_key(|run| run.id))
}

impl Context<'_> {
    /// Why the user accepts the node, and not its goal's master: `mark`, `setting` or `paths`.
    /// None when the master does. The one place that says it.
    pub(crate) fn users_to_accept(
        &self,
        tx: &Tx<'_>,
        accepts: &Accepts,
        card: &Card,
    ) -> Result<Option<&'static str>> {
        if card.user_review {
            return Ok(Some("mark"));
        }
        Ok(match accepts {
            Accepts::User => Some("setting"),
            Accepts::Master => None,
            Accepts::MasterExcept(_) => {
                // What its worktree changed once it is finished; before, what it is planned to.
                let touched = if card.node == NodeStatus::NeedsReview {
                    self.changed_files(tx, card)?
                } else {
                    crate::master::planned_files(card)
                };
                (!accepts.by_master(&touched)).then_some("paths")
            }
        })
    }

    /// Why the user is who accepts a node now, or `Some(None)` for the master; None for a node
    /// that nobody accepts any more, and for the plan. With no master to look at finished work
    /// (`master` is its `away`), it is the user's.
    pub(crate) fn reviewer_why(
        &self,
        tx: &Tx<'_>,
        accepts: &Accepts,
        master: &Value,
        card: &Card,
    ) -> Result<Option<Option<String>>> {
        if card.kind == NodeKind::Plan
            || matches!(card.node, NodeStatus::Done | NodeStatus::Removed)
        {
            return Ok(None);
        }
        let why = self.users_to_accept(tx, accepts, card)?.or_else(|| {
            if card.node != NodeStatus::NeedsReview {
                None
            } else if master.is_null() {
                Some("no_master")
            } else {
                master["away"].as_str()
            }
        });
        Ok(Some(why.map(str::to_owned)))
    }

    /// The master that `session` is, refused for any other session.
    pub(crate) fn master_of(&self, tx: &Tx<'_>, session: SessionId) -> Result<Master> {
        self.session(tx, session)?;
        let run = self.master_run(tx, session)?.ok_or_else(|| {
            Error::refused("this is a goal's master's tool: no other session may call it")
        })?;
        let plan = self.card(tx, run.node)?;
        let goal = plan
            .deliverable
            .clone()
            .ok_or_else(|| Error::refused("the master's run is not on a goal's plan node"))?;
        Ok(Master {
            run,
            project: plan.project,
            goal,
            session,
        })
    }

    /// The master, if it may act now: not while the user holds it.
    fn acting(&self, tx: &Tx<'_>, session: SessionId, reason: &str) -> Result<Master> {
        let master = self.master_of(tx, session)?;
        text("the reason", reason, TEXT)?;
        if tx.read().held(&master.project, &master.goal)?.is_some() {
            return Err(Error::refused(
                "the user holds you: nothing you do applies until they let you go",
            ));
        }
        Ok(master)
    }

    /// A node of the master's goal, not its plan node.
    fn node_of(&self, tx: &Tx<'_>, master: &Master, node: CardId) -> Result<Card> {
        let card = self.card(tx, node)?;
        if card.deliverable.as_deref() != Some(master.goal.as_str()) || card.kind == NodeKind::Plan
        {
            return Err(Error::refused(format!(
                "node #{} is not a node of goal {}",
                node.0, master.goal
            )));
        }
        Ok(card)
    }

    /// Keeps what the master decided, and why.
    fn decided(
        &self,
        tx: &Tx<'_>,
        master: &Master,
        node: Option<CardId>,
        tool: &str,
        reason: &str,
        more: Value,
    ) -> Result<()> {
        let mut data = json!({"goal": master.goal, "tool": tool, "reason": reason});
        if let (Some(data), Some(more)) = (data.as_object_mut(), more.as_object()) {
            data.extend(more.clone());
        }
        tx.log(
            self.now,
            node::events::DECISION,
            Some(master.session),
            node,
            &data,
        )?;
        Ok(())
    }

    /// Moves a node, as the master or as the engine on its word.
    fn move_node(
        &self,
        tx: &Tx<'_>,
        card: &mut Card,
        action: NodeAction,
        actor: Actor,
    ) -> Result<()> {
        let goal = card.deliverable.clone().unwrap_or_default();
        let all = nodes(tx, &card.project, &goal)?;
        let ready = crate::goals::ready(card, &all);
        // Accepting merges the node into the goal's branch first; a conflict blocks it (M54).
        let (action, actor) = match action {
            NodeAction::Accept if card.node == NodeStatus::NeedsReview => {
                match self.accepting(tx, card)? {
                    NodeAction::Accept => (action, actor),
                    other => (other, Actor::Engine),
                }
            }
            _ => (action, actor),
        };
        card.node_go(action, actor, ready, self.now)
            .map_err(|error| Error::refused(error.to_string()))?;
        tx.save_card(card)?;
        Ok(())
    }

    /// Stores a message from the master to the node's live worker, to be typed into it.
    fn tell(
        &self,
        tx: &Tx<'_>,
        master: &Master,
        node: CardId,
        body: &str,
    ) -> Result<(i64, Option<i64>)> {
        let to = live_run(tx, node)?.map(|run| run.id);
        let id = tx.add_message(&NewMessage {
            project: master.project.clone(),
            task: master.goal.clone(),
            from_run: Some(master.run.id),
            to_run: to,
            body: body.to_owned(),
            at_ms: self.now,
        })?;
        tx.log(
            self.now,
            node::events::MESSAGE,
            Some(master.session),
            Some(node),
            &json!({"goal": master.goal, "message": id, "from_run": master.run.id, "to_run": to}),
        )?;
        Ok((id, to))
    }

    /// The whole picture of the master's goal.
    fn swarm_state(&self, tx: &Tx<'_>, master: &Master) -> Result<Value> {
        let mut goal = self.goal_picture(tx, &master.project, &master.goal)?;
        goal["cursor"] = json!(master.run.cursor);
        Ok(goal)
    }

    /// A goal with its runs (each live worker's files), open questions, hold and who accepts:
    /// what the master's `swarm_state` and the user's Goal screen (M56) both show.
    pub(crate) fn goal_picture(
        &self,
        tx: &Tx<'_>,
        project: &ProjectId,
        goal_name: &str,
    ) -> Result<Value> {
        let mut goal = self.goal_command(
            tx,
            GoalCommand::Goal {
                project: project.0.clone(),
                goal: goal_name.to_owned(),
            },
        )?;
        let read = tx.read();
        let all = nodes(tx, project, goal_name)?;
        let ids: BTreeSet<CardId> = all.iter().map(|card| card.id).collect();
        let mut runs = Vec::new();
        for run in read
            .runs()?
            .into_iter()
            .filter(|run| ids.contains(&run.node))
        {
            let card = all.iter().find(|card| card.id == run.node);
            let status = card.map(|card| card.node);
            // The files a live worker's worktree changed so far (M54).
            let touched = match card {
                Some(card) if run.state.is_live() && run.role != MASTER => {
                    self.changed_files(tx, card)?
                }
                _ => Vec::new(),
            };
            runs.push(json!({
                "id": run.id, "node": run.node.0, "role": run.role, "agent": run.agent,
                "dir": crate::runs::near(self.remotes, &run), "host": run.host,
                "model": run.model, "state": run.state.as_str(),
                "live": crate::runs::live_of(&run, status, self.now).as_str(),
                "report": run.report, "paused": run.paused_ms.is_some(),
                "worktree": run.worktree, "exit_code": run.exit_code,
                "started_ms": run.started_ms, "ended_ms": run.ended_ms,
                "files": touched,
            }));
        }
        let mut questions = Vec::new();
        for card in &all {
            for question in read.questions(card.id)? {
                if question.answer.is_none() {
                    questions.push(json!({"id": question.id.0, "node": card.id.0,
                        "question": question.text, "asked_ms": question.asked_ms}));
                }
            }
        }
        goal["runs"] = json!(runs);
        goal["questions"] = json!(questions);
        goal["held"] = json!(read.held(project, goal_name)?.is_some());
        goal["who_accepts"] = json!(
            read.setting(WHO_ACCEPTS)?
                .unwrap_or_else(|| "master".to_owned())
        );
        Ok(goal)
    }

    /// The events of the master's goal after its cursor, with the cursor moved past every
    /// event read.
    fn read_events(&self, tx: &Tx<'_>, master: &Master) -> Result<Vec<Value>> {
        let read = tx.read();
        let ids: BTreeSet<CardId> = nodes(tx, &master.project, &master.goal)?
            .iter()
            .map(|card| card.id)
            .collect();
        let mut cursor = master.run.cursor.unwrap_or(0);
        let mut found = Vec::new();
        while found.len() < MOST_EVENTS {
            let batch = read.events_of_cards(cursor, MOST_EVENTS)?;
            let Some(last) = batch.last() else { break };
            let last = last.id;
            for event in batch {
                cursor = event.id;
                // Its own decisions it knows; everything else of the goal it is told.
                let mine = event.card.is_some_and(|card| ids.contains(&card))
                    || event.data["goal"] == master.goal.as_str();
                if mine && event.kind != node::events::DECISION {
                    found.push(
                        json!({"id": event.id, "at_ms": event.at_ms, "kind": event.kind,
                        "node": event.card.map(|card| card.0), "data": event.data}),
                    );
                    if found.len() >= MOST_EVENTS {
                        break;
                    }
                }
            }
            if cursor < last {
                break;
            }
        }
        tx.set_run_cursor(master.run.id, cursor)?;
        Ok(found)
    }

    /// `revise_graph`: nodes added, removed (cancelled), rewired and marked for the user's
    /// review, all or none.
    #[allow(clippy::too_many_arguments)]
    fn revise(
        &self,
        tx: &Tx<'_>,
        master: &Master,
        reason: &str,
        add: Vec<NewNode>,
        remove: Vec<CardId>,
        needs: BTreeMap<String, Vec<CardId>>,
        mark: Vec<CardId>,
    ) -> Result<Value> {
        if add.is_empty() && remove.is_empty() && needs.is_empty() && mark.is_empty() {
            return Err(Error::refused(
                "revise_graph changes nothing: give add, remove, needs or user_review",
            ));
        }
        let all_reviewed = reviews_all(tx, &master.project, &master.goal)?;
        let before = nodes(tx, &master.project, &master.goal)?;
        if before.len() + add.len() > crate::master::MOST_NODES + 1 {
            return Err(Error::refused(format!(
                "a goal has at most {} nodes",
                crate::master::MOST_NODES
            )));
        }
        let of_goal = |id: CardId| -> Result<&Card> {
            before
                .iter()
                .find(|card| card.id == id && card.kind != NodeKind::Plan)
                .ok_or_else(|| {
                    Error::refused(format!(
                        "node #{} is not a node of goal {}",
                        id.0, master.goal
                    ))
                })
        };
        // What waits for the user's look may not be got round by taking it out of the graph, or
        // out of what a node needs; where every node is marked, so is what takes its place.
        let gate = |card: &Card| {
            card.user_review
                && !all_reviewed
                && !matches!(card.node, NodeStatus::Done | NodeStatus::Removed)
        };
        // A running or done node is the user's to change.
        let untouchable = |card: &Card| matches!(card.node, NodeStatus::Running | NodeStatus::Done);
        for id in &remove {
            let card = of_goal(*id)?;
            if untouchable(card) {
                return Err(Error::refused(format!(
                    "node #{} is {}: ask the user to change it",
                    id.0,
                    card.node.as_str()
                )));
            }
            if gate(card) {
                return Err(Error::refused(format!(
                    "node #{} is marked for the user's review: ask them to remove it",
                    id.0
                )));
            }
        }
        let mut marked = Vec::new();
        for id in &mark {
            let card = of_goal(*id)?;
            if matches!(card.node, NodeStatus::Done | NodeStatus::Removed) {
                return Err(Error::refused(format!(
                    "node #{} is {}: it is not reviewed any more",
                    id.0,
                    card.node.as_str()
                )));
            }
            marked.push(id.0);
        }
        let mut rewired = Vec::new();
        for (id, wanted) in &needs {
            let id =
                CardId(id.parse().map_err(|_| {
                    Error::refused(format!("needs is keyed by node ids, not {id}"))
                })?);
            let card = of_goal(id)?;
            if untouchable(card) {
                return Err(Error::refused(format!(
                    "node #{} is {}: ask the user to change what it needs",
                    id.0,
                    card.node.as_str()
                )));
            }
            for need in wanted {
                of_goal(*need)?;
            }
            for need in &card.needs {
                if !wanted.contains(need) && of_goal(*need).is_ok_and(gate) {
                    return Err(Error::refused(format!(
                        "node #{} waits on #{}, which is marked for the user's review: ask the \
                         user to let it go on without",
                        id.0, need.0
                    )));
                }
            }
            rewired.push((id, wanted.clone()));
        }
        for (at, item) in add.iter().enumerate() {
            text("a node's title", &item.title, TITLE)?;
            if !item.detail.is_empty() {
                text("a node's detail", &item.detail, TEXT)?;
            }
            files(&item.files)?;
            if let Some(agent) = &item.agent {
                name("agent", agent)?;
            }
            if let Some(model) = &item.model {
                name("model", model)?;
            }
            for need in &item.needs {
                of_goal(*need)?;
            }
            if let Some(bad) = item.after.iter().find(|after| **after >= at) {
                return Err(Error::refused(format!(
                    "added node {at} is after added node {bad}: name only those added before it"
                )));
            }
        }
        // Removed nodes are cancelled, and kept with the log of what they were.
        let mut removed = Vec::new();
        for id in &remove {
            let mut card = of_goal(*id)?.clone();
            if card.node != NodeStatus::Removed {
                self.move_node(
                    tx,
                    &mut card,
                    NodeAction::Cancel,
                    Actor::Master { held: false },
                )?;
            }
            card.review = Some(format!("{REMOVED}{reason}"));
            tx.save_card(&card)?;
            removed.push(id.0);
        }
        for id in &mark {
            let mut card = self.card(tx, *id)?;
            card.user_review = true;
            tx.save_card(&card)?;
        }
        let mut made: Vec<Card> = Vec::new();
        for item in &add {
            let detail = crate::master::with_files(&item.detail, &item.files);
            let mut card = tx.new_card(&master.project, &item.title, &detail, self.now)?;
            card.deliverable = Some(master.goal.clone());
            card.kind = match item.kind.as_deref() {
                None | Some("work") => NodeKind::Work,
                Some("check") => NodeKind::Check,
                Some(other) => {
                    return Err(Error::refused(format!(
                        "a node the master adds is work or check, not {other}"
                    )));
                }
            };
            card.user_review = item.user_review || all_reviewed;
            tx.save_card(&card)?;
            let mut wants = item.needs.clone();
            wants.extend(item.after.iter().map(|at| made[*at].id));
            if !wants.is_empty() {
                set_needs(tx, &card, &wants)?;
            }
            if let Some(agent) = &item.agent {
                self.record_override(tx, card.id, agent, item.model.clone())?;
            }
            tx.log(
                self.now,
                "node.added",
                Some(master.session),
                Some(card.id),
                &json!({"goal": master.goal, "by": "master"}),
            )?;
            made.push(card);
        }
        for (id, wanted) in &rewired {
            let card = self.card(tx, *id)?;
            set_needs(tx, &card, wanted)?;
        }
        let added: Vec<i64> = made.iter().map(|card| card.id.0).collect();
        let rewired: Vec<i64> = rewired.iter().map(|(id, _)| id.0).collect();
        self.decided(
            tx,
            master,
            None,
            "revise_graph",
            reason,
            json!({"added": added, "removed": removed, "rewired": rewired, "marked": marked}),
        )?;
        Ok(
            json!({"added": added, "removed": removed, "rewired": rewired,
                  "user_review": marked}),
        )
    }

    /// Pauses, resumes or stops a worker's agent.
    fn steer(
        &self,
        tx: &Tx<'_>,
        session: SessionId,
        node: CardId,
        reason: &str,
        steer: Steer,
    ) -> Result<(Value, Vec<Effect>)> {
        let master = self.acting(tx, session, reason)?;
        let mut card = self.node_of(tx, &master, node)?;
        let run = live_run(tx, node)?
            .ok_or_else(|| Error::refused(format!("node #{} has no agent running", node.0)))?;
        let (tool, effect) = match steer {
            Steer::Pause => {
                self.move_node(
                    tx,
                    &mut card,
                    NodeAction::Pause,
                    Actor::Master { held: false },
                )?;
                tx.set_run_paused(run.id, Some(self.now))?;
                (
                    "pause_worker",
                    Effect::Signal {
                        dir: run.dir.clone(),
                        signal: "STOP",
                    },
                )
            }
            Steer::Resume => {
                self.move_node(
                    tx,
                    &mut card,
                    NodeAction::Resume,
                    Actor::Master { held: false },
                )?;
                tx.set_run_paused(run.id, None)?;
                (
                    "resume_worker",
                    Effect::Signal {
                        dir: run.dir.clone(),
                        signal: "CONT",
                    },
                )
            }
            Steer::Stop { failed } => {
                // The engine moves the node on the master's word, before the agent exits, so
                // its exit changes nothing more. Its worktree is kept.
                let action = if failed {
                    NodeAction::Fail
                } else {
                    NodeAction::Lost
                };
                if card.node == NodeStatus::Running {
                    self.move_node(tx, &mut card, action, Actor::Engine)?;
                }
                tx.set_run_paused(run.id, None)?;
                (
                    "stop_worker",
                    Effect::Stop {
                        dir: run.dir.clone(),
                    },
                )
            }
        };
        self.decided(
            tx,
            &master,
            Some(node),
            tool,
            reason,
            json!({"run": run.id}),
        )?;
        Ok((
            json!({"node": card_json(&card), "run": run.id}),
            vec![effect],
        ))
    }

    pub(crate) fn swarm_command(
        &self,
        tx: &Tx<'_>,
        command: SwarmCommand,
    ) -> Result<(Value, Vec<Effect>)> {
        let none = Vec::new();
        match command {
            SwarmCommand::SwarmState { session_id } => {
                let master = self.master_of(tx, session_id)?;
                Ok((self.swarm_state(tx, &master)?, none))
            }
            SwarmCommand::WaitEvents { session_id, .. } => {
                let master = self.master_of(tx, session_id)?;
                let events = self.read_events(tx, &master)?;
                Ok((json!({ "events": events }), none))
            }
            SwarmCommand::WorkerOutput {
                session_id, node, ..
            } => {
                // The output itself is read outside the transaction: this finds the run.
                let master = self.master_of(tx, session_id)?;
                self.node_of(tx, &master, node)?;
                let run = last_run(tx, node)?
                    .ok_or_else(|| Error::refused(format!("node #{} has had no agent", node.0)))?;
                Ok((json!({"run": run.id, "dir": run.dir}), none))
            }
            SwarmCommand::AssignNode {
                session_id,
                node,
                agent,
                model,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                let card = self.node_of(tx, &master, node)?;
                name("agent", &agent)?;
                if let Some(model) = &model {
                    name("model", model)?;
                }
                if !matches!(card.node, NodeStatus::Open | NodeStatus::Failed) {
                    return Err(Error::refused(format!(
                        "node #{} is {}: an agent is chosen before it runs",
                        node.0,
                        card.node.as_str()
                    )));
                }
                self.record_override(tx, node, &agent, model.clone())?;
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "assign_node",
                    &reason,
                    json!({"agent": agent, "model": model}),
                )?;
                Ok((
                    json!({"node": node.0, "agent": agent, "model": model}),
                    none,
                ))
            }
            SwarmCommand::ReviseGraph {
                session_id,
                reason,
                add,
                remove,
                needs,
                user_review,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                let said = self.revise(
                    tx,
                    &master,
                    &reason,
                    add,
                    remove.clone(),
                    needs,
                    user_review,
                )?;
                // A removed node's worker is stopped, as an accepted one's is.
                let mut stops = Vec::new();
                for id in remove {
                    if let Some(card) = tx.read().card(id)? {
                        stops.extend(stop_when_done(tx, &card)?);
                    }
                }
                Ok((said, stops))
            }
            SwarmCommand::AcceptNode {
                session_id,
                node,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                let mut card = self.node_of(tx, &master, node)?;
                if card.node != NodeStatus::NeedsReview {
                    return Err(Error::refused(format!(
                        "node #{} is {}, not waiting for review",
                        node.0,
                        card.node.as_str()
                    )));
                }
                let users = self.users_to_accept(tx, &Accepts::read(tx)?, &card)?;
                let applies = users.is_none();
                if applies {
                    self.move_node(
                        tx,
                        &mut card,
                        NodeAction::Accept,
                        Actor::Master { held: false },
                    )?;
                }
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "accept_node",
                    &reason,
                    json!({"applied": applies}),
                )?;
                let mut said = json!({"node": card_json(&card), "applied": applies});
                if let Some(why) = users {
                    said["note"] = json!(format!(
                        "the user accepts this node ({}): your verdict is shown to them as a \
                         recommendation",
                        match why {
                            "mark" => "it is marked for their review",
                            "paths" => "it touches files they keep",
                            _ => "they accept every node",
                        }
                    ));
                }
                Ok((said, stop_when_done(tx, &card)?.into_iter().collect()))
            }
            SwarmCommand::SendBack {
                session_id,
                node,
                note,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                text("the note", &note, TEXT)?;
                let mut card = self.node_of(tx, &master, node)?;
                self.move_node(
                    tx,
                    &mut card,
                    NodeAction::SendBack,
                    Actor::Master { held: false },
                )?;
                card.review = Some(note.clone());
                tx.save_card(&card)?;
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "send_back",
                    &reason,
                    json!({"note": note}),
                )?;
                Ok((
                    json!({"node": card_json(&card)}),
                    stop_when_done(tx, &card)?.into_iter().collect(),
                ))
            }
            SwarmCommand::RetryNode {
                session_id,
                node,
                note,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                text("the note", &note, TEXT)?;
                let mut card = self.node_of(tx, &master, node)?;
                self.move_node(
                    tx,
                    &mut card,
                    NodeAction::Retry,
                    Actor::Master { held: false },
                )?;
                // Retried, the node is open: its worker, if still there, is only stopped.
                let stopped = stop_for_retry(tx, &mut card, self.now)?;
                card.review = Some(note.clone());
                tx.save_card(&card)?;
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "retry_node",
                    &reason,
                    json!({"note": note, "stopped": stopped.as_ref().map(|(run, _)| run)}),
                )?;
                Ok((
                    json!({"node": card_json(&card)}),
                    stopped.into_iter().map(|(_, effect)| effect).collect(),
                ))
            }
            SwarmCommand::AnswerWorker {
                session_id,
                node,
                answer,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                text("the answer", &answer, TEXT)?;
                let mut card = self.node_of(tx, &master, node)?;
                if !tx.answer_question(card.id, &answer, self.now)? {
                    return Err(Error::refused(format!("node #{} asked nothing", node.0)));
                }
                if card.node == NodeStatus::Blocked {
                    self.move_node(
                        tx,
                        &mut card,
                        NodeAction::Answer,
                        Actor::Master { held: false },
                    )?;
                }
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "answer_worker",
                    &reason,
                    json!({"answer": answer}),
                )?;
                let (message, to) = self.tell(tx, &master, node, &format!("Answer: {answer}"))?;
                let effects = to.map(|_| Effect::Deliver(message)).into_iter().collect();
                Ok((
                    json!({"node": card_json(&card), "message": message}),
                    effects,
                ))
            }
            SwarmCommand::Escalate {
                session_id,
                node,
                question,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                text("the question", &question, TEXT)?;
                let card = self.node_of(tx, &master, node)?;
                tx.log(
                    self.now,
                    "escalated",
                    Some(master.session),
                    Some(node),
                    &json!({"goal": master.goal, "to": "user", "question": question}),
                )?;
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "escalate",
                    &reason,
                    json!({"question": question}),
                )?;
                Ok((json!({"node": card_json(&card), "to": "user"}), none))
            }
            SwarmCommand::MessageWorker {
                session_id,
                node,
                body,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                text("the message", &body, TEXT)?;
                self.node_of(tx, &master, node)?;
                let (message, to) = self.tell(tx, &master, node, &body)?;
                self.decided(
                    tx,
                    &master,
                    Some(node),
                    "message_worker",
                    &reason,
                    json!({"message": message}),
                )?;
                let effects: Vec<Effect> =
                    to.map(|_| Effect::Deliver(message)).into_iter().collect();
                let typed = !effects.is_empty();
                Ok((
                    json!({"message": message, "to_run": to, "typed": typed}),
                    effects,
                ))
            }
            SwarmCommand::PauseWorker {
                session_id,
                node,
                reason,
            } => self.steer(tx, session_id, node, &reason, Steer::Pause),
            SwarmCommand::ResumeWorker {
                session_id,
                node,
                reason,
            } => self.steer(tx, session_id, node, &reason, Steer::Resume),
            SwarmCommand::StopWorker {
                session_id,
                node,
                reason,
                then,
            } => {
                let failed = match then.as_deref() {
                    None | Some("ready") => false,
                    Some("failed") => true,
                    Some(other) => {
                        return Err(Error::refused(format!(
                            "a stopped node is then ready or failed, not {other}"
                        )));
                    }
                };
                self.steer(tx, session_id, node, &reason, Steer::Stop { failed })
            }
            SwarmCommand::CompleteGoal {
                session_id,
                summary,
                reason,
            } => {
                let master = self.acting(tx, session_id, &reason)?;
                text("the summary", &summary, TEXT)?;
                let left: Vec<String> = nodes(tx, &master.project, &master.goal)?
                    .iter()
                    .filter(|card| {
                        card.kind != NodeKind::Plan
                            && card.node != NodeStatus::Done
                            && card.node != NodeStatus::Removed
                    })
                    .map(|card| format!("#{}", card.id.0))
                    .collect();
                if !left.is_empty() {
                    return Err(Error::refused(format!(
                        "nodes {} are not done: a goal is complete once every node is",
                        left.join(", ")
                    )));
                }
                tx.complete_goal(&master.project, &master.goal, self.now)?;
                self.decided(
                    tx,
                    &master,
                    None,
                    "complete_goal",
                    &reason,
                    json!({"summary": summary}),
                )?;
                tx.log(
                    self.now,
                    "goal.completed",
                    Some(master.session),
                    None,
                    &json!({"goal": master.goal, "summary": summary}),
                )?;
                Ok((json!({"goal": master.goal, "status": "done"}), none))
            }
            SwarmCommand::HoldMaster {
                project,
                goal,
                held,
            } => {
                let project = self.project(&project)?;
                self.goal_exists(tx, &project, &goal)?;
                tx.set_held(&project, &goal, held.then_some(self.now))?;
                tx.log(
                    self.now,
                    node::events::USER_ACTION,
                    None,
                    None,
                    &json!({"goal": goal, "action": if held { "hold" } else { "release" }}),
                )?;
                Ok((json!({"goal": goal, "held": held}), none))
            }
            SwarmCommand::Deliver { message } => {
                let row = tx
                    .read()
                    .message(message)?
                    .ok_or_else(|| Error::refused(format!("there is no message {message}")))?;
                let effects = match (row.to_run, row.delivered_ms) {
                    (Some(_), None) => vec![Effect::Deliver(message)],
                    _ => vec![],
                };
                Ok((json!({"message": message}), effects))
            }
        }
    }
}

impl Engine {
    /// A master's tool, or the user's hold. `wait_events` waits outside the lock, and the
    /// effects on agents happen after the transaction.
    pub(crate) fn swarm(&self, command: SwarmCommand) -> Result<Value> {
        match command {
            SwarmCommand::WaitEvents {
                session_id,
                wait_secs,
            } => {
                let wait = Duration::from_secs(wait_secs.unwrap_or(30).min(LONGEST_WAIT_SECS));
                let until = Instant::now() + wait;
                loop {
                    let said = self.swarm_once(SwarmCommand::WaitEvents {
                        session_id,
                        wait_secs,
                    })?;
                    let empty = said["events"].as_array().is_none_or(Vec::is_empty);
                    if !empty || Instant::now() >= until {
                        return Ok(said);
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            }
            SwarmCommand::WorkerOutput {
                session_id,
                node,
                lines,
            } => {
                let found = self.swarm_once(SwarmCommand::WorkerOutput {
                    session_id,
                    node,
                    lines,
                })?;
                let run = found["run"].as_i64().unwrap_or_default();
                let mut said = self.run_tail(run, lines.unwrap_or(40).clamp(1, 400), None)?;
                said["node"] = json!(node.0);
                Ok(said)
            }
            command => self.swarm_once(command),
        }
    }

    fn swarm_once(&self, command: SwarmCommand) -> Result<Value> {
        let now = (self.clock)();
        let context = self.context_at(now);
        let agents = command.is_agents();
        let mut store = self.lock();
        if agents && crate::paused(&store.read())? {
            return Err(Error::refused(
                "syncing is paused by the user: nothing changes until they resume it",
            ));
        }
        let (said, effects) = store.transaction(|tx| {
            context.expire_leases(tx)?;
            context.swarm_command(tx, command)
        })?;
        drop(store);
        let mut said = said;
        for effect in effects {
            // What was decided is kept; an agent whose host does not answer is said so.
            if let Err(error) = self.apply(effect) {
                said["host"] = json!(error.to_string());
            }
        }
        Ok(said)
    }

    /// What a command does through an agent's host.
    pub(crate) fn apply(&self, effect: Effect) -> Result<()> {
        match effect {
            Effect::Deliver(id) => self.deliver(id),
            Effect::Signal { dir, signal } => Client::connect(&self.reach(&dir))
                .and_then(|mut host| host.signal(signal))
                .map_err(|error| {
                    Error::refused(format!("the agent's host did not answer: {error}"))
                }),
            Effect::Stop { dir } => {
                let dir = self.reach(&dir);
                let mut host = Client::connect(&dir).map_err(|error| {
                    Error::refused(format!("the agent's host did not answer: {error}"))
                })?;
                let _ = host.signal("CONT");
                host.signal("INT")
                    .map_err(|error| Error::refused(error.to_string()))?;
                // shortcut: a thread a stop, which ends with the agent; a pool would share them.
                let _ = thread::Builder::new()
                    .name("vyne-board-stop".to_owned())
                    .spawn(move || {
                        thread::sleep(Duration::from_secs(5));
                        if let Ok(mut host) = Client::connect(&dir)
                            && host.status().is_ok_and(|(running, _, _)| running)
                        {
                            let _ = host.signal("TERM");
                        }
                    });
                Ok(())
            }
        }
    }

    /// Where the host of the run directory `dir` is reached from here (`runs::near`).
    fn reach(&self, dir: &str) -> std::path::PathBuf {
        let run = (self.remotes.is_some() && !Path::new(dir).exists())
            .then(|| self.lock().read().runs().ok())
            .flatten()
            .and_then(|runs| runs.into_iter().find(|run| run.dir == dir));
        std::path::PathBuf::from(run.map_or_else(
            || dir.to_owned(),
            |run| crate::runs::near(self.remotes.as_deref(), &run),
        ))
    }

    /// Types `text` into the agent hosted in `dir`, then Enter. The caller has made sure it is
    /// not at a dialog, where Enter would answer it.
    pub(crate) fn type_in(&self, dir: &Path, text: &str) -> std::io::Result<()> {
        let _one = self
            .typing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut host = Client::connect(dir).map_err(std::io::Error::other)?;
        host.input(text.as_bytes()).map_err(std::io::Error::other)?;
        // Enter a moment later, so that the agent reads it as typed and not pasted.
        thread::sleep(Duration::from_millis(300));
        host.input(b"\r").map_err(std::io::Error::other)
    }

    /// Types a stored message into its agent's terminal, then Enter, and marks it delivered.
    /// An agent whose host is gone keeps it undelivered.
    pub(crate) fn deliver(&self, message: i64) -> Result<()> {
        let (row, run) = {
            let store = self.lock();
            let read = store.read();
            let Some(row) = read.message(message)? else {
                return Ok(());
            };
            let run = match row.to_run {
                Some(run) => read.run(run)?,
                None => None,
            };
            (row, run)
        };
        let (Some(run), None) = (run, row.delivered_ms) else {
            return Ok(());
        };
        if !run.state.is_live() {
            return Ok(());
        }
        let near = crate::runs::near(self.remotes.as_deref(), &run);
        // Enter would choose what a trust or permission prompt has marked: the message waits,
        // and the next beat after the user answered it types it in.
        if crate::runs::asks(&run) || self.at_dialog(Path::new(&near)) {
            return Ok(());
        }
        if self.type_in(Path::new(&near), &row.body).is_ok() {
            let now = (self.clock)();
            self.lock()
                .transaction(|tx| tx.delivered(message, now).map(|_| ()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_accepts_an_unmarked_node_is_as_the_setting_says() {
        let touched = ["src/auth/login.rs".to_owned()];
        assert!(!Accepts::User.by_master(&touched));
        assert!(Accepts::Master.by_master(&touched));
        let except = Accepts::MasterExcept(vec!["src/auth".to_owned()]);
        assert!(!except.by_master(&touched), "a listed path is the user's");
        assert!(except.by_master(&["src/authority.rs".to_owned()]));
        assert!(except.by_master(&[]));
    }

    /// A live test (2026-12-18): the master replaced a node whose worker waited after
    /// `complete_card`, and the worker went on holding a slot of *Agents at once*.
    #[test]
    fn a_removed_nodes_worker_is_stopped_as_a_done_ones_is() {
        let mut store = board_store::Store::in_memory().unwrap();
        let stop = store
            .transaction(|tx| {
                let project = ProjectId("/p".to_owned());
                let mut card = tx.new_card(&project, "Usage", "", 1)?;
                let run = tx.new_run(&board_store::NewRun {
                    node: card.id,
                    role: "worker".to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: "/runs/4".to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, board_store::RunState::Running, 1, None)?;
                card.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                assert!(
                    stop_when_done(tx, &card)?.is_none(),
                    "a running node keeps its worker"
                );
                card.node_go(NodeAction::Cancel, Actor::User, true, 2)
                    .unwrap();
                assert_eq!(card.node, NodeStatus::Removed);
                stop_when_done(tx, &card)
            })
            .unwrap();
        assert!(matches!(stop, Some(Effect::Stop { dir }) if dir == "/runs/4"));
    }

    /// A live test (2026-12-18): a node sent back was ready, but its worker waited after
    /// `complete_card`, and the dispatcher starts no node with a live run: it stayed ready, and
    /// `r` refused an open node.
    #[test]
    fn a_node_sent_back_has_its_waiting_worker_stopped_so_a_new_one_starts() {
        let mut store = board_store::Store::in_memory().unwrap();
        let stop = store
            .transaction(|tx| {
                let project = ProjectId("/p".to_owned());
                let mut card = tx.new_card(&project, "Docs", "", 1)?;
                let run = tx.new_run(&board_store::NewRun {
                    node: card.id,
                    role: "worker".to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: "/runs/5".to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, board_store::RunState::Running, 1, None)?;
                for action in [NodeAction::Start, NodeAction::Complete] {
                    card.node_go(action, Actor::Agent, true, 1).unwrap();
                }
                assert!(stop_when_done(tx, &card)?.is_none(), "it waits for review");
                card.node_go(NodeAction::SendBack, Actor::User, true, 2)
                    .unwrap();
                assert_eq!(card.node, NodeStatus::Open);
                stop_when_done(tx, &card)
            })
            .unwrap();
        assert!(matches!(stop, Some(Effect::Stop { dir }) if dir == "/runs/5"));
    }
}
