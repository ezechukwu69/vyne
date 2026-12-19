//! What the board's screens in the editor read and do (M56): the list of goals, a goal with its
//! laid out graph, timeline and peeks, a new goal with its master, the user's messages, and the
//! user's actions on runs and on orphaned hosts. All are the user's, never an agent's.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use board_core::layout::{LayoutNode, Part, layout};
use board_core::node::{self, Actor, NodeAction, NodeKind, NodeStatus};
use board_core::{CardId, Deliverable, PlanOutput, ProjectId, slug_of};
use board_host::Client;
use board_store::{EventRow, NewMessage, NewRun, RunRow, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::goals::{GoalCommand, nodes};
use crate::master::{MASTER, MasterStart, edges, plan_node};
use crate::swarm::{Effect, live_run};
use crate::{Command, Context, Engine, Error, Result};

/// The setting that makes a goal's plan approved as soon as its master proposes it.
pub(crate) const AT_ONCE: &str = "at_once:";
/// The setting that hides an ended run from the Agents screen.
const DISMISSED: &str = "dismissed_run:";
/// How many entries a goal's timeline shows, and how far back it looks for them.
const TIMELINE: usize = 60;
const TIMELINE_SCAN: usize = 4000;
/// How many major actions and messages a goal's chat shows.
const CHAT: usize = 100;
/// How many rows of a live run's screen the Goal screen peeks at.
const PEEK_ROWS: usize = 4;

/// A context item of a new goal.
#[derive(Clone, Debug, Deserialize)]
pub struct NewContext {
    pub kind: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "tool", content = "args")]
pub enum ScreenCommand {
    /// Every goal with its counts, and the agents running and what needs the user, in all.
    #[serde(rename = "board.goals")]
    Goals {},
    /// A goal as its screen shows it: `board.goal`, its runs with peeks, the graph laid out, and
    /// the timeline, newest first.
    #[serde(rename = "board.goal_view")]
    GoalView {
        project: String,
        goal: String,
        /// The size of the window the peeks are shown in; 120 by 40 when not said.
        cols: Option<u16>,
        rows: Option<u16>,
        /// How wide the text graph draws a node, so that it fits the panel it is shown in;
        /// `NODE_WIDTH` when not said.
        node_width: Option<u16>,
    },
    /// The chat with the goal's master: what it said since `from` in its transcript (`session`
    /// is the one `from` is of), the user's messages to it, and the goal's major actions.
    #[serde(rename = "board.goal_chat")]
    GoalChat {
        project: String,
        goal: String,
        session: Option<String>,
        from: Option<u64>,
    },
    /// Makes a goal from the New goal form and starts its master.
    #[serde(rename = "board.new_goal")]
    NewGoal {
        project: String,
        title: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        context: Vec<NewContext>,
        /// The master's agent kind; the default is `claude-code`.
        agent: Option<String>,
        model: Option<String>,
        /// Approve the master's plan as soon as it is proposed.
        #[serde(default)]
        at_once: bool,
        /// The branch the goal's branch starts from; none is the project's default branch.
        base: Option<String>,
        /// Mark every node the goal gets for the user's review.
        #[serde(default)]
        review_all: bool,
    },
    /// The user marks a node for their review, or lets the master accept it: a node of the goal,
    /// item N of its proposed plan as -N, or, with no node, every unfinished one and those to
    /// come. No agent has this tool.
    #[serde(rename = "board.mark_review")]
    MarkReview {
        project: String,
        goal: String,
        node: Option<i64>,
        on: bool,
    },
    /// The branches a new goal of the project can start from, and the default one; `git`
    /// false where the project is not a git repository.
    #[serde(rename = "board.branches")]
    Branches { project: String },
    /// The worktrees nothing needs any more, of every project, with what each holds.
    #[serde(rename = "board.worktrees")]
    Worktrees {},
    /// Removes the leftover worktrees at these paths; one that holds work is kept.
    #[serde(rename = "board.remove_worktrees")]
    RemoveWorktrees { paths: Vec<String> },
    /// The user's message to a run of the goal, the master when none is named.
    #[serde(rename = "board.say")]
    Say {
        project: String,
        goal: String,
        to_run: Option<i64>,
        body: String,
    },
    /// The user pauses, resumes, stops, restarts or dismisses a run.
    #[serde(rename = "board.run_action")]
    RunAction { run: i64, action: String },
    /// Every run with its node and goal, and the hosts with no run (orphans).
    #[serde(rename = "board.agents")]
    Agents {
        cols: Option<u16>,
        rows: Option<u16>,
    },
    /// The user adopts an orphaned host onto a node of its own, or kills it.
    #[serde(rename = "board.orphan")]
    Orphan { dir: String, action: String },
    /// The user changes a node's title or detail.
    /// The user answers the question a node's worker asked (`ask_user`).
    #[serde(rename = "board.answer_node")]
    AnswerNode { node: CardId, answer: String },
    /// Claude Code's Remote Control of the goal's master, on or off. No agent has this tool.
    #[serde(rename = "board.remote_control")]
    RemoteControl {
        project: String,
        goal: String,
        on: bool,
    },
    #[serde(rename = "board.edit_node")]
    EditNode {
        node: CardId,
        title: Option<String>,
        detail: Option<String>,
        user_review: Option<bool>,
    },
}

impl ScreenCommand {
    pub(crate) const TOOLS: [&'static str; 15] = [
        "board.answer_node",
        "board.branches",
        "board.edit_node",
        "board.goal_chat",
        "board.goals",
        "board.goal_view",
        "board.mark_review",
        "board.new_goal",
        "board.remote_control",
        "board.say",
        "board.run_action",
        "board.agents",
        "board.orphan",
        "board.remove_worktrees",
        "board.worktrees",
    ];
}

/// How what a master is told when it starts begins.
const MASTER_TASK: &str = "You are the master agent of the goal";

/// What a master is told when it starts.
pub(crate) fn master_prompt(goal: &str) -> String {
    format!(
        "{MASTER_TASK} {goal}. Call sync_start, then get_context: it holds \
         the goal, its description, its context and the user's messages under `master`. Plan the work as a graph of nodes with \
         submit_plan, small enough for one worker each, with what each needs. Once the user \
         approves it, the board starts workers on ready nodes; follow them with wait_events and \
         swarm_state, and answer and steer them. You accept each finished node (accept_node \
         merges it) or send it back: accept only after checking the work itself, its changes and \
         its tests, not the worker's word. A node marked user_review waits for the user instead, \
         and your verdict is a recommendation; you cannot take a mark off. Nothing else stops \
         for the user once the plan is approved, so set user_review on the node before any step \
         that leaves this machine or cannot be undone: a push, a deploy, a migration, deleting \
         data. Where no node comes before such a step, add one that prepares and shows what will \
         be done. Revise the graph \
         when you learn more, escalate what only the user can decide, and call complete_goal \
         when the goal is met. Say why for every decision."
    )
}

impl Context<'_> {
    /// Every goal with its counts.
    fn goals(&self, tx: &Tx<'_>) -> Result<Value> {
        let read = tx.read();
        let mut goals = Vec::new();
        let mut need_you = 0;
        let live = read.live_runs()?;
        for row in read.all_deliverables()? {
            let picture = self.goal_command(
                tx,
                GoalCommand::Goal {
                    project: row.project.0.clone(),
                    goal: row.slug.clone(),
                },
            )?;
            let title = serde_json::from_str::<Deliverable>(&row.data)
                .map(|d| d.title)
                .unwrap_or_else(|_| row.slug.clone());
            let shown = |word: &str| {
                picture["nodes"]
                    .as_array()
                    .map_or(0, |all| all.iter().filter(|n| n["shown"] == word).count())
            };
            // The plan node is not work: done and running count the goal's other nodes.
            let work = |word: &str| {
                picture["nodes"].as_array().map_or(0, |all| {
                    all.iter()
                        .filter(|n| n["kind"] != "plan" && n["shown"] == word)
                        .count()
                })
            };
            let total = picture["nodes"].as_array().map_or(0, |all| {
                all.iter()
                    .filter(|n| n["kind"] != "plan" && n["shown"] != "removed")
                    .count()
            });
            // As the goal's screen names them: a failed node waits for r too.
            // Work in review waits for the user only where the master does not accept it.
            let to_review = picture["nodes"].as_array().map_or(0, |all| {
                all.iter()
                    .filter(|n| n["shown"] == "needs_review" && n["reviewer"] != "master")
                    .count()
            });
            let needs = shown("blocked")
                + to_review
                + shown("failed")
                + usize::from(picture["master"]["needs_you"] == true);
            need_you += needs;
            // A goal with no master yet waits for the user to start one (R).
            let status = if picture["status"] == "planning" && picture["master"].is_null() {
                json!("waiting")
            } else {
                picture["status"].clone()
            };
            // Its live runs, for the engine to peek outside the lock (an agent at a dialog).
            let cards = nodes(tx, &row.project, &row.slug)?;
            let runs: Vec<Value> = live
                .iter()
                .filter_map(|run| {
                    let card = cards.iter().find(|card| card.id == run.node)?;
                    Some(json!({
                        "state": run.state.as_str(),
                        "dir": crate::runs::near(self.remotes, run),
                        "live": crate::runs::live_of(run, Some(card.node), self.now).as_str(),
                    }))
                })
                .collect();
            goals.push(json!({
                "project": row.project.0, "goal": row.slug, "title": title,
                "status": status, "nodes": total, "done": work("done"),
                "running": work("running"), "need_you": needs,
                "master": picture["master"]["run"], "updated_ms": row.updated_ms,
                "agents": runs.len(), "runs": runs,
            }));
        }
        let masters = live.iter().filter(|run| run.role == MASTER).count();
        Ok(json!({
            "goals": goals, "masters": masters, "workers": live.len() - masters,
            "need_you": need_you,
        }))
    }

    /// A goal as its screen shows it, without the peeks (which are read outside the lock).
    fn goal_view(
        &self,
        tx: &Tx<'_>,
        project: &str,
        goal: &str,
        node_width: usize,
    ) -> Result<Value> {
        let project = self.project(project)?;
        let mut picture = self.goal_picture(tx, &project, goal)?;
        let all = nodes(tx, &project, goal)?;
        let plan = plan_node(tx, &project, goal)?;
        // Each node as the layout takes it: id, title, needs, done.
        let mut drawn: Vec<(i64, String, Vec<i64>, bool)> = all
            .iter()
            .filter(|card| card.kind != NodeKind::Plan && card.node != NodeStatus::Removed)
            .map(|card| {
                // A removed node is not drawn (the timeline keeps it), nor an edge to it.
                let removed = |id: &CardId| {
                    all.iter()
                        .any(|other| other.id == *id && other.node == NodeStatus::Removed)
                };
                let needs = card
                    .needs
                    .iter()
                    .filter(|need| !removed(need))
                    .map(|need| need.0)
                    .collect();
                (
                    card.id.0,
                    card.title.clone(),
                    needs,
                    card.node == NodeStatus::Done,
                )
            })
            .collect();
        // A plan waiting for the user, before it has nodes, is drawn as its graph would be: item
        // `at` is id -(at+1), so it is never a card's id.
        let mut proposed = Vec::new();
        if drawn.is_empty()
            && let Some(card) = plan
                .as_ref()
                .filter(|card| card.node == NodeStatus::NeedsReview)
            && let Some(Ok(output)) = card
                .handoff
                .as_deref()
                .map(serde_json::from_str::<PlanOutput>)
            && let Ok(needs) = edges(&output)
        {
            let id = |at: usize| -(at as i64 + 1);
            let accepts = crate::swarm::Accepts::read(tx)?;
            let all_reviewed = crate::swarm::reviews_all(tx, &project, goal)?;
            for (at, item) in output.items.iter().enumerate() {
                let wanted: Vec<i64> = needs[at].iter().map(|need| id(*need)).collect();
                // Who will accept it, said before the plan is approved.
                let mut node = board_core::Card::new(
                    CardId(id(at)),
                    project.clone(),
                    &item.title,
                    &crate::master::with_files("", &item.files),
                    self.now,
                );
                node.user_review = item.user_review.unwrap_or(all_reviewed);
                let why = self.users_to_accept(tx, &accepts, &node)?;
                proposed.push(json!({
                    "id": id(at), "title": item.title, "needs": wanted, "shown": "pending",
                    "proposed": true, "detail": item.detail, "files": item.files,
                    "tags": item.tags, "agent": item.agent, "model": item.model,
                    "user_review": node.user_review,
                    "reviewer": if why.is_some() { "user" } else { "master" },
                    "reviewer_why": why,
                }));
                drawn.push((id(at), item.title.clone(), wanted, false));
            }
        }
        let laid = layout(
            &drawn
                .iter()
                .map(|(id, _, needs, done)| LayoutNode {
                    id: *id,
                    needs: needs.clone(),
                    done: *done,
                })
                .collect::<Vec<_>>(),
        );
        let lines: Vec<Value> = laid
            .draw(node_width, |id, line| match line {
                0 => drawn
                    .iter()
                    .find(|node| node.0 == id)
                    .map(|node| format!("   {}", node.1))
                    .unwrap_or_default(),
                _ => String::new(),
            })
            .into_iter()
            .map(|spans| {
                json!(
                    spans
                        .into_iter()
                        .map(|span| match span.part {
                            Part::Blank => json!([span.text, "blank", 0, 0]),
                            Part::Edge { solid } =>
                                json!([span.text, if solid { "edge" } else { "dashed" }, 0, 0]),
                            Part::Node { id, line } => json!([span.text, "node", id, line]),
                        })
                        .collect::<Vec<_>>()
                )
            })
            .collect();
        let around: Value = laid
            .around
            .iter()
            .map(|(id, around)| {
                (
                    id.to_string(),
                    json!({"needs": around.needs, "needed_by": around.needed_by,
                           "up": around.up, "down": around.down}),
                )
            })
            .collect::<serde_json::Map<_, _>>()
            .into();
        // Edges whole, through the slots they cross, for the window's drawing.
        let paths: Vec<Value> = laid
            .paths
            .iter()
            .map(|path| json!({"from": path.from, "to": path.to, "solid": path.solid, "via": path.via}))
            .collect();
        picture["layout"] = json!({
            "lines": lines, "node_width": node_width.max(board_core::layout::NODE_WIDTH_MIN), "order": laid.order(), "around": around, "layers": laid.layers,
            "slots": laid.slots, "paths": paths,
        });
        picture["timeline"] = json!(self.timeline(tx, &all, goal, TIMELINE, |_| true)?);
        // Each run's node's latest step, for the agents' overview: what it is doing now.
        let read = tx.read();
        for run in picture["runs"].as_array_mut().into_iter().flatten() {
            let node = CardId(run["node"].as_i64().unwrap_or(0));
            if let Some(step) = read.steps(node)?.into_iter().max_by_key(|step| step.id.0) {
                run["step"] = json!(step.title);
                run["step_ago_s"] = json!(self.now.saturating_sub(step.at_ms) / 1000);
            }
        }
        // Which of the screen's panels the user shows (`T` and a letter), kept by the board.
        picture["panels"] = json!(
            read.setting(crate::GOAL_PANELS)?
                .unwrap_or_else(|| crate::ALL_PANELS.to_owned())
        );
        picture["proposed"] = json!(proposed);
        picture["plan"] = json!(plan.map(|card| json!({
            "id": card.id.0, "status": card.node.as_str(), "proposal": card.handoff,
        })));
        picture["branch"] = json!(board_git::goal_branch(goal));
        picture["base"] = json!(crate::goals::goal_base(tx, &project, goal)?);
        Ok(picture)
    }

    /// The goal's events and the master's decisions, the newest first: `most` of those `wanted`.
    fn timeline(
        &self,
        tx: &Tx<'_>,
        all: &[board_core::Card],
        goal: &str,
        most: usize,
        wanted: impl Fn(&EventRow) -> bool,
    ) -> Result<Vec<Value>> {
        let ids: BTreeSet<CardId> = all.iter().map(|card| card.id).collect();
        let read = tx.read();
        let mut before = i64::MAX;
        let mut seen = 0;
        let mut found = Vec::new();
        // A step's event holds only its id: its words and who reported it come from the step.
        let mut steps: std::collections::BTreeMap<CardId, Vec<board_core::Step>> =
            std::collections::BTreeMap::new();
        while found.len() < most && seen < TIMELINE_SCAN {
            let batch = read.events_back(before, 500)?;
            let Some(last) = batch.last() else { break };
            before = last.id;
            seen += batch.len();
            for event in batch {
                let mine = event.card.is_some_and(|card| ids.contains(&card))
                    || event.data["goal"] == goal;
                if mine && wanted(&event) {
                    let mut data = event.data.clone();
                    if event.kind == "step.reported"
                        && let Some(card) = event.card
                    {
                        if let std::collections::btree_map::Entry::Vacant(e) = steps.entry(card) {
                            e.insert(read.steps(card)?);
                        }
                        if let Some(step) = steps[&card]
                            .iter()
                            .find(|step| Some(step.id.0) == data["id"].as_i64())
                        {
                            data["title"] = json!(step.title);
                            data["status"] = json!(step.status);
                            data["agent"] =
                                json!(read.session(step.session)?.map(|session| session.agent));
                        }
                    }
                    found.push(
                        json!({"id": event.id, "at_ms": event.at_ms, "kind": event.kind,
                        "node": event.card.map(|card| card.0), "data": data,
                        "ago_s": self.now.saturating_sub(event.at_ms) / 1000}),
                    );
                    if found.len() >= most {
                        break;
                    }
                }
            }
        }
        Ok(found)
    }

    /// The goal's master, live or the last one, with what the chat shows beside its own words:
    /// the user's messages to the goal's masters and the major actions, oldest first.
    fn goal_chat(&self, tx: &Tx<'_>, project: &str, goal: &str) -> Result<(Option<RunRow>, Value)> {
        let project = self.project(project)?;
        self.goal_exists(tx, &project, goal)?;
        let read = tx.read();
        let all = nodes(tx, &project, goal)?;
        let masters = match plan_node(tx, &project, goal)? {
            Some(plan) => crate::master::master_runs(tx, plan.id)?,
            None => Vec::new(),
        };
        let mut messages: Vec<Value> = read
            .messages(&project, goal)?
            .into_iter()
            .rev()
            .filter(|row| {
                row.from_run.is_none() && masters.iter().any(|run| Some(run.id) == row.to_run)
            })
            .take(CHAT)
            .map(|row| {
                json!({"id": row.id, "at_ms": row.at_ms, "text": row.body,
                       "delivered": row.delivered_ms.is_some()})
            })
            .collect();
        messages.reverse();
        let mut actions = self.timeline(tx, &all, goal, CHAT, major)?;
        actions.reverse();
        // An end's event holds no words, nor does a question's: the worker's own are beside it.
        for action in &mut actions {
            let Some(node) = action["node"].as_i64().map(CardId) else {
                continue;
            };
            if let Some(card) = all.iter().find(|card| card.id == node) {
                action["title"] = json!(card.title);
            }
            let at = action["at_ms"].as_u64();
            let text = match action["kind"].as_str() {
                Some("card.completed" | "card.failed") => read
                    .steps(node)?
                    .into_iter()
                    .find(|step| {
                        Some(step.at_ms) == at && matches!(&*step.title, "Completed" | "Failed")
                    })
                    .map(|step| step.detail),
                Some("card.asked") => read
                    .questions(node)?
                    .into_iter()
                    .find(|question| Some(question.asked_ms) == at)
                    .map(|question| question.text),
                _ => None,
            };
            action["text"] = json!(text);
        }
        let run = masters.into_iter().max_by_key(|run| run.id);
        Ok((run, json!({"messages": messages, "actions": actions})))
    }

    /// Stores the user's message to a run, and says whether to type it in now.
    fn say(
        &self,
        tx: &Tx<'_>,
        project: &str,
        goal: &str,
        to_run: Option<i64>,
        body: &str,
    ) -> Result<(Value, Vec<Effect>)> {
        let project = self.project(project)?;
        self.goal_exists(tx, &project, goal)?;
        if body.trim().is_empty() || body.len() > 64 * 1024 {
            return Err(Error::refused("a message is 1 byte to 64 KiB"));
        }
        let run = match to_run {
            Some(id) => tx
                .read()
                .run(id)?
                .ok_or_else(|| Error::refused(format!("there is no run {id}")))?,
            None => {
                let plan = plan_node(tx, &project, goal)?;
                crate::master::live_master(tx, plan.as_ref())?.ok_or_else(|| {
                    Error::refused(format!("goal {goal} has no master running to message"))
                })?
            }
        };
        let id = tx.add_message(&NewMessage {
            project: project.clone(),
            task: goal.to_owned(),
            from_run: None,
            to_run: Some(run.id),
            body: body.to_owned(),
            at_ms: self.now,
        })?;
        tx.log(
            self.now,
            node::events::MESSAGE,
            None,
            Some(run.node),
            &json!({"goal": goal, "message": id, "from_run": null, "to_run": run.id}),
        )?;
        let effects = if run.state.is_live() {
            vec![Effect::Deliver(id)]
        } else {
            vec![]
        };
        Ok((json!({"id": id, "to_run": run.id}), effects))
    }

    /// The user's answer to a node's open question: the question is closed, the node runs on,
    /// and its worker is told, as the master's `answer_worker` tells it.
    fn answer_node(&self, tx: &Tx<'_>, node: CardId, answer: &str) -> Result<(Value, Vec<Effect>)> {
        if answer.trim().is_empty() || answer.len() > 64 * 1024 {
            return Err(Error::refused("an answer is 1 byte to 64 KiB"));
        }
        let mut card = tx
            .read()
            .card(node)?
            .ok_or_else(|| Error::refused(format!("there is no node {}", node.0)))?;
        if !tx.answer_question(card.id, answer, self.now)? {
            return Err(Error::refused(format!("node #{} asked nothing", node.0)));
        }
        if card.node == NodeStatus::Blocked {
            let ready = match &card.deliverable {
                Some(goal) => crate::goals::ready(&card, &nodes(tx, &card.project, goal)?),
                None => true,
            };
            card.node_go(NodeAction::Answer, Actor::User, ready, self.now)
                .map_err(|error| Error::refused(error.to_string()))?;
            tx.save_card(&card)?;
        }
        let goal = card.deliverable.clone().unwrap_or_default();
        let to = live_run(tx, card.id)?;
        let id = tx.add_message(&NewMessage {
            project: card.project.clone(),
            task: goal.clone(),
            from_run: None,
            to_run: to.as_ref().map(|run| run.id),
            body: format!("Answer: {answer}"),
            at_ms: self.now,
        })?;
        tx.log(
            self.now,
            node::events::USER_ACTION,
            None,
            Some(card.id),
            &json!({"goal": goal, "action": "answer", "answer": answer, "message": id}),
        )?;
        let effects = to.map(|_| Effect::Deliver(id)).into_iter().collect();
        Ok((json!({"node": card.id.0, "message": id}), effects))
    }

    /// The user marks a node (or every node) for their review, or lets the master accept it.
    fn mark_review(
        &self,
        tx: &Tx<'_>,
        project: &str,
        goal: &str,
        node: Option<i64>,
        on: bool,
    ) -> Result<Value> {
        let project = self.project(project)?;
        self.goal_exists(tx, &project, goal)?;
        let finished =
            |card: &board_core::Card| matches!(card.node, NodeStatus::Done | NodeStatus::Removed);
        let plan = plan_node(tx, &project, goal)?;
        // The proposed plan's items are only in its text until it is approved.
        let mark_items = |item: Option<usize>| -> Result<bool> {
            let Some(mut plan) = plan
                .clone()
                .filter(|card| card.node == NodeStatus::NeedsReview)
            else {
                return Ok(false);
            };
            let Some(Ok(mut output)) = plan
                .handoff
                .as_deref()
                .map(serde_json::from_str::<PlanOutput>)
            else {
                return Ok(false);
            };
            let mut found = false;
            for (at, one) in output.items.iter_mut().enumerate() {
                if item.is_none_or(|item| item == at) {
                    one.user_review = Some(on);
                    found = true;
                }
            }
            plan.handoff =
                Some(serde_json::to_string(&output).map_err(|error| {
                    Error::refused(format!("the plan cannot be kept: {error}"))
                })?);
            tx.save_card(&plan)?;
            Ok(found)
        };
        let about = match node {
            Some(id) if id < 0 => {
                let at = usize::try_from(-(id + 1)).unwrap_or(usize::MAX);
                if !mark_items(Some(at))? {
                    return Err(Error::refused(format!("there is no proposed node {}", -id)));
                }
                plan.as_ref().map(|plan| plan.id)
            }
            Some(id) => {
                let mut card = nodes(tx, &project, goal)?
                    .into_iter()
                    .find(|card| card.id.0 == id && card.kind != NodeKind::Plan)
                    .ok_or_else(|| {
                        Error::refused(format!("node #{id} is not a node of goal {goal}"))
                    })?;
                if finished(&card) {
                    return Err(Error::refused(format!(
                        "node #{id} is {}: it is not reviewed any more",
                        card.node.as_str()
                    )));
                }
                self.set_review(tx, &mut card, on)?;
                Some(card.id)
            }
            None => {
                let key = format!("{}{}:{goal}", crate::swarm::REVIEW_ALL, project.0);
                if on {
                    tx.set_setting(&key, "1")?;
                } else {
                    tx.delete_setting(&key)?;
                }
                mark_items(None)?;
                for mut card in nodes(tx, &project, goal)? {
                    if card.kind != NodeKind::Plan && !finished(&card) {
                        self.set_review(tx, &mut card, on)?;
                    }
                }
                None
            }
        };
        tx.log(
            self.now,
            node::events::USER_ACTION,
            None,
            about,
            &json!({"goal": goal, "user_review": on, "every": node.is_none(),
                    "action": if on { "mark for my review" } else { "let the master accept" }}),
        )?;
        Ok(json!({"goal": goal, "node": node, "on": on}))
    }

    /// Sets a node's mark. Its change is a new time, so a master it is now left to is told.
    fn set_review(&self, tx: &Tx<'_>, card: &mut board_core::Card, on: bool) -> Result<()> {
        card.user_review = on;
        card.updated_ms = self.now;
        Ok(tx.save_card(card)?)
    }

    /// The user pauses, resumes, stops or dismisses a run. Restarting is the engine's.
    fn run_action(&self, tx: &Tx<'_>, run: &RunRow, action: &str) -> Result<Vec<Effect>> {
        let master = run.role == MASTER;
        let mut card = tx.read().card(run.node)?;
        let go =
            |card: &mut Option<board_core::Card>, action: NodeAction, actor: Actor| -> Result<()> {
                if !master && let Some(card) = card.as_mut() {
                    let ready = match &card.deliverable {
                        Some(goal) => crate::goals::ready(card, &nodes(tx, &card.project, goal)?),
                        None => true,
                    };
                    card.node_go(action, actor, ready, self.now)
                        .map_err(|error| Error::refused(error.to_string()))?;
                    tx.save_card(card)?;
                }
                Ok(())
            };
        let live = || {
            if run.state.is_live() {
                Ok(())
            } else {
                Err(Error::refused(format!("run {} is not running", run.id)))
            }
        };
        let effects = match action {
            "pause" => {
                live()?;
                go(&mut card, NodeAction::Pause, Actor::User)?;
                tx.set_run_paused(run.id, Some(self.now))?;
                vec![Effect::Signal {
                    dir: run.dir.clone(),
                    signal: "STOP",
                }]
            }
            "resume" => {
                live()?;
                go(&mut card, NodeAction::Resume, Actor::User)?;
                tx.set_run_paused(run.id, None)?;
                vec![Effect::Signal {
                    dir: run.dir.clone(),
                    signal: "CONT",
                }]
            }
            "stop" => {
                live()?;
                // A stopped worker's node fails, so nothing starts it again until the user
                // retries it; a stopped master holds its goal, so the beat does not restart it.
                if card.as_ref().is_some_and(|c| c.node == NodeStatus::Running) {
                    go(&mut card, NodeAction::Fail, Actor::Engine)?;
                }
                if master && let Some(card) = &card {
                    tx.set_held(
                        &card.project,
                        card.deliverable.as_deref().unwrap_or(""),
                        Some(self.now),
                    )?;
                }
                tx.set_run_paused(run.id, None)?;
                vec![Effect::Stop {
                    dir: run.dir.clone(),
                }]
            }
            "dismiss" => {
                if run.state.is_live() {
                    return Err(Error::refused("a running agent is stopped, not dismissed"));
                }
                tx.set_setting(&format!("{DISMISSED}{}", run.id), "1")?;
                vec![]
            }
            other => {
                return Err(Error::refused(format!(
                    "a run is paused, resumed, stopped, restarted or dismissed, not {other}"
                )));
            }
        };
        tx.log(
            self.now,
            node::events::USER_ACTION,
            None,
            Some(run.node),
            &json!({"run": run.id, "action": action,
                    "goal": card.as_ref().and_then(|card| card.deliverable.clone())}),
        )?;
        Ok(effects)
    }
}

/// Whether the last rows of an agent's screen are a dialog waiting for a key, as Claude Code's
/// trust and permission prompts end ("Enter to confirm · Esc to cancel"), or OpenCode's: its
/// permission prompt by its row of choices (its title is above the last rows), its question by
/// its key ("esc dismiss").
fn at_prompt(rows: &str) -> bool {
    let rows = rows.to_lowercase();
    rows.contains("enter to confirm")
        || rows.contains("esc to cancel")
        || rows.contains("esc dismiss")
        || (rows.contains("allow once") && rows.contains("allow always"))
}

/// Whether an event is one the chat with the master tells: what moved the goal on or stopped
/// it, and what was decided. Not each step, run or message, which the timeline has.
fn major(event: &EventRow) -> bool {
    match &*event.kind {
        // Told as the answer, message or question itself, or as what came of it.
        node::events::DECISION => !matches!(
            event.data["tool"].as_str(),
            Some("message_worker" | "escalate" | "submit_plan" | "complete_goal")
        ),
        "plan.submitted"
        | "plan.approved"
        | "plan.rejected"
        | "card.completed"
        | "card.failed"
        | "card.asked"
        | "node.merged"
        | "escalated"
        | "dispatch.failed"
        | "run.failed"
        | "goal.completed"
        | node::events::CONFLICT
        | node::events::NEW_WORK
        | node::events::USER_ACTION => true,
        _ => false,
    }
}

impl Engine {
    /// What the chat has in place of a master's words: the steps it reported, among the actions,
    /// and of a live one its status and the last rows of its screen.
    fn add_instead(&self, chat: &mut Value, run: &RunRow) -> Result<()> {
        let steps = self.lock().read().steps(run.node)?;
        if let Some(actions) = chat["actions"].as_array_mut() {
            // Below zero, as an event may have the same number.
            actions.extend(steps.iter().rev().take(CHAT).map(|step| {
                json!({"id": -step.id.0, "at_ms": step.at_ms, "kind": "step",
                       "title": crate::chat::clean(&step.title),
                       "text": crate::chat::clean(&step.detail)})
            }));
            actions.sort_by_key(|action| action["at_ms"].as_u64());
        }
        if run.state.is_live() {
            chat["report"] = json!(run.report.as_deref().map(crate::chat::clean));
            chat["screen"] = json!(
                self.peek
                    .as_ref()
                    .and_then(|peek| peek(Path::new(&run.dir), PEEK_ROWS, None))
                    .map(|rows| crate::chat::clean(&rows))
            );
        }
        Ok(())
    }

    /// The chat with a goal's master. Its transcript is read with no lock held.
    fn goal_chat(
        &self,
        project: &str,
        goal: &str,
        session: Option<&str>,
        from: Option<u64>,
    ) -> Result<Value> {
        let context = self.context_at((self.clock)());
        let (run, mut chat) = self
            .lock()
            .transaction(|tx| context.goal_chat(tx, project, goal))?;
        let mut own = run.as_ref().and_then(|run| run.resume.clone());
        let on = |own: Option<&str>| from.filter(|_| own.is_some() && own == session);
        let page = match &run {
            None => Err("no master has run yet"),
            Some(run) if run.agent == "opencode" => {
                crate::opencode::open(run, self.agent_home.as_deref()).and_then(|(db, its)| {
                    let page = crate::opencode::read(&db, &its, on(Some(&its)));
                    own = Some(its);
                    page.map_err(|_| "its session could not be read")
                })
            }
            Some(run) => crate::chat::open(run, self.agent_home.as_deref()).and_then(|mut file| {
                crate::chat::read(
                    &mut file,
                    own.as_deref().unwrap_or_default(),
                    on(own.as_deref()),
                )
                .map_err(|_| "its transcript could not be read")
            }),
        };
        chat["run"] = json!(run.as_ref().map(|run| run.id));
        // Why its live state is not known (OpenCode's host says so).
        if let Some(run) = run.as_ref().filter(|run| run.state.is_live())
            && let Ok(note) = std::fs::read_to_string(Path::new(&run.dir).join(board_host::NOTE))
        {
            chat["note"] = json!(crate::chat::clean(&note));
        }
        match page {
            Ok(mut page) => {
                let sent: BTreeSet<String> = chat["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message["text"].as_str())
                    .map(crate::chat::clean)
                    .collect();
                for entry in &mut page.entries {
                    // A message the chat shows as sent, or what the engine itself told it:
                    // it only says that a turn began.
                    let text = entry["text"].as_str().unwrap_or_default();
                    if entry["kind"] == "told"
                        && (sent.contains(text)
                            || text.starts_with(MASTER_TASK)
                            || text.starts_with(crate::master::TO_REVIEW))
                    {
                        entry["kind"] = json!("turn");
                        entry["text"] = json!("");
                    }
                }
                chat["fresh"] = json!(page.fresh);
                chat["session"] = json!(own);
                chat["from"] = json!(page.from);
                chat["to"] = json!(page.to);
                chat["more"] = json!(page.more);
                chat["entries"] = json!(page.entries);
            }
            Err(why) => {
                chat["why"] = json!(why);
                if let Some(run) = &run {
                    self.add_instead(&mut chat, run)?;
                }
            }
        }
        Ok(chat)
    }

    pub(crate) fn screen(&self, command: ScreenCommand) -> Result<Value> {
        let context = self.context_at((self.clock)());
        match command {
            ScreenCommand::Goals {} => {
                let mut goals = self.lock().transaction(|tx| context.goals(tx))?;
                self.add_prompts(&mut goals);
                Ok(goals)
            }
            ScreenCommand::GoalView {
                project,
                goal,
                cols,
                rows,
                node_width,
            } => {
                let width = node_width.map_or(board_core::layout::NODE_WIDTH, usize::from);
                let mut view = self
                    .lock()
                    .transaction(|tx| context.goal_view(tx, &project, &goal, width))?;
                self.add_peeks(&mut view["runs"], cols.zip(rows));
                view["remote"] = self.remote_json(&project, &goal)?;
                Ok(view)
            }
            ScreenCommand::GoalChat {
                project,
                goal,
                session,
                from,
            } => self.goal_chat(&project, &goal, session.as_deref(), from),
            ScreenCommand::NewGoal {
                project,
                title,
                description,
                context: items,
                agent,
                model,
                at_once,
                base,
                review_all,
            } => self.new_goal(
                &project,
                &title,
                &description,
                &items,
                agent.as_deref().unwrap_or("claude-code"),
                model,
                at_once,
                base,
                review_all,
            ),
            ScreenCommand::RemoteControl { project, goal, on } => {
                self.remote_control(&project, &goal, on)
            }
            ScreenCommand::MarkReview {
                project,
                goal,
                node,
                on,
            } => self
                .lock()
                .transaction(|tx| context.mark_review(tx, &project, &goal, node, on)),
            ScreenCommand::Branches { project } => {
                let root = self
                    .registered_root(&project)
                    .unwrap_or_else(|| project.clone().into());
                let found = board_git::default_branch(&root)
                    .and_then(|default| Ok((default, board_git::branches(&root)?)));
                Ok(match found {
                    Ok((default, branches)) => {
                        json!({"git": true, "default": default, "branches": branches})
                    }
                    Err(_) => json!({"git": false, "default": null, "branches": []}),
                })
            }
            ScreenCommand::Worktrees {} => self.list_worktrees(),
            ScreenCommand::RemoveWorktrees { paths } => self.remove_worktrees(&paths),
            ScreenCommand::Say {
                project,
                goal,
                to_run,
                body,
            } => {
                let (said, effects) = self
                    .lock()
                    .transaction(|tx| context.say(tx, &project, &goal, to_run, &body))?;
                Ok(self.applied(said, effects))
            }
            ScreenCommand::RunAction { run, action } => {
                if action == "restart" {
                    return self.restart(run);
                }
                let effects = self.lock().transaction(|tx| {
                    let row = tx
                        .read()
                        .run(run)?
                        .ok_or_else(|| Error::refused(format!("there is no run {run}")))?;
                    context.run_action(tx, &row, &action)
                })?;
                Ok(self.applied(json!({"run": run, "action": action}), effects))
            }
            ScreenCommand::Agents { cols, rows } => self.agents(cols.zip(rows)),
            ScreenCommand::Orphan { dir, action } => self.orphan(&dir, &action),
            ScreenCommand::AnswerNode { node, answer } => {
                let (said, effects) = self
                    .lock()
                    .transaction(|tx| context.answer_node(tx, node, &answer))?;
                Ok(self.applied(said, effects))
            }
            ScreenCommand::EditNode {
                node,
                title,
                detail,
                user_review,
            } => self.lock().transaction(|tx| {
                let mut card = tx
                    .read()
                    .card(node)?
                    .ok_or_else(|| Error::refused(format!("there is no node {}", node.0)))?;
                if let Some(title) = title {
                    if title.trim().is_empty() || title.chars().count() > 200 {
                        return Err(Error::refused("a title is 1 to 200 characters"));
                    }
                    card.title = title;
                }
                if let Some(detail) = detail {
                    if detail.len() > 64 * 1024 {
                        return Err(Error::refused("a detail is at most 64 KiB"));
                    }
                    card.detail = detail;
                }
                if let Some(on) = user_review {
                    card.user_review = on;
                    card.updated_ms = context.now;
                }
                tx.save_card(&card)?;
                tx.log(
                    context.now,
                    node::events::USER_ACTION,
                    None,
                    Some(card.id),
                    &json!({"action": "edit", "goal": card.deliverable}),
                )?;
                Ok(json!({"node": node.0}))
            }),
        }
    }

    /// Runs the effects, and says on `said` if a host did not answer.
    pub(crate) fn applied(&self, mut said: Value, effects: Vec<Effect>) -> Value {
        for effect in effects {
            if let Err(error) = self.apply(effect) {
                said["host"] = json!(error.to_string());
            }
        }
        said
    }

    /// Counts each goal's agents at a dialog with what needs you, and drops the runs `goals`
    /// gave for it.
    fn add_prompts(&self, goals: &mut Value) {
        let mut added = 0;
        for goal in goals["goals"].as_array_mut().into_iter().flatten() {
            let mut runs = goal["runs"].take();
            self.add_peeks(&mut runs, None);
            let waiting = runs.as_array().map_or(0, |all| {
                all.iter().filter(|run| run["at_prompt"] == true).count()
            });
            goal["need_you"] = json!(goal["need_you"].as_u64().unwrap_or(0) + waiting as u64);
            added += waiting as u64;
            if let Some(goal) = goal.as_object_mut() {
                goal.remove("runs");
            }
        }
        goals["need_you"] = json!(goals["need_you"].as_u64().unwrap_or(0) + added);
    }

    /// Whether a run's screen shows a dialog that waits for a key.
    pub(crate) fn at_dialog(&self, dir: &Path) -> bool {
        self.peek
            .as_ref()
            .and_then(|peek| peek(dir, PEEK_ROWS, None))
            .is_some_and(|rows| at_prompt(&rows))
    }

    /// Adds `up_s`, how long it ran or has run, and `peek`, the last rows of its screen, to
    /// each live run.
    fn add_peeks(&self, runs: &mut Value, size: Option<(u16, u16)>) {
        let now = (self.clock)();
        for run in runs.as_array_mut().into_iter().flatten() {
            let started = run["started_ms"].as_u64().unwrap_or(now);
            let ended = run["ended_ms"].as_u64().unwrap_or(now);
            run["up_s"] = json!(ended.saturating_sub(started) / 1000);
            // Said by the agent itself, which is the same to the user as a dialog seen.
            if run["live"] == node::LiveState::WaitingForPermission.as_str() {
                run["live"] = json!("needs you");
                run["at_prompt"] = json!(true);
            }
        }
        let Some(peek) = &self.peek else { return };
        for run in runs.as_array_mut().into_iter().flatten() {
            let live = !matches!(run["state"].as_str(), Some("exited" | "lost" | "failed"));
            if let (true, Some(dir)) = (live, run["dir"].as_str()) {
                let shown = peek(Path::new(dir), PEEK_ROWS, size);
                // A dialog sends no hook (Claude Code's trust prompt): its screen says it waits.
                if shown.as_deref().is_some_and(at_prompt)
                    && matches!(
                        run["live"].as_str(),
                        Some("starting" | "working" | "thinking" | "quiet")
                    )
                {
                    run["live"] = json!("needs you");
                    run["at_prompt"] = json!(true);
                }
                run["peek"] = json!(shown);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new_goal(
        &self,
        project: &str,
        title: &str,
        description: &str,
        items: &[NewContext],
        agent: &str,
        model: Option<String>,
        at_once: bool,
        base: Option<String>,
        review_all: bool,
    ) -> Result<Value> {
        let slug = slug_of(title);
        if let Some(base) = &base {
            let root = self
                .registered_root(project)
                .unwrap_or_else(|| project.into());
            let found = board_git::branches(&root).map_err(|_| {
                Error::refused(
                    "the project is not a git repository: it has no branch to start from",
                )
            })?;
            if !found.contains(base) {
                return Err(Error::refused(format!(
                    "there is no branch {base} in the project to start the goal from"
                )));
            }
        }
        let context = self.context_at((self.clock)());
        let program = self.lock().transaction(|tx| {
            let id = context.project(project)?;
            if tx
                .read()
                .deliverables(&id)?
                .iter()
                .any(|row| row.slug == slug)
            {
                return Err(Error::refused(format!("there is a goal {slug} already")));
            }
            crate::workers::program(tx, agent)?.ok_or_else(|| {
                Error::refused(format!("the board cannot start {agent} as a master"))
            })
        })?;
        self.run(Command::SetDeliverable {
            project: project.to_owned(),
            deliverable: Deliverable {
                slug: slug.clone(),
                title: title.to_owned(),
                description: description.to_owned(),
                base,
                ..Deliverable::default()
            },
        })?;
        self.lock().transaction(|tx| {
            for item in items {
                context.goal_command(
                    tx,
                    GoalCommand::AddContext {
                        project: project.to_owned(),
                        goal: slug.clone(),
                        kind: item.kind.clone(),
                        title: item.title.clone(),
                        body: item.body.clone(),
                    },
                )?;
            }
            if at_once {
                tx.set_setting(&format!("{AT_ONCE}{project}:{slug}"), "1")?;
            }
            if review_all {
                let key = format!("{}{project}:{slug}", crate::swarm::REVIEW_ALL);
                tx.set_setting(&key, "1")?;
            }
            Ok::<_, Error>(())
        })?;
        let started = self.start_master(&MasterStart {
            project: project.to_owned(),
            goal: slug.clone(),
            program,
            args: vec![master_prompt(&slug)],
            env: Default::default(),
            agent: Some(agent.to_owned()),
            model,
        });
        Ok(match started {
            Ok(started) => json!({"goal": slug, "run": started["run"]}),
            // The goal is kept; its screen offers to start the master again.
            Err(error) => json!({"goal": slug, "run": null, "error": error.to_string()}),
        })
    }

    /// Starts a run again: a master as `replace_master` does; a worker by stopping it if it
    /// runs and making its node ready, for the beat to start it anew.
    fn restart(&self, id: i64) -> Result<Value> {
        let context = self.context_at((self.clock)());
        let (run, card) = self.lock().transaction(|tx| {
            let run = tx
                .read()
                .run(id)?
                .ok_or_else(|| Error::refused(format!("there is no run {id}")))?;
            let card = tx.read().card(run.node)?;
            Ok::<_, Error>((run, card))
        })?;
        if run.role == MASTER {
            let card = card.ok_or_else(|| Error::refused("the master's plan node is gone"))?;
            let goal = card.deliverable.unwrap_or_default();
            self.lock()
                .transaction(|tx| tx.set_held(&card.project, &goal, None).map_err(Error::from))?;
            return self.replace_master(&card.project.0, &goal);
        }
        let effects = self.lock().transaction(|tx| {
            let Some(mut card) = tx.read().card(run.node)? else {
                return Err(Error::refused("the run's node is gone"));
            };
            let mut effects = Vec::new();
            if let Some(live) = live_run(tx, card.id)? {
                effects.push(Effect::Stop { dir: live.dir });
                // A blocked or failed node is made ready too, or it would stay as it is.
                let action = match card.node {
                    NodeStatus::Running => Some((NodeAction::Lost, Actor::Engine)),
                    NodeStatus::Blocked | NodeStatus::Failed => {
                        Some((NodeAction::Retry, Actor::User))
                    }
                    _ => None,
                };
                if let Some((action, actor)) = action {
                    card.node_go(action, actor, true, context.now)
                        .map_err(|error| Error::refused(error.to_string()))?;
                }
            } else {
                card.node_go(NodeAction::Retry, Actor::User, true, context.now)
                    .map_err(|error| Error::refused(error.to_string()))?;
            }
            tx.save_card(&card)?;
            tx.log(
                context.now,
                node::events::USER_ACTION,
                None,
                Some(card.id),
                &json!({"run": run.id, "action": "restart", "goal": card.deliverable}),
            )?;
            Ok(effects)
        })?;
        Ok(self.applied(json!({"run": id, "action": "restart"}), effects))
    }

    /// Every run with its node, goal and project, those the user dismissed left out, and the
    /// hosts with no run.
    fn agents(&self, size: Option<(u16, u16)>) -> Result<Value> {
        let mut listed = self.list_runs()?;
        let strays: Vec<String> = listed["strays"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|dir| dir.as_str().map(str::to_owned))
            .collect();
        self.lock().transaction(|tx| {
            let read = tx.read();
            let mut runs = Vec::new();
            for mut run in listed["runs"].as_array().cloned().unwrap_or_default() {
                let id = run["id"].as_i64().unwrap_or(0);
                if read.setting(&format!("{DISMISSED}{id}"))?.is_some() {
                    continue;
                }
                if let Some(card) = read.card(CardId(run["node"].as_i64().unwrap_or(0)))? {
                    run["title"] = json!(card.title);
                    run["goal"] = json!(card.deliverable);
                    run["project"] = json!(card.project.0);
                }
                runs.push(run);
            }
            listed["runs"] = json!(runs);
            Ok::<_, Error>(())
        })?;
        listed["strays"] = json!(
            strays
                .iter()
                .map(|dir| {
                    let run: Option<board_host::Run> =
                        fs::read(Path::new(dir).join(board_host::RUN))
                            .ok()
                            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
                    let alive = Client::connect(Path::new(dir))
                        .and_then(|mut host| host.status())
                        .is_ok_and(|(running, _, _)| running);
                    json!({"dir": dir, "alive": alive,
                           "program": run.as_ref().map(|run| run.program.clone()),
                           "cwd": run.as_ref().map(|run| run.cwd.to_string_lossy().into_owned())})
                })
                .collect::<Vec<_>>()
        );
        self.add_peeks(&mut listed["runs"], size);
        Ok(listed)
    }

    /// Adopts an orphaned host onto a node of its own in the project of its directory, or kills
    /// it.
    fn orphan(&self, dir: &str, action: &str) -> Result<Value> {
        let path = Path::new(dir);
        let known = self.list_runs()?["strays"]
            .as_array()
            .is_some_and(|strays| strays.iter().any(|stray| stray == dir));
        if !known {
            return Err(Error::refused(format!("{dir} is not an orphaned agent")));
        }
        match action {
            "kill" => {
                self.apply(Effect::Stop {
                    dir: dir.to_owned(),
                })?;
                Ok(json!({"dir": dir, "action": "kill"}))
            }
            "adopt" => {
                let run: board_host::Run = fs::read(path.join(board_host::RUN))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .ok_or_else(|| Error::refused("the orphan's run.json cannot be read"))?;
                let agent = Path::new(&run.program).file_name().map_or_else(
                    || run.program.clone(),
                    |name| name.to_string_lossy().into_owned(),
                );
                let cwd = run.cwd.to_string_lossy().into_owned();
                let context = self.context_at((self.clock)());
                let id = self.lock().transaction(|tx| {
                    let project = context
                        .project(&cwd)
                        .unwrap_or_else(|_| ProjectId(cwd.clone()));
                    let mut card = tx.new_card(
                        &project,
                        &format!("Adopted {agent}"),
                        "An agent whose run was not in the store, adopted by the user.",
                        context.now,
                    )?;
                    card.node_go(NodeAction::Start, Actor::Engine, true, context.now)
                        .map_err(|error| Error::refused(error.to_string()))?;
                    tx.save_card(&card)?;
                    let id = tx.new_run(&NewRun {
                        node: card.id,
                        role: "worker".to_owned(),
                        agent: agent.clone(),
                        model: None,
                        dir: dir.to_owned(),
                        worktree: cwd.clone(),
                        started_ms: context.now,
                        host: None,
                    })?;
                    tx.log(
                        context.now,
                        node::events::USER_ACTION,
                        None,
                        Some(card.id),
                        &json!({"run": id, "action": "adopt", "dir": dir}),
                    )?;
                    Ok::<_, Error>(id)
                })?;
                // The reconciler finds its host and its state.
                self.reconcile()?;
                Ok(json!({"dir": dir, "action": "adopt", "run": id}))
            }
            other => Err(Error::refused(format!(
                "an orphan is adopted or killed, not {other}"
            ))),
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
    fn the_screens_read_goals_their_graph_and_timeline_and_the_user_messages_and_acts() {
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
        let a = ok(
            &engine,
            "board.add_node",
            json!({"project": p, "goal": "auth", "title": "Schema"}),
        )["node"]["id"]
            .clone();
        ok(
            &engine,
            "board.add_node",
            json!({"project": p, "goal": "auth", "title": "Login", "needs": [a]}),
        );

        let goals = ok(&engine, "board.goals", json!({}));
        assert_eq!(goals["goals"][0]["goal"], "auth");
        assert_eq!(goals["goals"][0]["title"], "Auth");
        assert_eq!(goals["goals"][0]["nodes"], 2);
        assert_eq!(goals["masters"], 0);

        let view = ok(
            &engine,
            "board.goal_view",
            json!({"project": p, "goal": "auth"}),
        );
        assert_eq!(
            view["layout"]["layers"],
            json!([[a], [a.as_i64().unwrap() + 1]])
        );
        let first: Vec<&str> = view["layout"]["lines"][0]
            .as_array()
            .unwrap()
            .iter()
            .map(|span| span[1].as_str().unwrap())
            .collect();
        assert_eq!(first, ["node", "dashed", "node"], "{view}");
        let b = a.as_i64().unwrap() + 1;
        assert_eq!(view["layout"]["slots"], json!([[a], [b]]));
        assert_eq!(
            view["layout"]["paths"],
            json!([{"from": a, "to": b, "solid": false, "via": [[0, 0], [1, 0]]}])
        );
        assert!(
            view["timeline"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["kind"] == "node.added"),
            "{view}"
        );
        assert_eq!(view["branch"], "task/auth");
        // Told how wide its panel draws a node, the text graph's lines are that wide.
        let wide = ok(
            &engine,
            "board.goal_view",
            json!({"project": p, "goal": "auth", "node_width": 40}),
        );
        assert_eq!(wide["layout"]["node_width"], 40);
        assert_eq!(view["layout"]["node_width"], 24);
        let node = |view: &Value| {
            view["layout"]["lines"][0][0][0]
                .as_str()
                .unwrap()
                .chars()
                .count()
        };
        assert_eq!((node(&view), node(&wide)), (24, 40));

        // With no master, a message to it is refused; a run that is not there too.
        let refused = engine
            .call(
                "board.say",
                json!({"project": p, "goal": "auth", "body": "hi"}),
            )
            .unwrap_err();
        assert!(refused.contains("no master running"), "{refused}");
        let refused = engine
            .call("board.run_action", json!({"run": 9, "action": "pause"}))
            .unwrap_err();
        assert!(refused.contains("no run 9"), "{refused}");

        // A new goal whose master cannot start is kept, and says why.
        let made = ok(
            &engine,
            "board.new_goal",
            json!({"project": p, "title": "Session restore", "description": "Restore windows",
                   "context": [{"kind": "text", "title": "Note", "body": "folders only"}],
                   "at_once": true}),
        );
        assert_eq!(made["goal"], "session-restore");
        assert!(made["error"].is_string(), "{made}");
        let again = engine
            .call(
                "board.new_goal",
                json!({"project": p, "title": "Session restore"}),
            )
            .unwrap_err();
        assert!(again.contains("already"), "{again}");

        let agents = ok(&engine, "board.agents", json!({}));
        assert_eq!(agents["runs"], json!([]));

        // A worker on Schema: the user messages it, pauses it, and stops it, which fails its
        // node. Its host is not there, which each says, and what was decided is kept.
        let schema = CardId(a.as_i64().unwrap());
        let run = engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(schema)?.unwrap();
                card.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                tx.save_card(&card)?;
                let run = tx.new_run(&NewRun {
                    node: schema,
                    role: "worker".to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: "/nowhere".to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, board_store::RunState::Running, 1, None)?;
                Ok::<_, Error>(run)
            })
            .unwrap();
        let said = ok(
            &engine,
            "board.say",
            json!({"project": p, "goal": "auth", "to_run": run, "body": "use JWT"}),
        );
        assert_eq!(said["to_run"], run);
        let paused = ok(
            &engine,
            "board.run_action",
            json!({"run": run, "action": "pause"}),
        );
        assert!(paused["host"].is_string(), "{paused}");
        let stopped = ok(
            &engine,
            "board.run_action",
            json!({"run": run, "action": "stop"}),
        );
        assert!(stopped["host"].is_string(), "{stopped}");
        let view = ok(
            &engine,
            "board.goal_view",
            json!({"project": p, "goal": "auth"}),
        );
        let node = view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == a)
            .unwrap()
            .clone();
        assert_eq!(node["node"], "failed", "{node}");
        assert!(
            view["timeline"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["kind"] == "user_action" && event["data"]["action"] == "stop"),
            "{view}"
        );
    }

    /// A live test (2026-12-18): a master at Claude Code's trust prompt sends no hook and read
    /// "thinking" for as long as it waited. Its screen says it waits for the user.
    #[test]
    fn an_agent_whose_screen_ends_at_a_dialog_needs_you() {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| 1_000),
            Timing::default(),
        )
        .with_peek(Arc::new(|dir: &Path, _, _| {
            Some(if dir == Path::new("/trust") {
                " ❯ 1. Yes, I trust this folder\n   2. No, exit\n\n Enter to confirm · Esc to cancel".to_owned()
            } else {
                "⏺ Running npm test\n  esc to interrupt".to_owned()
            })
        }));
        let mut runs = json!([
            {"state": "running", "dir": "/trust", "live": "thinking"},
            {"state": "running", "dir": "/work", "live": "working"},
            {"state": "running", "dir": "/trust", "live": "paused"},
            {"state": "running", "dir": "/work", "live": "waiting_for_permission"},
        ]);
        engine.add_peeks(&mut runs, None);
        assert_eq!(runs[0]["live"], "needs you");
        assert_eq!(runs[0]["at_prompt"], true);
        assert_eq!(runs[1]["live"], "working");
        assert_eq!(runs[2]["live"], "paused", "a paused agent stays paused");
        assert_eq!(runs[3]["live"], "needs you", "it said so itself");
        assert_eq!(runs[3]["at_prompt"], true);
    }

    /// A master whose words cannot be read, as no hook told its session: the chat says why, and
    /// has its steps, its status and its screen. Once its session is known it has its words, and
    /// a hook that tells another session later is followed.
    #[test]
    fn the_chat_of_a_master_with_no_transcript_has_its_steps_and_its_screen() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().canonicalize().unwrap().join("tree");
        let projects = home.path().join(".claude/projects/some-name");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&projects).unwrap();
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| 1_000),
            Timing::default(),
        )
        .with_agent_home(home.path())
        .with_peek(Arc::new(|_, _, _| {
            Some("Reading src/db.rs\u{1b}".to_owned())
        }));
        ok(
            &engine,
            "board.set_deliverable",
            json!({"project": "/p", "deliverable": {"title": "Auth", "slug": "auth"}}),
        );
        let run = engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.new_card(&ProjectId("/p".to_owned()), "Plan", "", 1)?;
                card.deliverable = Some("auth".to_owned());
                card.kind = NodeKind::Plan;
                tx.save_card(&card)?;
                let run = tx.new_run(&board_store::NewRun {
                    node: card.id,
                    role: MASTER.to_owned(),
                    agent: "claude-code".to_owned(),
                    model: None,
                    dir: "/nowhere".to_owned(),
                    worktree: tree.to_string_lossy().into_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, board_store::RunState::Running, 1, None)?;
                tx.set_run_report(run, "reading the store", 1)?;
                Ok::<_, Error>(run)
            })
            .unwrap();
        let session = ok(
            &engine,
            "sync_start",
            json!({"agent": "claude-code", "cwd": "/p", "project": "/p", "run": run}),
        )["session_id"]
            .clone();
        let card = engine.lock().read().run(run).unwrap().unwrap().node.0;
        ok(
            &engine,
            "report_step",
            json!({"session_id": session, "card_id": card, "title": "Read the schema",
                   "kind": "command", "status": "done"}),
        );
        let chat = || {
            ok(
                &engine,
                "board.goal_chat",
                json!({"project": "/p", "goal": "auth"}),
            )
        };
        let told = chat();
        assert_eq!(told["why"], "its session is not known");
        assert_eq!(told["report"], "reading the store");
        assert_eq!(told["screen"], "Reading src/db.rs");
        let actions = told["actions"].as_array().unwrap();
        assert!(
            actions
                .iter()
                .any(|a| a["kind"] == "step" && a["title"] == "Read the schema"),
            "{told}"
        );

        engine
            .lock()
            .transaction(|tx| tx.set_run_transcript(run, "s1", None))
            .unwrap();
        assert_eq!(chat()["why"], "it has not begun its transcript yet");
        let say = |session: &str, text: &str| {
            let line = json!({"type": "assistant", "sessionId": session, "cwd": tree,
                              "message": {"content": [{"type": "text", "text": text}]}});
            let path = projects.join(format!("{session}.jsonl"));
            std::fs::write(&path, format!("{line}\n")).unwrap();
            path
        };
        say("s1", "First the store.");
        let heard = chat();
        assert_eq!(heard["entries"][0]["text"], "First the store.");
        assert!(heard["why"].is_null() && heard["screen"].is_null());
        assert!(
            !heard["actions"].to_string().contains("Read the schema"),
            "its words tell it"
        );
        let next = say("s2", "After a clear.");
        ok(
            &engine,
            "board.hook",
            json!({"event": "UserPromptSubmit", "payload": {"session_id": "s2",
                   "transcript_path": next, "vyne_run": run.to_string(), "cwd": tree}}),
        );
        assert_eq!(chat()["entries"][0]["text"], "After a clear.");
    }

    #[test]
    fn a_dialog_of_each_agent_is_seen_in_its_last_rows() {
        for dialog in [
            " Enter to confirm · Esc to cancel",
            "  ┃\n  ┃   Allow once   Allow always   Reject       ctrl+f fullscreen  ⇆ select  enter confirm\n  ┃",
            "  ┃  ↑↓ select  enter submit  esc dismiss",
        ] {
            assert!(at_prompt(dialog), "{dialog}");
        }
        assert!(!at_prompt("  ┃  Build · m\n  2  ctrl+p commands"));
    }

    /// The mode line and the goals list read `board.goals`: an agent at a dialog counts there
    /// with what needs you, as it does on its goal's screen.
    #[test]
    fn the_goals_count_an_agent_at_a_dialog_as_needing_you() {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| 1_000),
            Timing::default(),
        )
        .with_peek(Arc::new(|dir: &Path, _, _| {
            Some(if dir == Path::new("/trust") {
                " Enter to confirm · Esc to cancel".to_owned()
            } else {
                "esc to interrupt".to_owned()
            })
        }));
        let mut goals = json!({"need_you": 1, "goals": [
            {"need_you": 1, "runs": [{"state": "running", "dir": "/trust", "live": "thinking"}]},
            {"need_you": 0, "runs": [{"state": "running", "dir": "/work", "live": "working"}]},
        ]});
        engine.add_prompts(&mut goals);
        assert_eq!(goals["need_you"], 2);
        assert_eq!(goals["goals"][0]["need_you"], 2);
        assert_eq!(goals["goals"][1]["need_you"], 0);
        assert!(
            goals["goals"][0].get("runs").is_none(),
            "the runs are not sent on"
        );
    }
}
