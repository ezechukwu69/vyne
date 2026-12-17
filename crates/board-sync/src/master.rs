//! The master (M53): one terminal agent per goal, run under `vyne agent-host` like any other
//! run, with the role `master`, on the goal's plan node and in a checkout of the goal's branch.
//!
//! - `board.start_master` makes the goal's plan node if it has none and starts the master.
//!   The caller gives the program and its arguments, as `board.run_start` takes them; the
//!   master's `vyne mcp` is told its role by `VYNE_BOARD_ROLE`, and offers it `submit_plan`.
//! - `submit_plan` from a session bound to a master run is the goal's graph, not an old plan:
//!   it is checked (at most [`MOST_NODES`] nodes, files inside the project, no cycle), kept as
//!   the plan node's handoff, and the plan node goes to *needs review*, which is the goal's
//!   *proposed*. Nothing is made until the user accepts the plan node.
//! - Accepting the plan node makes the nodes, their edges and each node's agent choice (kept
//!   as the user's own pick, which nothing overrides). Sending it back gives the master the
//!   note, and its next `submit_plan` replaces the proposal.
//!
//! With no terminal agent set up there is no master, and the headless orchestrator plans the
//! goal as before (`board_orchestrator::plan`, run by its host).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use board_core::node::{Actor, NodeAction, NodeKind, NodeStatus};
use board_core::{Card, CardId, PlanOutput, ProjectId, SessionId, Stage};
use board_store::{RunRow, Tx};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::orchestrator::{name, typed};
use crate::runs::RunStart;
use crate::{Context, Engine, Error, Result, TEXT, TITLE, files, set_needs, text};

/// The role of a goal's master run, as `agent_runs.role` and `VYNE_BOARD_ROLE` name it.
pub const MASTER: &str = "master";

/// The most nodes one plan of a master's makes.
pub const MOST_NODES: usize = 40;

/// The arguments of `board.start_master`.
#[derive(Clone, Debug, Deserialize)]
pub struct MasterStart {
    pub project: String,
    pub goal: String,
    /// The agent's program and arguments, as for `board.run_start`.
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// The agent's kind (`claude-code`, `codex`, ...), for the run's row.
    pub agent: Option<String>,
    pub model: Option<String>,
}

/// The goal's plan node, if it has one.
fn plan_node(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<Option<Card>> {
    Ok(tx
        .read()
        .cards(Some(project))?
        .into_iter()
        .find(|card| card.deliverable.as_deref() == Some(goal) && card.kind == NodeKind::Plan))
}

/// The goal's live master run, if it has one.
pub(crate) fn live_master(tx: &Tx<'_>, plan: Option<&Card>) -> Result<Option<RunRow>> {
    let Some(plan) = plan else {
        return Ok(None);
    };
    Ok(tx
        .read()
        .live_runs()?
        .into_iter()
        .find(|run| run.role == MASTER && run.node == plan.id))
}

/// The goal's master, for `board.goal`: its live run, or null.
pub(crate) fn master_json(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<Value> {
    let plan = plan_node(tx, project, goal)?;
    Ok(match live_master(tx, plan.as_ref())? {
        Some(run) => json!({"run": run.id, "state": run.state.as_str(), "agent": run.agent}),
        None => Value::Null,
    })
}

/// Checks the graph of a plan: every `after` names another item that is there, and the
/// edges make no cycle. An item with no `after` follows the one before it.
fn edges(plan: &PlanOutput) -> Result<Vec<Vec<usize>>> {
    let count = plan.items.len();
    let mut needs = Vec::with_capacity(count);
    for (at, item) in plan.items.iter().enumerate() {
        let wanted = match &item.after {
            Some(after) => after.clone(),
            None if at > 0 => vec![at - 1],
            None => vec![],
        };
        if let Some(bad) = wanted.iter().find(|need| **need >= count || **need == at) {
            return Err(Error::refused(format!(
                "item {at} is after item {bad}, which is not another item of the plan"
            )));
        }
        needs.push(wanted);
    }
    // Kahn's order: an item is placed once everything it needs is placed.
    let mut left: Vec<usize> = needs.iter().map(Vec::len).collect();
    let mut placed = 0;
    let mut ready: Vec<usize> = (0..count).filter(|at| left[*at] == 0).collect();
    while let Some(at) = ready.pop() {
        placed += 1;
        for (other, wants) in needs.iter().enumerate() {
            for need in wants {
                if *need == at {
                    left[other] -= 1;
                    if left[other] == 0 {
                        ready.push(other);
                    }
                }
            }
        }
    }
    if placed < count {
        return Err(Error::refused(
            "the plan's items need each other in a cycle: nothing was changed",
        ));
    }
    Ok(needs)
}

impl Engine {
    /// `board.start_master`: the goal's plan node, its checkout and its master run. Outside the
    /// one lock, as `board.run_start` is.
    pub(crate) fn start_master(&self, start: &MasterStart) -> Result<Value> {
        if start.program.is_empty() {
            return Err(Error::refused(
                "no terminal agent is set up to be the master: the orchestrator plans instead",
            ));
        }
        if let Some(model) = &start.model {
            name("model", model)?;
        }
        let now = (self.clock)();
        let context = self.context_at(now);
        let (project, node) = self.lock().transaction(|tx| {
            let project = context.project(&start.project)?;
            context.goal_exists(tx, &project, &start.goal)?;
            let plan = plan_node(tx, &project, &start.goal)?;
            if live_master(tx, plan.as_ref())?.is_some() {
                return Err(Error::refused(format!(
                    "goal {} has a master already",
                    start.goal
                )));
            }
            let node = match plan {
                Some(plan) => plan.id,
                None => {
                    let mut card = tx.new_card(&project, Stage::Plan, "Plan", "", now)?;
                    card.deliverable = Some(start.goal.clone());
                    card.kind = NodeKind::Plan;
                    tx.save_card(&card)?;
                    tx.log(
                        now,
                        "node.added",
                        None,
                        Some(card.id),
                        &json!({"goal": start.goal, "kind": "plan"}),
                    )?;
                    card.id
                }
            };
            Ok((project, node))
        })?;
        // The master reads the goal's branch in a checkout of its own; it edits no code.
        let root = self
            .registered_root(&project.0)
            .unwrap_or_else(|| PathBuf::from(&project.0));
        let checkout = board_git::ensure_master(&root, &start.goal).map_err(|error| {
            Error::refused(format!(
                "no checkout of goal {} for its master: {error}",
                start.goal
            ))
        })?;
        let mut env = start.env.clone();
        env.insert("VYNE_BOARD_ROLE".to_owned(), MASTER.to_owned());
        let args = match (self.vyne.as_deref(), self.server_socket.as_deref()) {
            (Some(vyne), Some(socket)) => {
                with_board(&start.program, vyne, socket, &project.0, start.args.clone())
            }
            _ => start.args.clone(),
        };
        let started = self.start_run(&RunStart {
            node: node.0,
            program: start.program.clone(),
            args,
            cwd: checkout.to_string_lossy().into_owned(),
            env,
            role: Some(MASTER.to_owned()),
            agent: start.agent.clone(),
            model: start.model.clone(),
        })?;
        Ok(json!({
            "run": started["run"],
            "node": node.0,
            "checkout": checkout.to_string_lossy(),
        }))
    }
}

/// `args` of `program` with the board's MCP server added, as Claude Code and Codex are told of
/// one on their command line: the owner keeps `vyne-board` out of the agents' own settings.
/// Any other program is left as it is.
fn with_board(
    program: &str,
    vyne: &Path,
    socket: &Path,
    project: &str,
    mut args: Vec<String>,
) -> Vec<String> {
    let name = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program);
    let vyne = vyne.to_string_lossy();
    let relay = [
        "mcp",
        "--socket",
        &socket.to_string_lossy(),
        "--project",
        project,
    ]
    .map(str::to_owned);
    match name {
        "codex" => {
            // `-c key=value`, the value as TOML, which a JSON string or array of strings is.
            let mut told = vec![
                "-c".to_owned(),
                format!("mcp_servers.vyne-board.command={}", json!(vyne)),
                "-c".to_owned(),
                format!("mcp_servers.vyne-board.args={}", json!(relay)),
            ];
            told.append(&mut args);
            told
        }
        "claude" => {
            // Last: `--mcp-config` takes every word after it, so the prompt comes before.
            let config = json!({"mcpServers": {"vyne-board": {"command": vyne, "args": relay}}});
            args.extend(["--mcp-config".to_owned(), config.to_string()]);
            args
        }
        _ => args,
    }
}

impl Context<'_> {
    /// The master's run, if this session is bound to one.
    pub(crate) fn master_run(&self, tx: &Tx<'_>, session: SessionId) -> Result<Option<RunRow>> {
        Ok(tx
            .read()
            .run_of_session(session.0)?
            .filter(|run| run.role == MASTER))
    }

    /// A master's `submit_plan`: the proposed graph of its goal.
    pub(crate) fn master_plan(
        &self,
        tx: &Tx<'_>,
        run: &RunRow,
        output: Map<String, Value>,
    ) -> Result<Value> {
        let plan: PlanOutput = typed("submit_plan", output)?;
        if plan.items.len() > MOST_NODES {
            return Err(Error::refused(format!(
                "a plan makes at most {MOST_NODES} nodes; this one has {}",
                plan.items.len()
            )));
        }
        for item in &plan.items {
            text("a node's title", &item.title, TITLE)?;
            files(&item.files)?;
            for tag in &item.tags {
                text("a tag", tag, 50)?;
            }
            if let Some(agent) = &item.agent {
                name("agent", agent)?;
            }
            if let Some(model) = &item.model {
                name("model", model)?;
            }
        }
        edges(&plan)?;
        let mut card = self.card(tx, run.node)?;
        let Some(goal) = card
            .deliverable
            .clone()
            .filter(|_| card.kind == NodeKind::Plan)
        else {
            return Err(Error::refused(
                "the master's run is not on a goal's plan node",
            ));
        };
        let made = tx
            .read()
            .cards(Some(&card.project))?
            .into_iter()
            .any(|other| {
                other.deliverable.as_deref() == Some(goal.as_str()) && other.kind != NodeKind::Plan
            });
        if made {
            return Err(Error::refused(
                "the goal's graph is approved already: change it with revise_graph",
            ));
        }
        // A plan sent back is planned again: its node starts again with the master still on it.
        if card.node != NodeStatus::Running {
            card.node_go(NodeAction::Start, Actor::Engine, true, self.now)
                .map_err(|error| {
                    Error::refused(format!("the plan cannot be proposed now: {error}"))
                })?;
        }
        card.node_go(NodeAction::Complete, Actor::Agent, true, self.now)
            .map_err(|error| Error::refused(format!("the plan cannot be proposed now: {error}")))?;
        let data = serde_json::to_string(&plan)
            .map_err(|error| Error::refused(format!("the plan cannot be kept: {error}")))?;
        card.handoff = Some(data);
        tx.save_card(&card)?;
        tx.log(
            self.now,
            "plan.submitted",
            run.session.map(SessionId),
            Some(card.id),
            &json!({"goal": goal, "run": run.id, "title": plan.title, "nodes": plan.items.len()}),
        )?;
        Ok(json!({"goal": goal, "status": "proposed", "nodes": plan.items.len()}))
    }

    /// The plan node was accepted: its proposal becomes the goal's nodes and edges.
    pub(crate) fn make_graph(&self, tx: &Tx<'_>, plan_card: &Card) -> Result<Vec<CardId>> {
        let Some(goal) = plan_card.deliverable.clone() else {
            return Ok(vec![]);
        };
        let Some(data) = plan_card.handoff.as_deref() else {
            return Ok(vec![]);
        };
        let plan: PlanOutput = serde_json::from_str(data)
            .map_err(|error| Error::refused(format!("the proposed plan is damaged: {error}")))?;
        let needs = edges(&plan)?;
        let mut made: HashMap<usize, Card> = HashMap::new();
        let mut order = Vec::with_capacity(plan.items.len());
        for (at, item) in plan.items.iter().enumerate() {
            let mut detail = item.detail.clone();
            if !item.tags.is_empty() {
                detail.push_str(&format!("\n\nTags: {}", item.tags.join(", ")));
            }
            if !item.files.is_empty() {
                detail.push_str(&format!("\nFiles: {}", item.files.join(", ")));
            }
            let detail = crate::orchestrator::truncate(detail.trim(), TEXT);
            let mut card = tx.new_card(
                &plan_card.project,
                Stage::Build,
                &item.title,
                &detail,
                self.now,
            )?;
            card.deliverable = Some(goal.clone());
            card.kind = if item.tags.iter().any(|tag| tag == "check") {
                NodeKind::Check
            } else {
                NodeKind::Work
            };
            tx.save_card(&card)?;
            if let Some(agent) = &item.agent {
                self.record_override(tx, card.id, agent, item.model.clone())?;
            }
            tx.log(
                self.now,
                "node.added",
                None,
                Some(card.id),
                &json!({"goal": goal, "plan": plan_card.id.0, "agent": item.agent}),
            )?;
            order.push(card.id);
            made.insert(at, card);
        }
        for (at, wanted) in needs.iter().enumerate() {
            let ids: Vec<CardId> = wanted.iter().map(|need| made[need].id).collect();
            if !ids.is_empty() {
                set_needs(tx, &made[&at], &ids)?;
            }
        }
        tx.log(
            self.now,
            "plan.approved",
            None,
            Some(plan_card.id),
            &json!({"goal": goal, "nodes": order.iter().map(|id| id.0).collect::<Vec<_>>()}),
        )?;
        Ok(order)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use board_store::{NewRun, RunState, Store};

    use super::*;
    use crate::Timing;

    /// An engine with goal `auth` of `/p`, its plan node and a master run on it, and the
    /// master's session, bound to that run as `VYNE_BOARD_RUN` binds it.
    fn with_master() -> (Engine, CardId, i64) {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| 1_000),
            Timing::default(),
        );
        engine
            .call(
                "board.set_deliverable",
                json!({"project": "/p", "deliverable": {"title": "Auth", "slug": "auth"}}),
            )
            .unwrap();
        let (plan, run) = engine
            .lock()
            .transaction(|tx| {
                let project = ProjectId("/p".to_owned());
                let mut card = tx.new_card(&project, Stage::Plan, "Plan", "", 1)?;
                card.deliverable = Some("auth".to_owned());
                card.kind = NodeKind::Plan;
                card.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                tx.save_card(&card)?;
                let run = tx.new_run(&NewRun {
                    node: card.id,
                    role: MASTER.to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: "/nowhere".to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                })?;
                tx.set_run_state(run, RunState::Running, 1, None)?;
                Ok::<_, Error>((card.id, run))
            })
            .unwrap();
        let session = engine
            .call(
                "sync_start",
                json!({"agent": "fake", "cwd": "/p", "project": "/p", "run": run}),
            )
            .unwrap()["session_id"]
            .as_i64()
            .unwrap();
        (engine, plan, session)
    }

    fn submit(engine: &Engine, session: i64, items: Value) -> std::result::Result<Value, String> {
        engine.call(
            "submit_plan",
            json!({"session_id": session, "title": "Auth", "items": items}),
        )
    }

    fn goal(engine: &Engine) -> Value {
        engine
            .call("board.goal", json!({"project": "/p", "goal": "auth"}))
            .unwrap()
    }

    fn act(engine: &Engine, node: CardId, action: &str, note: Option<&str>) -> Value {
        engine
            .call(
                "board.node_action",
                json!({"node": node.0, "action": action, "by": "user", "note": note}),
            )
            .unwrap()
    }

    #[test]
    fn claude_and_codex_masters_are_told_of_the_board_and_keep_their_prompt() {
        let prompt = vec!["plan goal auth".to_owned()];
        let (vyne, socket) = (Path::new("/b/vyne"), Path::new("/s/v.sock"));
        let claude = with_board("/usr/bin/claude", vyne, socket, "/p", prompt.clone());
        assert_eq!(claude[..2], ["plan goal auth", "--mcp-config"]);
        let config: Value = serde_json::from_str(&claude[2]).unwrap();
        assert_eq!(
            config["mcpServers"]["vyne-board"]["args"],
            json!(["mcp", "--socket", "/s/v.sock", "--project", "/p"])
        );
        let codex = with_board("codex", vyne, socket, "/p", prompt.clone());
        assert_eq!(codex[1], "mcp_servers.vyne-board.command=\"/b/vyne\"");
        assert_eq!(codex.last().unwrap(), "plan goal auth");
        assert_eq!(
            with_board("/bin/sh", vyne, socket, "/p", prompt.clone()),
            prompt
        );
    }

    #[test]
    fn a_master_proposes_its_goals_graph_and_the_users_yes_makes_the_nodes() {
        let (engine, plan, master) = with_master();
        assert_eq!(goal(&engine)["master"]["state"], "running");

        // Another agent's session may not plan, nor may a plan with a cycle or too many nodes.
        let other = engine
            .call(
                "sync_start",
                json!({"agent": "codex", "cwd": "/p", "project": "/p"}),
            )
            .unwrap()["session_id"]
            .as_i64()
            .unwrap();
        let refused = submit(&engine, other, json!([{"title": "a"}])).unwrap_err();
        assert!(refused.contains("orchestrator's tool"), "{refused}");
        let cycle = json!([{"title": "a", "after": [1]}, {"title": "b", "after": [0]}]);
        let refused = submit(&engine, master, cycle).unwrap_err();
        assert!(refused.contains("cycle"), "{refused}");
        let many: Vec<Value> = (0..41)
            .map(|at| json!({"title": format!("n{at}")}))
            .collect();
        let refused = submit(&engine, master, json!(many)).unwrap_err();
        assert!(refused.contains("at most 40"), "{refused}");
        let outside = json!([{"title": "a", "files": ["../secret"]}]);
        assert!(submit(&engine, master, outside).is_err());

        // A plan is proposed; sent back, the master plans again with the note.
        let first =
            json!([{"title": "Schema", "agent": "codex", "model": "gpt-5"}, {"title": "Login"}]);
        assert_eq!(
            submit(&engine, master, first).unwrap()["status"],
            "proposed"
        );
        assert_eq!(goal(&engine)["status"], "proposed");
        act(&engine, plan, "send_back", Some("split login and logout"));
        assert_eq!(
            goal(&engine)["nodes"][0]["review"],
            "split login and logout"
        );
        let second = json!([
            {"title": "Schema", "agent": "codex", "model": "gpt-5", "files": ["src/db.rs"]},
            {"title": "Login", "after": [0]},
            {"title": "Logout", "after": [0]},
            {"title": "Check", "after": [1, 2], "tags": ["check"]},
        ]);
        assert_eq!(submit(&engine, master, second).unwrap()["nodes"], 4);
        assert_eq!(goal(&engine)["nodes"].as_array().unwrap().len(), 1);

        // The user's yes makes the nodes and their edges, each with the agent chosen for it.
        let made = act(&engine, plan, "accept", None)["made"].clone();
        let made: Vec<i64> = made
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_i64().unwrap())
            .collect();
        assert_eq!(made.len(), 4);
        let shown = goal(&engine);
        assert_eq!(shown["status"], "running");
        let node = |id: i64| {
            shown["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(node(made[1])["needs"], json!([made[0]]));
        assert_eq!(node(made[3])["needs"], json!([made[1], made[2]]));
        assert_eq!(node(made[3])["kind"], "check");
        assert!(
            node(made[0])["detail"]
                .as_str()
                .unwrap()
                .contains("Files: src/db.rs")
        );
        assert_eq!(node(made[0])["shown"], "ready");
        assert_eq!(node(made[1])["shown"], "pending");
        let chosen = engine
            .call("board.card", json!({"card_id": made[0]}))
            .unwrap()["assignment"]
            .clone();
        assert_eq!(chosen["agent"], "codex", "{chosen}");
        assert_eq!(chosen["model"], "gpt-5", "{chosen}");

        // The goal's nodes are the master's to hand out, never offered to whoever asks.
        for session in [other, master] {
            let offered = engine
                .call("next_work", json!({"session_id": session}))
                .unwrap();
            assert_eq!(offered["cards"], json!([]), "{offered}");
        }

        // Once approved, the graph changes only by revising it.
        let refused = submit(&engine, master, json!([{"title": "more"}])).unwrap_err();
        assert!(refused.contains("revise_graph"), "{refused}");
    }
}
