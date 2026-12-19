//! Goals and their graphs (M52): nodes, context, messages and node actions, through the
//! engine's calls. A goal is a deliverable; its nodes are cards with that deliverable.

use std::collections::BTreeMap;

use board_core::node::{self, Actor, GoalStatus, NodeAction, NodeKind, NodeStatus, Shown};
use board_core::{AttachmentKind, Card, CardId, ProjectId};
use board_store::{NewMessage, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::swarm::{Accepts, Effect, REVIEW_ALL, reviews_all, stop_for_retry, stop_when_done};
use crate::{Context, Error, Result, card_json, set_needs, text};

/// The most a message, a note or a context item holds.
const LONG: usize = 64 * 1024;

/// What the user's side, or the master through it, does to goals.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "tool", content = "args")]
pub enum GoalCommand {
    /// A goal: its status, its nodes with their shown status, its context and messages.
    #[serde(rename = "board.goal")]
    Goal { project: String, goal: String },
    #[serde(rename = "board.add_node")]
    AddNode {
        project: String,
        goal: String,
        title: String,
        #[serde(default)]
        detail: String,
        kind: Option<String>,
        #[serde(default)]
        needs: Vec<CardId>,
    },
    #[serde(rename = "board.add_context")]
    AddContext {
        project: String,
        goal: String,
        kind: String,
        title: String,
        body: String,
    },
    #[serde(rename = "board.remove_context")]
    RemoveContext { id: i64 },
    /// Something said to an agent or by one; a run of none is the user.
    #[serde(rename = "board.message")]
    Message {
        project: String,
        goal: String,
        from_run: Option<i64>,
        to_run: Option<i64>,
        body: String,
    },
    /// The user, or the master, acts on a node. The master gives its reason as `note`.
    #[serde(rename = "board.node_action")]
    NodeAction {
        node: CardId,
        action: String,
        by: String,
        note: Option<String>,
    },
}

impl GoalCommand {
    pub(crate) const TOOLS: [&'static str; 6] = [
        "board.goal",
        "board.add_node",
        "board.add_context",
        "board.remove_context",
        "board.message",
        "board.node_action",
    ];
}

fn action_named(name: &str) -> Result<NodeAction> {
    Ok(match name {
        "start" => NodeAction::Start,
        "answer" => NodeAction::Answer,
        "pause" => NodeAction::Pause,
        "resume" => NodeAction::Resume,
        "accept" => NodeAction::Accept,
        "send_back" => NodeAction::SendBack,
        "fail" => NodeAction::Fail,
        "retry" => NodeAction::Retry,
        "cancel" => NodeAction::Cancel,
        other => return Err(Error::refused(format!("there is no node action {other}"))),
    })
}

/// The nodes of a goal.
pub(crate) fn nodes(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<Vec<Card>> {
    Ok(tx
        .read()
        .cards(Some(project))?
        .into_iter()
        .filter(|card| card.deliverable.as_deref() == Some(goal))
        .collect())
}

/// The branch a goal's branch starts from, as the goal was made; none is the default branch.
pub(crate) fn goal_base(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<Option<String>> {
    Ok(tx
        .read()
        .deliverables(project)?
        .into_iter()
        .find(|row| row.slug == goal)
        .and_then(|row| serde_json::from_str::<board_core::Deliverable>(&row.data).ok())
        .and_then(|deliverable| deliverable.base))
}

/// Whether every node `card` needs is done.
pub(crate) fn ready(card: &Card, all: &[Card]) -> bool {
    let statuses: BTreeMap<CardId, NodeStatus> =
        all.iter().map(|other| (other.id, other.node)).collect();
    node::waiting_on(&card.needs, &statuses).is_empty()
}

/// A goal's status: done once completed, proposed while its plan node waits for review, and
/// otherwise as its work nodes are; one in review that the master accepts is still under way.
fn goal_status(completed: bool, nodes: &[Card], masters: &[CardId]) -> GoalStatus {
    let proposed = nodes
        .iter()
        .any(|card| card.kind == NodeKind::Plan && card.node == NodeStatus::NeedsReview);
    let work: Vec<NodeStatus> = nodes
        .iter()
        .filter(|card| card.kind != NodeKind::Plan)
        .map(|card| {
            if masters.contains(&card.id) {
                NodeStatus::Running
            } else {
                card.node
            }
        })
        .collect();
    node::goal_status(completed, proposed, &work)
}

impl Context<'_> {
    /// Drops a goal: its master and workers are stopped, its nodes cancelled and let go of the
    /// goal (so a new goal of the same name starts empty), its context, messages and row
    /// removed. Its branches and worktrees are kept (`board.worktrees` lists those). Says how many agents and nodes went.
    pub(crate) fn drop_goal(
        &self,
        tx: &Tx<'_>,
        project: &str,
        goal: &str,
    ) -> Result<(Value, Vec<Effect>)> {
        let project = self.project(project)?;
        if !tx.delete_deliverable(&project, goal)? {
            return Err(Error::refused(format!("there is no goal {goal}")));
        }
        let cards = nodes(tx, &project, goal)?;
        let mut effects = Vec::new();
        for run in tx.read().live_runs()? {
            // Stopped as `K` stops it: the reconciler records its end.
            if cards.iter().any(|card| card.id == run.node) {
                tx.set_run_paused(run.id, None)?;
                effects.push(Effect::Stop { dir: run.dir });
            }
        }
        for mut card in cards.clone() {
            // A done node stays done; any other is removed.
            let _ = card.node_go(NodeAction::Cancel, Actor::User, true, self.now);
            card.deliverable = None;
            tx.withdraw_questions(card.id)?;
            tx.save_card(&card)?;
        }
        tx.forget_goal(&project, goal)?;
        // A new goal of the same name is not approved at once unless it is made so.
        tx.delete_setting(&format!("{}{}:{goal}", crate::screens::AT_ONCE, project.0))?;
        tx.delete_setting(&format!("{REVIEW_ALL}{}:{goal}", project.0))?;
        // The plan node is not work: the goals list counts the others, and so does this.
        let work = cards
            .iter()
            .filter(|card| card.kind != NodeKind::Plan && card.node != NodeStatus::Removed)
            .count();
        let said = json!({"goal": goal, "agents": effects.len(), "nodes": work});
        tx.log(self.now, "deliverable.removed", None, None, &said)?;
        Ok((said, effects))
    }

    pub(crate) fn goal_exists(&self, tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<()> {
        if tx
            .read()
            .deliverables(project)?
            .iter()
            .any(|row| row.slug == goal)
        {
            Ok(())
        } else {
            Err(Error::refused(format!("there is no goal {goal}")))
        }
    }

    fn run_of_goal(&self, tx: &Tx<'_>, run: Option<i64>, goal: &str) -> Result<()> {
        let Some(run) = run else { return Ok(()) };
        let row = tx
            .read()
            .run(run)?
            .ok_or_else(|| Error::refused(format!("there is no run {run}")))?;
        let card = tx.read().card(row.node)?;
        if card.and_then(|card| card.deliverable).as_deref() != Some(goal) {
            return Err(Error::refused(format!("run {run} is not of goal {goal}")));
        }
        Ok(())
    }

    /// A goal command whose effects nobody applies: one that has none.
    pub(crate) fn goal_command(&self, tx: &Tx<'_>, command: GoalCommand) -> Result<Value> {
        let (said, effects) = self.goal_act(tx, command)?;
        debug_assert!(
            effects.is_empty(),
            "the effects of a goal command were dropped"
        );
        Ok(said)
    }

    /// A goal command, with what is to be done through agents' hosts once it is committed.
    pub(crate) fn goal_act(
        &self,
        tx: &Tx<'_>,
        command: GoalCommand,
    ) -> Result<(Value, Vec<Effect>)> {
        let mut effects = Vec::new();
        let said = self.goal_said(tx, command, &mut effects)?;
        Ok((said, effects))
    }

    fn goal_said(
        &self,
        tx: &Tx<'_>,
        command: GoalCommand,
        effects: &mut Vec<Effect>,
    ) -> Result<Value> {
        match command {
            GoalCommand::Goal { project, goal } => {
                let project = self.project(&project)?;
                self.goal_exists(tx, &project, &goal)?;
                let all = nodes(tx, &project, &goal)?;
                let read = tx.read();
                let completed = read.goal_completed(&project, &goal)?;
                let master = crate::master::master_json(tx, &project, &goal)?;
                let accepts = Accepts::read(tx)?;
                // Nodes in review that the master accepts: they do not need the user.
                let mut masters = Vec::new();
                let mut shown: Vec<Value> = Vec::with_capacity(all.len());
                for card in &all {
                    let mut value = card_json(card);
                    value["shown"] = json!(Shown::of(card.node, ready(card, &all)).as_str());
                    if let Some(why) = self.reviewer_why(tx, &accepts, &master, card)? {
                        if why.is_none() && card.node == NodeStatus::NeedsReview {
                            masters.push(card.id);
                        }
                        value["reviewer"] = json!(if why.is_some() { "user" } else { "master" });
                        value["reviewer_why"] = json!(why);
                    }
                    shown.push(value);
                }
                let context: Vec<Value> = read
                    .context(&project, &goal)?
                    .into_iter()
                    .map(|item| {
                        json!({"id": item.id, "kind": item.kind.as_str(), "title": item.title,
                               "body": item.body, "at_ms": item.at_ms})
                    })
                    .collect();
                let messages: Vec<Value> = read
                    .messages(&project, &goal)?
                    .into_iter()
                    .map(|message| {
                        json!({"id": message.id, "from_run": message.from_run,
                               "to_run": message.to_run, "body": message.body,
                               "at_ms": message.at_ms, "delivered_ms": message.delivered_ms})
                    })
                    .collect();
                // A master past its restarts leaves the goal to the user.
                let status = match goal_status(completed.is_some(), &all, &masters) {
                    node::GoalStatus::Done => node::GoalStatus::Done,
                    _ if master["needs_you"] == true => node::GoalStatus::NeedsYou,
                    status => status,
                };
                Ok(json!({
                    "goal": goal,
                    "status": status.as_str(),
                    "completed_ms": completed,
                    "nodes": shown,
                    "context": context,
                    "messages": messages,
                    "master": master,
                    "review_all": reviews_all(tx, &project, &goal)?,
                }))
            }
            GoalCommand::AddNode {
                project,
                goal,
                title,
                detail,
                kind,
                needs,
            } => {
                let project = self.project(&project)?;
                self.goal_exists(tx, &project, &goal)?;
                text("the title", &title, 200)?;
                let kind = match kind.as_deref() {
                    None => NodeKind::Work,
                    Some(name) => NodeKind::parse(name)
                        .ok_or_else(|| Error::refused(format!("there is no node kind {name}")))?,
                };
                let siblings = nodes(tx, &project, &goal)?;
                if let Some(stranger) = needs
                    .iter()
                    .find(|need| !siblings.iter().any(|node| node.id == **need))
                {
                    return Err(Error::refused(format!(
                        "node #{} is not of goal {goal}",
                        stranger.0
                    )));
                }
                let mut card = tx.new_card(&project, &title, &detail, self.now)?;
                card.deliverable = Some(goal.clone());
                card.kind = kind;
                card.user_review = reviews_all(tx, &project, &goal)?;
                tx.save_card(&card)?;
                set_needs(tx, &card, &needs)?;
                let card = tx
                    .read()
                    .card(card.id)?
                    .ok_or_else(|| Error::refused("the node just made is gone"))?;
                tx.log(
                    self.now,
                    "node.added",
                    None,
                    Some(card.id),
                    &json!({"goal": goal}),
                )?;
                Ok(json!({ "node": card_json(&card) }))
            }
            GoalCommand::AddContext {
                project,
                goal,
                kind,
                title,
                body,
            } => {
                let project = self.project(&project)?;
                self.goal_exists(tx, &project, &goal)?;
                text("the title", &title, 200)?;
                text("the body", &body, LONG)?;
                let kind = AttachmentKind::parse(&kind)
                    .ok_or_else(|| Error::refused(format!("there is no context kind {kind}")))?;
                let id = tx.add_context(&project, &goal, kind, &title, &body, self.now)?;
                Ok(json!({ "id": id }))
            }
            GoalCommand::RemoveContext { id } => {
                if !tx.remove_context(id)? {
                    return Err(Error::refused(format!("there is no context item {id}")));
                }
                Ok(json!({}))
            }
            GoalCommand::Message {
                project,
                goal,
                from_run,
                to_run,
                body,
            } => {
                let project = self.project(&project)?;
                self.goal_exists(tx, &project, &goal)?;
                text("the message", &body, LONG)?;
                self.run_of_goal(tx, from_run, &goal)?;
                self.run_of_goal(tx, to_run, &goal)?;
                let id = tx.add_message(&NewMessage {
                    project: project.clone(),
                    task: goal.clone(),
                    from_run,
                    to_run,
                    body,
                    at_ms: self.now,
                })?;
                tx.log(
                    self.now,
                    node::events::MESSAGE,
                    None,
                    None,
                    &json!({"goal": goal, "message": id, "from_run": from_run, "to_run": to_run}),
                )?;
                Ok(json!({ "id": id }))
            }
            GoalCommand::NodeAction {
                node,
                action,
                by,
                note,
            } => {
                let action = action_named(&action)?;
                // Holding the master is M53's: until then it is never held.
                let (actor, kind) = match by.as_str() {
                    "user" => (Actor::User, node::events::USER_ACTION),
                    "master" => (Actor::Master { held: false }, node::events::DECISION),
                    other => {
                        return Err(Error::refused(format!(
                            "a node is acted on by the user or the master, not {other}"
                        )));
                    }
                };
                if let Some(note) = &note {
                    text("the note", note, LONG)?;
                }
                if matches!(actor, Actor::Master { .. }) && note.is_none() {
                    return Err(Error::refused("the master gives its reason as the note"));
                }
                let mut card = tx
                    .read()
                    .card(node)?
                    .ok_or_else(|| Error::refused(format!("there is no node {}", node.0)))?;
                if action == NodeAction::Cancel && card.kind == NodeKind::Plan {
                    return Err(Error::refused(
                        "the plan's node holds the goal's plan: drop the goal to be rid of it",
                    ));
                }
                if action == NodeAction::Accept
                    && matches!(actor, Actor::Master { .. })
                    && self
                        .users_to_accept(tx, &Accepts::read(tx)?, &card)?
                        .is_some()
                {
                    return Err(Error::refused("the user accepts this node, not the master"));
                }
                let all = match &card.deliverable {
                    Some(goal) => nodes(tx, &card.project, goal)?,
                    None => vec![card.clone()],
                };
                // The user's retry stops the node's worker if it is still there (see
                // `stop_for_retry`); the master's own retry is `retry_node`.
                let stopped = if action == NodeAction::Retry && actor == Actor::User {
                    stop_for_retry(tx, &mut card, self.now)?
                } else {
                    None
                };
                let from = card.node;
                // Accepting a master's node merges it first; a conflict blocks it (M54).
                let (action, actor) = match action {
                    NodeAction::Accept if card.node == NodeStatus::NeedsReview => {
                        match self.accepting(tx, &card)? {
                            NodeAction::Accept => (action, actor),
                            other => (other, Actor::Engine),
                        }
                    }
                    _ => (action, actor),
                };
                card.node_go(action, actor, ready(&card, &all), self.now)
                    .map_err(|error| Error::refused(error.to_string()))?;
                if action == NodeAction::SendBack {
                    card.review = note.clone();
                }
                // A retry has stopped its worker already.
                if from != NodeStatus::Done && stopped.is_none() {
                    effects.extend(stop_when_done(tx, &card)?);
                }
                tx.save_card(&card)?;
                // An accepted plan node is the approved graph: its nodes are made now.
                let made = if card.kind == NodeKind::Plan
                    && from == NodeStatus::NeedsReview
                    && card.node == NodeStatus::Done
                {
                    self.make_graph(tx, &card)?
                } else {
                    vec![]
                };
                tx.log(
                    self.now,
                    kind,
                    None,
                    Some(card.id),
                    &json!({"action": format!("{action:?}"), "from": from.as_str(),
                           "to": card.node.as_str(), "note": note,
                           "stopped": stopped.as_ref().map(|(run, _)| run)}),
                )?;
                effects.extend(stopped.map(|(_, effect)| effect));
                // A master waits at its prompt once it proposed: the plan the user sends back is
                // typed in to it, note and all (a live test, 2026-12-18: it sat idle).
                if card.kind == NodeKind::Plan
                    && action == NodeAction::SendBack
                    && actor == Actor::User
                    && let Some(master) = crate::master::live_master(tx, Some(&card))?
                {
                    let goal = card.deliverable.clone().unwrap_or_default();
                    let said = note
                        .as_deref()
                        .map(|note| format!(": {note}"))
                        .unwrap_or_default();
                    let id = tx.add_message(&NewMessage {
                        project: card.project.clone(),
                        task: goal.clone(),
                        from_run: None,
                        to_run: Some(master.id),
                        body: format!("The user sent your plan back{said}. Revise it and call submit_plan again."),
                        at_ms: self.now,
                    })?;
                    tx.log(
                        self.now,
                        node::events::MESSAGE,
                        None,
                        Some(card.id),
                        &json!({"goal": goal, "message": id, "from_run": null, "to_run": master.id}),
                    )?;
                    effects.push(Effect::Deliver(id));
                }
                Ok(
                    json!({ "node": card_json(&card), "made": made.iter().map(|id| id.0).collect::<Vec<_>>() }),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use board_store::Store;

    use crate::{Engine, Timing};

    use super::*;

    fn ok(engine: &Engine, tool: &str, args: Value) -> Value {
        engine
            .call(tool, args)
            .unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    #[test]
    fn a_goal_with_context_a_graph_and_messages_is_built_through_the_engine() {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| 1_000),
            Timing::default(),
        );
        let p = json!("/p");
        ok(
            &engine,
            "board.set_deliverable",
            json!({"project": p, "deliverable": {"title": "Auth", "slug": "auth"}}),
        );
        ok(
            &engine,
            "board.add_context",
            json!({"project": p, "goal": "auth", "kind": "text", "title": "Note",
                   "body": "use JWT"}),
        );
        let node = |title: &str, needs: Value| {
            ok(
                &engine,
                "board.add_node",
                json!({"project": p, "goal": "auth", "title": title, "needs": needs}),
            )["node"]["id"]
                .as_i64()
                .unwrap()
        };
        let a = node("Model", json!([]));
        let b = node("Store", json!([a]));
        let c = node("Login", json!([b]));
        let cycle = engine
            .call("board.set_needs", json!({"card_id": a, "needs": [c]}))
            .unwrap_err();
        assert!(cycle.contains("wait for itself"), "{cycle}");
        ok(
            &engine,
            "board.message",
            json!({"project": p, "goal": "auth", "body": "Keep sessions short"}),
        );

        let goal = ok(&engine, "board.goal", json!({"project": p, "goal": "auth"}));
        assert_eq!(goal["status"], "running", "{goal}");
        let shown: Vec<&str> = goal["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["shown"].as_str().unwrap())
            .collect();
        assert_eq!(shown, ["ready", "pending", "pending"]);
        assert_eq!(goal["context"][0]["body"], "use JWT");
        assert_eq!(goal["messages"][0]["body"], "Keep sessions short");

        // The master may not act without a reason, and a pending node cannot start.
        let silent = engine
            .call(
                "board.node_action",
                json!({"node": a, "action": "start", "by": "master"}),
            )
            .unwrap_err();
        assert!(silent.contains("reason"), "{silent}");
        let early = engine
            .call(
                "board.node_action",
                json!({"node": b, "action": "start", "by": "user"}),
            )
            .unwrap_err();
        assert!(early.contains("waits on"), "{early}");
        let started = ok(
            &engine,
            "board.node_action",
            json!({"node": a, "action": "start", "by": "master", "note": "first"}),
        );
        assert_eq!(started["node"]["node"], "running");
    }
}
