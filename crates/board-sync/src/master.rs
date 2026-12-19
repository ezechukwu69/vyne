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
use board_core::{Card, CardId, PlanOutput, ProjectId, SessionId};
use board_host::is_opencode;
use board_integrations::claude_code::{INJECTED, run_hooks};
use board_store::{RunRow, RunState, Tx};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::orchestrator::{name, typed};
use crate::runs::RunStart;
use crate::{Context, Engine, Error, Result, TEXT, TITLE, files, set_needs, text};

/// The role of a goal's master run, as `agent_runs.role` and `VYNE_BOARD_ROLE` name it.
pub const MASTER: &str = "master";

/// The files a node was planned to change: the `Files:` line its detail ends with, as the
/// plan and `revise_graph` write it. (A card's own `files` are its claim's, and go with it.)
pub(crate) fn planned_files(card: &Card) -> Vec<String> {
    card.detail
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("Files: "))
        .map(|list| list.split(", ").map(str::to_owned).collect())
        .unwrap_or_default()
}

/// A node's detail with its planned files as its last line.
pub(crate) fn with_files(detail: &str, files: &[String]) -> String {
    if files.is_empty() {
        detail.to_owned()
    } else {
        format!("{detail}\nFiles: {}", files.join(", "))
            .trim_start()
            .to_owned()
    }
}

/// How what the engine tells a master of finished nodes begins.
pub(crate) const TO_REVIEW: &str = "Finished and waiting for your review";

/// How many times a lost master is started again before its goal needs the user.
pub const MASTER_RESTARTS: usize = 3;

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
pub(crate) fn plan_node(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<Option<Card>> {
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

/// The goal's master, for `board.goal`: its live run, or null. `away` is why it accepts no node
/// now, so that those are the user's.
pub(crate) fn master_json(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<Value> {
    let plan = plan_node(tx, project, goal)?;
    let held = tx.read().held(project, goal)?.is_some();
    if let Some(run) = live_master(tx, plan.as_ref())? {
        return Ok(
            json!({"run": run.id, "state": run.state.as_str(), "agent": run.agent,
                         "held": held, "lost": 0,
                         "away": if held { Some("held") } else { run.paused_ms.map(|_| "paused") }}),
        );
    }
    let Some(plan) = plan else {
        return Ok(Value::Null);
    };
    let runs = master_runs(tx, plan.id)?;
    let Some(last) = runs.iter().max_by_key(|run| run.id) else {
        return Ok(Value::Null);
    };
    // A master that is gone: lost (started again by the tick) or past its restarts.
    let lost = lost_masters(&runs);
    let back = matches!(last.state, RunState::Lost | RunState::Failed) && lost <= MASTER_RESTARTS;
    let away = if held {
        Some("held")
    } else {
        (!back).then_some("no_master")
    };
    Ok(
        json!({"run": null, "away": away, "last_run": last.id, "state": last.state.as_str(),
              "agent": last.agent, "held": held, "lost": lost,
              "needs_you": lost > MASTER_RESTARTS}),
    )
}

/// A plan node's master runs.
pub(crate) fn master_runs(tx: &Tx<'_>, plan: CardId) -> Result<Vec<RunRow>> {
    Ok(tx
        .read()
        .runs()?
        .into_iter()
        .filter(|run| run.node == plan && run.role == MASTER)
        .collect())
}

/// How many of a goal's master runs were lost or failed to start.
fn lost_masters(runs: &[RunRow]) -> usize {
    runs.iter()
        .filter(|run| matches!(run.state, RunState::Lost | RunState::Failed))
        .count()
}

/// `args` of a master started again: Claude Code goes on with its last session in the same
/// checkout (`--continue`). Others start afresh and rebuild what they know from `swarm_state`.
fn resumed(program: &str, mut args: Vec<String>) -> Vec<String> {
    let name = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program);
    if name == "claude" && !args.iter().any(|arg| arg == "--continue") {
        args.insert(0, "--continue".to_owned());
    }
    args
}

pub(crate) fn is_claude(program: &str) -> bool {
    Path::new(program)
        .file_name()
        .is_some_and(|name| name == "claude")
}

/// A master's `args` with the session it will have, and that session, where its agent lets it
/// be chosen: Claude Code does (`--session-id`, which names its transcript), so the chat with
/// the master needs no hook. One that goes on with a session (`--resume`) has that one.
// shortcut: with no hooks, a `/clear` typed in its terminal begins a session that is not seen.
pub(crate) fn with_session(program: &str, mut args: Vec<String>) -> (Vec<String>, Option<String>) {
    // OpenCode names its session itself, unless it goes on with one.
    if is_opencode(program) {
        let at = args.iter().position(|arg| arg == "--session");
        let own = at.and_then(|at| args.get(at + 1).cloned());
        return (args, own);
    }
    if !is_claude(program) || args.iter().any(|arg| arg == "--continue") {
        return (args, None);
    }
    if let Some(at) = args.iter().position(|arg| arg == "--resume") {
        let own = args.get(at + 1).cloned();
        return (args, own);
    }
    let own = new_session();
    args.splice(0..0, ["--session-id".to_owned(), own.clone()]);
    (args, Some(own))
}

/// `args` without the session an earlier start gave them: Claude Code refuses one in use.
fn without_session(program: &str, mut args: Vec<String>) -> Vec<String> {
    if is_opencode(program) {
        while let Some(at) = args.iter().position(|arg| arg == "--session") {
            args.drain(at..(at + 2).min(args.len()));
        }
    }
    if is_claude(program) {
        while let Some(at) = args
            .iter()
            .position(|arg| arg == "--session-id" || arg == "--resume")
        {
            args.drain(at..(at + 2).min(args.len()));
        }
        args.retain(|arg| arg != "--continue");
    }
    args
}

/// A random UUID (version 4), from the standard library's randomly keyed hasher: it has to be
/// new, not secret.
fn new_session() -> String {
    use std::hash::{BuildHasher, RandomState};
    let half = || u128::from(RandomState::new().hash_one(std::time::SystemTime::now()));
    let bits = (half() << 64 | half()) & !(0xf << 76) & !(0x3 << 62) | 0x4 << 76 | 0x2 << 62;
    let hex = format!("{bits:032x}");
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

/// Checks the graph of a plan: every `after` names another item that is there, and the
/// edges make no cycle. An item with no `after` follows the one before it.
pub(crate) fn edges(plan: &PlanOutput) -> Result<Vec<Vec<usize>>> {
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
        let (project, node, base) = self.lock().transaction(|tx| {
            let project = context.project(&start.project)?;
            context.goal_exists(tx, &project, &start.goal)?;
            let base = crate::goals::goal_base(tx, &project, &start.goal)?;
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
                    let mut card = tx.new_card(&project, "Plan", "", now)?;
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
            Ok((project, node, base))
        })?;
        // The master reads the goal's branch in a checkout of its own; it edits no code.
        let root = self
            .registered_root(&project.0)
            .unwrap_or_else(|| PathBuf::from(&project.0));
        let checkout =
            board_git::ensure_master(&root, &start.goal, base.as_deref()).map_err(|error| {
                Error::refused(format!(
                    "no checkout of goal {} for its master: {error}",
                    start.goal
                ))
            })?;
        let mut env = start.env.clone();
        env.insert("VYNE_BOARD_ROLE".to_owned(), MASTER.to_owned());
        // Remote Control, where the user set every new master to have it.
        let remote = self
            .lock()
            .read()
            .setting(crate::remote_control::REMOTE_CONTROL)?;
        let named = (remote.as_deref() == Some("true")).then_some(start.goal.as_str());
        let args = crate::remote_control::with_remote(&start.program, start.args.clone(), named);
        let args = match (self.vyne.as_deref(), self.server_socket.as_deref()) {
            (Some(vyne), Some(socket)) => {
                with_board_env(&start.program, vyne, socket, &project.0, &mut env);
                with_board(&start.program, vyne, socket, &project.0, args)
            }
            _ => args,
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
            host: None,
            goal: None,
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
/// Claude Code gets the board's hooks too (Codex would stop to ask that they be trusted). What
/// an earlier start added is replaced, so a run started again has this engine's. Any other
/// program is left as it is.
pub(crate) fn with_board(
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
    let hooks = vyne
        .to_str()
        .zip(socket.to_str())
        .and_then(|(vyne, socket)| run_hooks(vyne, socket, false));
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
            drop_pairs(&mut args, "-c", "mcp_servers.vyne-board.");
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
            drop_pairs(&mut args, "--settings", INJECTED);
            drop_pairs(&mut args, "--mcp-config", "\"vyne-board\"");
            // An agent that cannot be given the hooks starts without them.
            if let Some(hooks) = hooks {
                args.extend(["--settings".to_owned(), hooks]);
            }
            // Last: `--mcp-config` takes every word after it, so the prompt comes before.
            let config = json!({"mcpServers": {"vyne-board": {"command": vyne, "args": relay}}});
            args.extend(["--mcp-config".to_owned(), config.to_string()]);
            args
        }
        // Its bare word is a folder, so the prompt, the last, is named; its tools are in its
        // environment (`with_board_env`).
        "opencode" => {
            if !args.iter().any(|arg| arg == "--prompt") && !args.is_empty() {
                args.insert(args.len() - 1, "--prompt".to_owned());
            }
            args
        }
        _ => args,
    }
}

/// The board's tools for OpenCode, which takes them in a variable and not on its command line:
/// configuration added to the user's own for this run alone. What the variable says already is
/// kept; one the user has set outside the board is added where the agent is started, by its
/// host, so that it is not written to the run's directory.
pub(crate) fn with_board_env(
    program: &str,
    vyne: &Path,
    socket: &Path,
    project: &str,
    env: &mut BTreeMap<String, String>,
) {
    if !is_opencode(program) {
        return;
    }
    let (vyne, socket) = (vyne.to_string_lossy(), socket.to_string_lossy());
    let ours =
        board_host::opencode_tools(&[&vyne, "mcp", "--socket", &socket, "--project", project]);
    let config = match env
        .get(board_host::OPENCODE_CONFIG)
        .and_then(|given| serde_json::from_str::<Value>(given).ok())
        .filter(Value::is_object)
    {
        Some(given) => board_host::merged(given, ours),
        None => ours,
    };
    env.insert(board_host::OPENCODE_CONFIG.to_owned(), config.to_string());
}

/// Takes each `flag` whose value holds `holding` out of `args`, with its value.
fn drop_pairs(args: &mut Vec<String>, flag: &str, holding: &str) {
    while let Some(at) = args
        .windows(2)
        .position(|pair| pair[0] == flag && pair[1].contains(holding))
    {
        args.drain(at..at + 2);
    }
}

/// Whether the engine gave `run` hooks of its own ([`with_board`], or for OpenCode those its host
/// runs): then only those count, and
/// the user's installed ones, which fire as well, do not. Read from its `run.json`, so it holds
/// after the engine restarts, and for runs started before there were any.
pub(crate) fn has_own_hooks(run: &RunRow) -> bool {
    board_host::read_json::<board_host::Run>(&Path::new(&run.dir).join(board_host::RUN))
        .is_some_and(|run| {
            !run.hook.is_empty()
                || run
                    .args
                    .windows(2)
                    .any(|pair| pair[0] == "--settings" && pair[1].contains(INJECTED))
        })
}

impl Engine {
    /// Starts a master again from its old run's `run.json`: the same program, checkout and
    /// environment. `resume` goes on with its session and from its cursor; otherwise it is a
    /// new master that rebuilds what it knows.
    fn start_again(&self, old: &RunRow, resume: bool) -> Result<i64> {
        let run: board_host::Run =
            board_host::read_json(&Path::new(&old.dir).join(board_host::RUN)).ok_or_else(|| {
                Error::refused(format!(
                    "run {} left no run.json to start again from",
                    old.id
                ))
            })?;
        // A completed goal's checkout went when its master ended: it is made again.
        if !run.cwd.exists() {
            self.remake_checkout(old)?;
        }
        let mut env = run.env.clone();
        env.remove("VYNE_BOARD_RUN");
        let mut args = without_session(&run.program, run.args.clone());
        if resume {
            match &old.resume {
                // Its very session, if it ever wrote one; else it starts as a new one.
                Some(own) if is_claude(&run.program) => {
                    if crate::chat::open(old, self.agent_home.as_deref()).is_ok() {
                        args.splice(0..0, ["--resume".to_owned(), own.clone()]);
                    }
                }
                // The last it had, where its database still has it.
                _ if is_opencode(&run.program) => {
                    if let Ok((_, own)) = crate::opencode::open(old, self.agent_home.as_deref()) {
                        args.splice(0..0, ["--session".to_owned(), own]);
                    }
                }
                _ => args = resumed(&run.program, args),
            }
        }
        let card = self.lock().read().card(old.node)?;
        // On again if it was, under the goal's name; never started anew by a run that had none.
        let goal = card.as_ref().and_then(|card| card.deliverable.as_deref());
        let named = goal.filter(|_| old.remote.is_some());
        args = crate::remote_control::with_remote(&run.program, args, named);
        if let (Some(vyne), Some(socket), Some(card)) =
            (self.vyne.as_deref(), self.server_socket.as_deref(), card)
        {
            with_board_env(&run.program, vyne, socket, &card.project.0, &mut env);
            args = with_board(&run.program, vyne, socket, &card.project.0, args);
        }
        let started = self.start_run(&RunStart {
            node: old.node.0,
            program: run.program.clone(),
            args,
            cwd: run.cwd.to_string_lossy().into_owned(),
            env,
            role: Some(MASTER.to_owned()),
            agent: Some(old.agent.clone()),
            model: old.model.clone(),
            host: None,
            goal: None,
        })?;
        let id = started["run"]
            .as_i64()
            .ok_or_else(|| Error::refused("the master did not start"))?;
        let now = (self.clock)();
        self.lock().transaction(|tx| {
            if resume && let Some(cursor) = old.cursor {
                tx.set_run_cursor(id, cursor)?;
            }
            tx.log(
                now,
                if resume {
                    "master.restarted"
                } else {
                    "master.replaced"
                },
                None,
                Some(old.node),
                &json!({"run": id, "old_run": old.id}),
            )?;
            Ok::<_, Error>(())
        })?;
        Ok(id)
    }

    fn remake_checkout(&self, old: &RunRow) -> Result<()> {
        let context = self.context();
        let card = self.lock().read().card(old.node)?;
        if let Some(card) = card
            && let (Some(goal), Some(root)) = (&card.deliverable, context.root_of(&card.project))
        {
            board_git::ensure_master(&root, goal, None).map_err(|error| {
                Error::refused(format!(
                    "no checkout of goal {goal} for its master: {error}"
                ))
            })?;
        }
        Ok(())
    }

    /// Starts again every goal's master that was lost, resuming it, up to [`MASTER_RESTARTS`]
    /// times; past that the goal needs the user. A held or completed goal's master is left.
    pub(crate) fn restart_masters(&self) -> Result<Vec<i64>> {
        let again: Vec<RunRow> = self.lock().transaction(|tx| {
            let mut by_plan: BTreeMap<CardId, Vec<RunRow>> = BTreeMap::new();
            for run in tx
                .read()
                .runs()?
                .into_iter()
                .filter(|run| run.role == MASTER)
            {
                by_plan.entry(run.node).or_default().push(run);
            }
            let mut again = Vec::new();
            for (plan, runs) in by_plan {
                let Some(last) = runs.iter().max_by_key(|run| run.id) else {
                    continue;
                };
                if runs.iter().any(|run| run.state.is_live())
                    || !matches!(last.state, RunState::Lost | RunState::Failed)
                    || lost_masters(&runs) > MASTER_RESTARTS
                {
                    continue;
                }
                let Some(card) = tx.read().card(plan)? else {
                    continue;
                };
                let Some(goal) = card.deliverable.as_deref() else {
                    continue;
                };
                let read = tx.read();
                if read.goal_completed(&card.project, goal)?.is_some()
                    || read.held(&card.project, goal)?.is_some()
                {
                    continue;
                }
                again.push(last.clone());
            }
            Ok::<_, Error>(again)
        })?;
        let mut started = Vec::new();
        for old in again {
            // One that cannot start is lost again, and counted.
            if let Ok(id) = self.start_again(&old, true) {
                started.push(id);
            }
        }
        Ok(started)
    }

    /// A goal's first master, of the agent the `master_agent` setting names (Claude Code
    /// unless it says another).
    fn start_first_master(&self, project: &str, goal: &str) -> Result<Value> {
        let (agent, program) = self.lock().transaction(|tx| {
            let agent = tx
                .read()
                .setting(crate::MASTER_AGENT)?
                .unwrap_or_else(|| "claude-code".to_owned());
            let program = crate::workers::program(tx, &agent)?.ok_or_else(|| {
                Error::refused(format!("the board cannot start {agent} as a master"))
            })?;
            Ok::<_, Error>((agent, program))
        })?;
        let agent = agent.as_str();
        self.start_master(&MasterStart {
            project: project.to_owned(),
            goal: goal.to_owned(),
            program,
            args: vec![crate::screens::master_prompt(goal)],
            env: Default::default(),
            agent: Some(agent.to_owned()),
            model: None,
        })
    }

    /// `R`: a new master for the goal, and the old one asked to quit. The new one rebuilds
    /// what it knows from `swarm_state` and the log.
    pub(crate) fn replace_master(&self, project: &str, goal: &str) -> Result<Value> {
        let context = self.context_at((self.clock)());
        let found = self.lock().transaction(|tx| {
            let project = context.project(project)?;
            context.goal_exists(tx, &project, goal)?;
            let plan = plan_node(tx, &project, goal)?;
            let old = plan
                .map(|plan| master_runs(tx, plan.id))
                .transpose()?
                .and_then(|runs| runs.into_iter().max_by_key(|run| run.id));
            Ok::<_, Error>(old.map(|old| (old.clone(), old.state.is_live())))
        })?;
        // A goal that waits for its first master, such as one made of a card when stages went
        // (M58), has it started here, as the new goal form does.
        let Some((old, live)) = found else {
            return self.start_first_master(project, goal);
        };
        if live {
            // Its end does not touch the plan node, and an asked-to-quit run is not lost.
            let _ = self.apply(crate::swarm::Effect::Stop {
                dir: old.dir.clone(),
            });
        }
        let id = self.start_again(&old, false)?;
        Ok(json!({"run": id, "old_run": old.id}))
    }

    /// The engine's beat, every few seconds while the server runs: runs reconciled, lost
    /// masters started again, and messages to live agents typed in.
    pub(crate) fn tick(&self) -> Result<Value> {
        // One beat at a time: two would both start a worker on the same ready node.
        let _beat = self
            .beat
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.watch_remote()?;
        self.reconcile()?;
        let restarted = self.restart_masters()?;
        let dispatched = self.dispatch()?;
        let overlaps = self.watch_overlaps()?;
        self.watch_remote_control()?;
        let now = (self.clock)();
        self.lock()
            .transaction(|tx| self.context_at(now).remind_masters(tx))?;
        let waiting: Vec<i64> = self
            .lock()
            .read()
            .undelivered()?
            .into_iter()
            .map(|message| message.id)
            .collect();
        for message in &waiting {
            self.deliver(*message)?;
        }
        Ok(json!({"restarted": restarted, "dispatched": dispatched, "overlaps": overlaps}))
    }
}

impl Context<'_> {
    /// Tells a master that waits at its prompt of the finished nodes that are its to accept:
    /// they are not counted as needing the user, so nobody else would look. Once for each time
    /// a node is done or changed.
    fn remind_masters(&self, tx: &Tx<'_>) -> Result<()> {
        use board_core::node::LiveState;
        let accepts = crate::swarm::Accepts::read(tx)?;
        for run in tx.read().live_runs()? {
            if run.role != MASTER || crate::runs::live_of(&run, None, self.now) != LiveState::Quiet
            {
                continue;
            }
            let Some(plan) = tx.read().card(run.node)? else {
                continue;
            };
            let Some(goal) = plan.deliverable.as_deref() else {
                continue;
            };
            if tx.read().held(&plan.project, goal)?.is_some() {
                continue;
            }
            let told = tx
                .read()
                .messages(&plan.project, goal)?
                .into_iter()
                .filter(|message| message.to_run == Some(run.id) && message.from_run.is_some())
                .map(|message| message.at_ms)
                .max();
            let mut waiting = Vec::new();
            let mut new = false;
            for card in crate::goals::nodes(tx, &plan.project, goal)? {
                if card.kind != NodeKind::Plan
                    && card.node == NodeStatus::NeedsReview
                    && self.users_to_accept(tx, &accepts, &card)?.is_none()
                {
                    new |= told.is_none_or(|told| told < card.updated_ms);
                    waiting.push(card);
                }
            }
            let Some(last) = waiting.last().filter(|_| new) else {
                continue;
            };
            // Said by the node's own worker, so that it does not pass for the user's word.
            let from = tx
                .read()
                .runs()?
                .into_iter()
                .find(|run| run.node == last.id && run.role != MASTER)
                .map_or(run.id, |run| run.id);
            let names: Vec<String> = waiting
                .iter()
                .map(|card| format!("#{} \"{}\"", card.id.0, card.title))
                .collect();
            let id = tx.add_message(&board_store::NewMessage {
                project: plan.project.clone(),
                task: goal.to_owned(),
                from_run: Some(from),
                to_run: Some(run.id),
                body: format!(
                    "{TO_REVIEW}: {}. Check the work of each, then \
                     accept_node or send_back.",
                    names.join(", ")
                ),
                at_ms: self.now,
            })?;
            tx.log(
                self.now,
                board_core::node::events::MESSAGE,
                None,
                Some(plan.id),
                &json!({"goal": goal, "message": id, "from_run": from, "to_run": run.id}),
            )?;
        }
        Ok(())
    }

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
        let mut plan: PlanOutput = typed("submit_plan", output)?;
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
        // The master marks nodes for the user's review and never takes a mark off: a `false` of
        // its is as none, and a node of the same title keeps the mark its last proposal had.
        let before: Vec<String> = card
            .handoff
            .as_deref()
            .and_then(|data| serde_json::from_str::<PlanOutput>(data).ok())
            .into_iter()
            .flat_map(|old| old.items)
            .filter(|item| item.user_review == Some(true))
            .map(|item| item.title)
            .collect();
        for item in &mut plan.items {
            item.user_review =
                (item.user_review == Some(true) || before.contains(&item.title)).then_some(true);
        }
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
        // A goal made to start at once (M56) has its plan approved as it is proposed, for the
        // user, who chose so in the New goal form.
        let at_once = format!("{}{}:{goal}", crate::screens::AT_ONCE, card.project.0);
        if tx.read().setting(&at_once)?.is_some() {
            card.node_go(NodeAction::Accept, Actor::User, true, self.now)
                .map_err(|error| Error::refused(format!("the plan cannot be approved: {error}")))?;
            tx.save_card(&card)?;
            let made = self.make_graph(tx, &card)?;
            tx.log(
                self.now,
                board_core::node::events::USER_ACTION,
                None,
                Some(card.id),
                &json!({"action": "Accept", "goal": goal, "at_once": true, "from": "needs_review",
                        "to": card.node.as_str()}),
            )?;
            return Ok(json!({"goal": goal, "status": "approved", "nodes": made.len()}));
        }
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
        let all_reviewed = crate::swarm::reviews_all(tx, &plan_card.project, &goal)?;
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
            let mut card = tx.new_card(&plan_card.project, &item.title, &detail, self.now)?;
            card.deliverable = Some(goal.clone());
            card.kind = if item.tags.iter().any(|tag| tag == "check") {
                NodeKind::Check
            } else {
                NodeKind::Work
            };
            card.user_review = item.user_review.unwrap_or(all_reviewed);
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
        let all = crate::goals::nodes(tx, &plan_card.project, &goal)?;
        crate::workers::log_planned_overlaps(tx, self.now, &goal, &all)?;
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
        master_on(Store::in_memory().unwrap())
    }

    fn engine_on(store: Store) -> Engine {
        Engine::new(store, None, Arc::new(|| 1_000), Timing::default())
    }

    fn master_on(store: Store) -> (Engine, CardId, i64) {
        let engine = engine_on(store);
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
                let mut card = tx.new_card(&project, "Plan", "", 1)?;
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
                    host: None,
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

    #[test]
    fn a_master_gets_a_session_of_its_own_and_goes_on_with_it() {
        let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let (args, own) = with_session("/usr/bin/claude", words(&["plan", "--mcp-config", "{}"]));
        let own = own.unwrap();
        assert_eq!(args[..3], ["--session-id", &own, "plan"]);
        let parts: Vec<usize> = own.split('-').map(str::len).collect();
        assert_eq!(parts, [8, 4, 4, 4, 12], "{own}");
        assert_eq!(&own[14..15], "4", "{own}");
        assert!("89ab".contains(&own[19..20]), "{own}");
        assert_ne!(own, new_session());
        // What an earlier start gave is taken off before the next: one in use is refused.
        for old in [
            &args[..],
            &words(&["--resume", "s1", "plan", "--mcp-config", "{}"]),
        ] {
            let bare = without_session("claude", old.to_vec());
            assert_eq!(bare, ["plan", "--mcp-config", "{}"]);
        }
        let (args, own) = with_session("claude", words(&["--resume", "s1", "plan"]));
        assert_eq!((args.len(), own.as_deref()), (3, Some("s1")));
        for (program, args) in [("codex", ["plan"]), ("claude", ["--continue"])] {
            assert_eq!(with_session(program, words(&args)), (words(&args), None));
        }
        // OpenCode has one only when it goes on with it.
        let bare = words(&["--prompt", "plan"]);
        assert_eq!(with_session("opencode", bare.clone()), (bare.clone(), None));
        let on = words(&["--session", "ses_1", "--prompt", "plan"]);
        let (args, own) = with_session("opencode", on.clone());
        assert_eq!((&args, own.as_deref()), (&on, Some("ses_1")));
        assert_eq!(without_session("opencode", on), bare);
    }

    /// OpenCode reads a bare word as a folder, and its tools from a variable.
    #[test]
    fn an_opencode_master_has_its_prompt_named_and_its_tools_in_its_environment() {
        let (vyne, socket) = (Path::new("/b/vyne"), Path::new("/s/v.sock"));
        let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let args = with_board(
            "/bin/opencode",
            vyne,
            socket,
            "/p",
            words(&["--model", "a/b", "plan"]),
        );
        assert_eq!(args, ["--model", "a/b", "--prompt", "plan"]);
        // Started again, it is named once.
        assert_eq!(
            with_board("opencode", vyne, socket, "/p", args.clone()),
            args
        );
        let mut env = BTreeMap::new();
        with_board_env("claude", vyne, socket, "/p", &mut env);
        assert!(env.is_empty());
        with_board_env("/bin/opencode", vyne, socket, "/p", &mut env);
        // What the variable said is kept, and the board's is put in once.
        let given = json!({"model": "a/b", "mcp": {"mine": {"enabled": true}, "vyne-board": 1}});
        env.insert("OPENCODE_CONFIG_CONTENT".to_owned(), given.to_string());
        with_board_env("/bin/opencode", vyne, socket, "/p", &mut env);
        let config: Value = serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        assert_eq!(config["model"], "a/b");
        assert_eq!(config["mcp"]["mine"]["enabled"], true);
        let board = &config["mcp"]["vyne-board"];
        assert_eq!(
            board["command"],
            json!(["/b/vyne", "mcp", "--socket", "/s/v.sock", "--project", "/p"])
        );
        assert!(board["timeout"].as_u64().unwrap() > 60_000, "wait_events");
    }

    /// Lost, it goes on with its session where that is still there; `R` begins a new one.
    #[test]
    fn an_opencode_master_goes_on_with_its_session_and_a_new_one_does_not() {
        use crate::opencode::tests::{begin, made, say};
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let (mut engine, plan, _) = with_master();
        engine.runs = Some(root.join("runs"));
        engine.vyne = Some("/usr/bin/true".into());
        engine.server_socket = Some(root.join("v.sock"));
        let engine = engine.with_agent_home(root.clone());
        let lose = |run: i64| {
            engine
                .lock()
                .transaction(|tx| tx.set_run_state(run, RunState::Lost, 9, None))
                .unwrap()
        };
        let live: Vec<i64> = {
            let store = engine.lock();
            let runs = store.read().live_runs().unwrap();
            runs.iter().map(|run| run.id).collect()
        };
        for run in live {
            lose(run);
        }
        let started = engine
            .start_run(&RunStart {
                node: plan.0,
                program: "/bin/opencode".to_owned(),
                args: ["--model", "a/b", "--prompt", "plan"]
                    .map(str::to_owned)
                    .to_vec(),
                cwd: root.to_string_lossy().into_owned(),
                env: BTreeMap::new(),
                role: Some(MASTER.to_owned()),
                agent: Some("opencode".to_owned()),
                model: None,
                host: None,
                goal: None,
            })
            .unwrap();
        let first = started["run"].as_i64().unwrap();
        let row = |id: i64| engine.lock().read().run(id).unwrap().unwrap();
        let args = |id: i64| {
            let path = Path::new(&row(id).dir).join(board_host::RUN);
            let run: board_host::Run = board_host::read_json(&path).unwrap();
            assert_eq!(run.hook[..2], ["--injected", "--socket"]);
            assert!(has_own_hooks(&row(id)));
            run.args
        };
        let bare = ["--model", "a/b", "--prompt", "plan"];
        assert_eq!(args(first), bare);
        let chat = |engine: &Engine| {
            engine
                .call("board.goal_chat", json!({"project": "/p", "goal": "auth"}))
                .unwrap()
        };
        assert!(chat(&engine)["why"].as_str().unwrap().contains("not begun"));

        let db = made(&root);
        begin(&db, "ses_1", None, &root, i64::MAX / 4);
        let done = json!({"type": "text", "text": "I plan it", "time": {"end": 5}});
        say(&db, "ses_1", json!({"role": "assistant"}), &[done]);
        // Its host says why its state is not known.
        std::fs::write(
            Path::new(&row(first).dir).join(board_host::NOTE),
            "no\u{1b} server",
        )
        .unwrap();
        let said = chat(&engine);
        assert_eq!(said["entries"][0]["text"], "I plan it", "{said}");
        assert_eq!(said["session"], "ses_1");
        assert_eq!(said["note"], "no server");

        lose(first);
        let second = engine.start_again(&row(first), true).unwrap();
        assert_eq!(args(second)[..2], ["--session", "ses_1"]);
        assert_eq!(args(second)[2..], bare);
        assert_eq!(row(second).resume.as_deref(), Some("ses_1"));
        assert_eq!(chat(&engine)["entries"], said["entries"]);
        // Its session is gone: a new one, with its prompt.
        db.execute("DELETE FROM session", []).unwrap();
        lose(second);
        let third = engine.start_again(&row(second), true).unwrap();
        assert_eq!(args(third), bare);
        assert_eq!(row(third).resume, None);
        // `R`: a new one, though the old is there.
        begin(&db, "ses_1", None, &root, 5);
        lose(third);
        let fourth = engine.start_again(&row(second), false).unwrap();
        assert_eq!(args(fourth), bare);
    }

    /// A message is typed with Enter after it, which at a permission prompt would say yes.
    #[test]
    fn a_message_waits_while_its_agent_is_at_a_dialog() {
        use std::io::{BufRead as _, BufReader, Write as _};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        // Short: a socket's path may not pass about 100 bytes.
        let dir = std::path::PathBuf::from(format!("/tmp/vyne-say-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join(board_host::SOCKET));
        let listener =
            std::os::unix::net::UnixListener::bind(dir.join(board_host::SOCKET)).unwrap();
        let typed = Arc::new(AtomicUsize::new(0));
        let count = typed.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut out = stream.try_clone().unwrap();
                for _ in BufReader::new(stream)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    count.fetch_add(1, Ordering::SeqCst);
                    let reply = serde_json::to_string(&board_host::Reply::Ok).unwrap();
                    writeln!(out, "{reply}").unwrap();
                }
            }
        });
        let asks = Arc::new(AtomicBool::new(true));
        let dialog = asks.clone();
        let (engine, _, _) = with_master();
        let engine = engine.with_peek(Arc::new(move |_, _, _| {
            Some(if dialog.load(Ordering::SeqCst) {
                " ❯ 1. Yes\n   2. No\n Enter to confirm · Esc to cancel".to_owned()
            } else {
                "❯ ".to_owned()
            })
        }));
        let run = engine
            .lock()
            .transaction(|tx| {
                let plan = tx.read().cards(None)?.remove(0);
                let run = tx.new_run(&NewRun {
                    node: plan.id,
                    role: "worker".to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: dir.to_str().unwrap().to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, RunState::Running, 1, None)?;
                Ok::<_, Error>(run)
            })
            .unwrap();
        let said = engine
            .call(
                "board.say",
                json!({"project": "/p", "goal": "auth", "to_run": run, "body": "go on"}),
            )
            .unwrap();
        assert_eq!(
            typed.load(Ordering::SeqCst),
            0,
            "nothing is typed in a dialog"
        );
        let id = said["id"].as_i64().unwrap();
        asks.store(false, Ordering::SeqCst);
        engine.deliver(id).unwrap();
        assert_eq!(typed.load(Ordering::SeqCst), 2, "the words, then Enter");
        engine.deliver(id).unwrap();
        assert_eq!(typed.load(Ordering::SeqCst), 2, "once");

        // OpenCode says itself that it waits: so it is, whatever its screen shows or paints.
        let run = engine
            .lock()
            .transaction(|tx| {
                let plan = tx.read().cards(None)?.remove(0);
                let run = tx.new_run(&NewRun {
                    node: plan.id,
                    role: "worker".to_owned(),
                    agent: "opencode".to_owned(),
                    model: None,
                    dir: dir.to_str().unwrap().to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, RunState::Running, 1, None)?;
                Ok::<_, Error>(run)
            })
            .unwrap();
        let hook = |event: &str| {
            let payload = json!({"vyne_agent": "opencode", "vyne_run": run.to_string(),
                                 "cwd": "/p", "session_id": "ses_1"});
            engine
                .call("board.hook", json!({"event": event, "payload": payload}))
                .unwrap();
        };
        let live = || {
            let row = engine.lock().read().run(run).unwrap().unwrap();
            assert_eq!(row.resume.as_deref(), Some("ses_1"));
            crate::runs::live_of(&row, None, row.hook_ms.unwrap() + 1000)
        };
        hook("PermissionRequest");
        engine
            .lock()
            .transaction(|tx| tx.set_run_output(run, u64::MAX / 4))
            .unwrap();
        assert_eq!(live(), board_core::node::LiveState::WaitingForPermission);
        let said = engine
            .call(
                "board.say",
                json!({"project": "/p", "goal": "auth", "to_run": run, "body": "go on"}),
            )
            .unwrap();
        assert_eq!(typed.load(Ordering::SeqCst), 2, "nothing at its question");
        hook("PreToolUse");
        assert_eq!(live(), board_core::node::LiveState::Working);
        engine.deliver(said["id"].as_i64().unwrap()).unwrap();
        assert_eq!(typed.load(Ordering::SeqCst), 4, "once it is answered");
        std::fs::remove_file(dir.join(board_host::SOCKET)).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn a_master_gets_its_goal_description_and_context() {
        let (engine, plan, session) = with_master();
        engine
            .call(
                "board.set_deliverable",
                json!({"project": "/p", "deliverable": {"title": "Auth", "slug": "auth",
                       "description": "Log users in with passkeys"}}),
            )
            .unwrap();
        engine
            .call(
                "board.add_context",
                json!({"project": "/p", "goal": "auth", "kind": "text", "title": "Note",
                       "body": "use JWT"}),
            )
            .unwrap();
        engine
            .call(
                "board.message",
                json!({"project": "/p", "goal": "auth", "body": "Keep it small"}),
            )
            .unwrap();
        let context = engine
            .call("get_context", json!({"session_id": session}))
            .unwrap();
        let master = &context["master"];
        assert_eq!(master["plan_node"], plan.0, "{context}");
        assert_eq!(master["goal"]["slug"], "auth");
        assert_eq!(master["goal"]["description"], "Log users in with passkeys");
        assert_eq!(master["goal_context"][0]["body"], "use JWT");
        assert_eq!(master["messages"][0]["body"], "Keep it small");
        // Workers' nodes are unchanged: the plan node is not one of them.
        assert_eq!(context["nodes"], json!([]));
    }

    #[test]
    fn a_proposed_plan_is_laid_out_before_it_has_nodes() {
        let (engine, plan, session) = with_master();
        submit(
            &engine,
            session,
            json!([{"title": "Schema", "files": ["db.sql"], "agent": "codex"},
                   {"title": "Login"}, {"title": "Logout", "after": [0]}]),
        )
        .unwrap();
        let view = engine
            .call("board.goal_view", json!({"project": "/p", "goal": "auth"}))
            .unwrap();
        let proposed = &view["proposed"];
        assert_eq!(proposed[0]["id"], -1, "{view}");
        assert_eq!(proposed[0]["files"], json!(["db.sql"]));
        assert_eq!(proposed[0]["agent"], "codex");
        // No `after`: the item before. `after: [0]`: the first.
        assert_eq!(proposed[1]["needs"], json!([-1]));
        assert_eq!(proposed[2]["needs"], json!([-1]));
        assert_eq!(view["layout"]["layers"], json!([[-1], [-2, -3]]), "{view}");
        assert_eq!(view["layout"]["lines"][0][0][1], "node");

        // Approved, the real nodes take its place.
        act(&engine, plan, "accept", None);
        let view = engine
            .call("board.goal_view", json!({"project": "/p", "goal": "auth"}))
            .unwrap();
        assert_eq!(view["proposed"], json!([]));
        assert!(
            view["layout"]["order"]
                .as_array()
                .unwrap()
                .iter()
                .all(|id| id.as_i64().unwrap() > 0)
        );
    }

    #[test]
    fn a_goal_made_to_start_at_once_has_its_plan_approved_as_it_is_proposed() {
        let (engine, _, session) = with_master();
        engine
            .lock()
            .transaction(|tx| tx.set_setting("at_once:/p:auth", "1"))
            .unwrap();
        let said = submit(
            &engine,
            session,
            json!([{"title": "Schema"}, {"title": "Login", "after": [0]}]),
        )
        .unwrap();
        assert_eq!(said["status"], "approved", "{said}");
        let goal = goal(&engine);
        assert_eq!(goal["status"], "running", "{goal}");
        assert_eq!(
            goal["nodes"].as_array().unwrap().len(),
            3,
            "the plan node and two"
        );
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
        assert_eq!(claude[..2], ["plan goal auth", "--settings"]);
        for event in board_integrations::claude_code::EVENTS {
            let hook = format!("/b/vyne hook {event} --injected --socket /s/v.sock\"");
            assert!(claude[2].contains(&hook), "{}", claude[2]);
        }
        assert_eq!(claude[3], "--mcp-config");
        let config: Value = serde_json::from_str(&claude[4]).unwrap();
        assert_eq!(
            config["mcpServers"]["vyne-board"]["args"],
            json!(["mcp", "--socket", "/s/v.sock", "--project", "/p"])
        );
        let codex = with_board("codex", vyne, socket, "/p", prompt.clone());
        assert_eq!(codex[1], "mcp_servers.vyne-board.command=\"/b/vyne\"");
        assert_eq!(codex.last().unwrap(), "plan goal auth");
        assert_eq!(codex.len(), 5, "no hooks: Codex would stop to ask");
        // Started again by a newer engine: its own, once, and the rest as it was.
        let newer = Path::new("/new/vyne");
        let again = with_board(
            "claude",
            newer,
            socket,
            "/p",
            resumed("claude", claude.clone()),
        );
        assert_eq!(again[0], "--continue");
        assert_eq!(
            again[1..],
            with_board("claude", newer, socket, "/p", prompt.clone())
        );
        assert_eq!(
            with_board("codex", newer, socket, "/p", codex.clone()),
            with_board("codex", newer, socket, "/p", prompt.clone())
        );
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
        // It waits at its prompt, so the plan sent back is typed in to it as a message.
        let told = engine
            .call("board.goal_view", json!({"project": "/p", "goal": "auth"}))
            .unwrap();
        assert!(
            told["timeline"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["kind"] == "message"
                    && event["data"]["to_run"] == told["master"]["run"]),
            "{told}"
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
        // The approved plan node is not counted as a node done (a live test, 2026-12-18).
        let listed = engine.call("board.goals", json!({})).unwrap();
        assert_eq!(listed["goals"][0]["done"], 0, "{listed}");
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

    fn ok(engine: &Engine, tool: &str, args: Value) -> Value {
        engine
            .call(tool, args)
            .unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    /// A worker run on `node`, started, with its session (which holds the node).
    fn worker(engine: &Engine, node: i64) -> i64 {
        let run = engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(CardId(node))?.unwrap();
                card.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                tx.save_card(&card)?;
                let run = tx.new_run(&NewRun {
                    node: CardId(node),
                    role: "worker".to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: "/nowhere".to_owned(),
                    worktree: "/p".to_owned(),
                    started_ms: 1,
                    host: None,
                })?;
                tx.set_run_state(run, RunState::Running, 1, None)?;
                Ok::<_, Error>(run)
            })
            .unwrap();
        ok(
            engine,
            "sync_start",
            json!({"agent": "fake", "cwd": "/p", "project": "/p", "run": run}),
        )["session_id"]
            .as_i64()
            .unwrap()
    }

    fn kinds(said: &Value) -> Vec<String> {
        said["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["kind"].as_str().unwrap().to_owned())
            .collect()
    }

    /// A worker's `ask_user` is answered by the user (`board.answer_node`) or the master
    /// (`answer_worker`): either closes the question, tells the worker, and lets it finish.
    #[test]
    fn a_workers_question_is_answered_closed_and_lets_it_complete() {
        let path = std::env::temp_dir().join(format!("vm-answer-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (engine, plan, master) = master_on(Store::open(&path).unwrap());
        submit(
            &engine,
            master,
            json!([{"title": "Schema"}, {"title": "Login"}]),
        )
        .unwrap();
        let made = act(&engine, plan, "accept", None)["made"].clone();
        let (schema, login) = (made[0].as_i64().unwrap(), made[1].as_i64().unwrap());
        let ask = |session: i64, node: i64| {
            ok(
                &engine,
                "ask_user",
                json!({"session_id": session, "card_id": node, "question": "Which DB?"}),
            );
        };
        let complete = |session: i64, node: i64| {
            engine.call(
                "complete_card",
                json!({"session_id": session, "card_id": node, "summary": "done"}),
            )
        };

        // The user answers from the goal's screen.
        let asker = worker(&engine, schema);
        ask(asker, schema);
        let answered = ok(
            &engine,
            "board.answer_node",
            json!({"node": schema, "answer": "SQLite"}),
        );
        let message = engine
            .lock()
            .read()
            .message(answered["message"].as_i64().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(message.body, "Answer: SQLite");
        assert!(message.to_run.is_some(), "sent to the worker's run");
        let again = engine
            .call(
                "board.answer_node",
                json!({"node": schema, "answer": "SQLite"}),
            )
            .unwrap_err();
        assert!(again.contains("asked nothing"), "{again}");
        complete(asker, schema).unwrap();

        // The master answers.
        let other = worker(&engine, login);
        ask(other, login);
        engine
            .call(
                "answer_worker",
                json!({"session_id": master, "node": login, "answer": "SQLite",
                       "reason": "the project uses it"}),
            )
            .unwrap();
        let state = engine
            .call("swarm_state", json!({"session_id": master}))
            .unwrap();
        assert_eq!(state["questions"], json!([]), "{state}");
        complete(other, login).unwrap();
    }

    #[test]
    fn a_master_knows_its_goal_steers_it_and_reads_what_it_missed_after_a_restart() {
        let path = std::env::temp_dir().join(format!("vm53-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (engine, plan, master) = master_on(Store::open(&path).unwrap());
        let call = |tool: &str, args: Value| {
            let mut args = args;
            args["session_id"] = json!(master);
            engine.call(tool, args)
        };
        submit(
            &engine,
            master,
            json!([{"title": "Schema", "files": ["src/db.rs"]},
                                        {"title": "Login", "after": [0]}]),
        )
        .unwrap();
        let made = act(&engine, plan, "accept", None)["made"].clone();
        let (schema, login) = (made[0].as_i64().unwrap(), made[1].as_i64().unwrap());

        // Only the master has these tools.
        let other = ok(
            &engine,
            "sync_start",
            json!({"agent": "codex", "cwd": "/p", "project": "/p"}),
        )["session_id"]
            .clone();
        let refused = engine
            .call("swarm_state", json!({"session_id": other}))
            .unwrap_err();
        assert!(refused.contains("master's tool"), "{refused}");

        // It reads what happened, once: its cursor moves past it.
        let first = call("wait_events", json!({"wait_secs": 0})).unwrap();
        assert!(
            kinds(&first).contains(&"plan.approved".to_owned()),
            "{first}"
        );
        assert!(kinds(&first).contains(&"user_action".to_owned()), "{first}");
        assert_eq!(
            kinds(&call("wait_events", json!({"wait_secs": 0})).unwrap()),
            Vec::<String>::new()
        );

        // A worker asks; the master is told, and answers it.
        let asker = worker(&engine, schema);
        ok(
            &engine,
            "ask_user",
            json!({"session_id": asker, "card_id": schema, "question": "Which DB?"}),
        );
        let state = call("swarm_state", json!({})).unwrap();
        assert_eq!(state["questions"][0]["question"], "Which DB?", "{state}");
        assert_eq!(
            state["runs"].as_array().unwrap().len(),
            2,
            "the master and the worker"
        );
        assert!(
            kinds(&call("wait_events", json!({"wait_secs": 0})).unwrap())
                .contains(&"card.asked".to_owned())
        );
        let unreasoned = call("answer_worker", json!({"node": schema, "answer": "SQLite"}));
        assert!(unreasoned.is_err(), "a reason is required");
        let answered = call(
            "answer_worker",
            json!({"node": schema, "answer": "SQLite",
                                                     "reason": "the project uses it"}),
        )
        .unwrap();
        assert_eq!(answered["node"]["node"], "running", "{answered}");

        // Held by the user, nothing it does applies.
        ok(
            &engine,
            "board.hold_master",
            json!({"project": "/p", "goal": "auth", "held": true}),
        );
        let held = call(
            "assign_node",
            json!({"node": login, "agent": "codex", "reason": "r"}),
        )
        .unwrap_err();
        assert!(held.contains("holds you"), "{held}");
        ok(
            &engine,
            "board.hold_master",
            json!({"project": "/p", "goal": "auth", "held": false}),
        );
        call(
            "assign_node",
            json!({"node": login, "agent": "codex", "model": "gpt-5",
                                   "reason": "codex is quicker at UI"}),
        )
        .unwrap();

        // It revises the graph, but not a running node.
        let running = call("revise_graph", json!({"remove": [schema], "reason": "r"})).unwrap_err();
        assert!(running.contains("ask the user"), "{running}");
        let revised = call("revise_graph", json!({
            "reason": "logout was missed",
            "add": [{"title": "Logout", "needs": [schema]}, {"title": "Check", "kind": "check", "after": [0]}],
            "needs": {login.to_string(): [schema]},
        })).unwrap();
        let added: Vec<i64> = revised["added"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_i64().unwrap())
            .collect();
        let goal = |engine: &Engine| {
            ok(
                engine,
                "board.goal",
                json!({"project": "/p", "goal": "auth"}),
            )
        };
        let node = |shown: &Value, id: i64| {
            shown["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(node(&goal(&engine), added[1])["needs"], json!([added[0]]));
        assert_eq!(node(&goal(&engine), added[1])["kind"], "check");
        call(
            "revise_graph",
            json!({"remove": [added[1]], "reason": "the check node is enough"}),
        )
        .unwrap();
        // A removed node is removed, not failed: the goal goes on.
        let shown = goal(&engine);
        assert_eq!(node(&shown, added[1])["shown"], "removed", "{shown}");
        assert_ne!(shown["status"], "failed", "{shown}");

        // Finished work is the user's to accept where the setting says so, and else the master's.
        ok(
            &engine,
            "board.set_setting",
            json!({"key": "who_accepts", "value": "user"}),
        );
        ok(
            &engine,
            "complete_card",
            json!({"session_id": asker, "card_id": schema, "summary": "done"}),
        );
        let verdict = call(
            "accept_node",
            json!({"node": schema, "reason": "tests pass"}),
        )
        .unwrap();
        assert_eq!(verdict["applied"], false, "{verdict}");
        ok(
            &engine,
            "board.set_setting",
            json!({"key": "who_accepts", "value": "master_except"}),
        );
        ok(
            &engine,
            "board.set_setting",
            json!({"key": "accept_paths", "value": "src/db.rs"}),
        );
        let kept = call(
            "accept_node",
            json!({"node": schema, "reason": "tests pass"}),
        )
        .unwrap();
        assert_eq!(
            kept["applied"], false,
            "a listed path is the user's: {kept}"
        );
        ok(
            &engine,
            "board.set_setting",
            json!({"key": "who_accepts", "value": "master"}),
        );
        assert_eq!(
            call(
                "accept_node",
                json!({"node": schema, "reason": "tests pass"})
            )
            .unwrap()["applied"],
            true
        );
        let early = call("complete_goal", json!({"summary": "s", "reason": "r"})).unwrap_err();
        assert!(early.contains("not done"), "{early}");

        // Vyne goes away and comes back over the same store: the master reads what it missed,
        // and only that.
        let missed_before = engine.lock().read().last_event().unwrap();
        drop(engine);
        let engine = engine_on(Store::open(&path).unwrap());
        ok(
            &engine,
            "board.message",
            json!({"project": "/p", "goal": "auth", "body": "Keep it small"}),
        );
        let mut args = json!({"wait_secs": 0, "session_id": master});
        let missed = engine.call("wait_events", args.clone()).unwrap();
        let ids: Vec<i64> = missed["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_i64().unwrap())
            .collect();
        assert!(ids.iter().all(|id| *id > 0), "{missed}");
        assert!(kinds(&missed).contains(&"message".to_owned()), "{missed}");
        assert!(
            kinds(&missed).contains(&"card.completed".to_owned()),
            "what came after its last read: {missed}"
        );
        assert!(
            !kinds(&missed).contains(&"plan.approved".to_owned()),
            "nothing it read before: {missed}"
        );
        assert!(
            ids.iter()
                .all(|id| *id <= engine.lock().read().last_event().unwrap())
        );
        assert!(missed_before > 0);
        args["wait_secs"] = json!(0);
        assert_eq!(
            kinds(&engine.call("wait_events", args).unwrap()),
            Vec::<String>::new()
        );
        let decisions = engine
            .lock()
            .read()
            .events(0, 500)
            .unwrap()
            .into_iter()
            .filter(|(_, _, kind, _)| kind == "decision")
            .count();
        assert!(decisions >= 6, "every decision is logged with its reason");
        drop(engine);
        let _ = std::fs::remove_file(&path);
    }

    /// The owner's words (2026-12-19): "When not marked as requiring my review admin should be
    /// able to mark a node as done".
    #[test]
    fn the_master_accepts_a_node_unless_it_is_marked_for_the_users_review() {
        let (engine, plan, master) = with_master();
        let call = |tool: &str, args: Value| {
            let mut args = args;
            args["session_id"] = json!(master);
            engine.call(tool, args)
        };
        let mark = |node: Value, on: bool| {
            engine.call(
                "board.mark_review",
                json!({"project": "/p", "goal": "auth", "node": node, "on": on}),
            )
        };
        let items = |push: bool| {
            json!([{"title": "Schema"}, {"title": "Push", "after": [0], "user_review": push},
                   {"title": "Docs"}, {"title": "Notes"}])
        };
        submit(&engine, master, items(true)).unwrap();
        // The mark is shown before the plan is approved, and the user sets one there too.
        let reviewers = || {
            let view = ok(
                &engine,
                "board.goal_view",
                json!({"project": "/p", "goal": "auth"}),
            );
            let mut all: Vec<(i64, String)> = ["nodes", "proposed"]
                .iter()
                .filter_map(|from| view[*from].as_array())
                .flatten()
                .filter(|node| node["kind"] != "plan" && !node["reviewer"].is_null())
                .map(|node| {
                    (
                        node["id"].as_i64().unwrap(),
                        node["reviewer"].as_str().unwrap().to_owned(),
                    )
                })
                .collect();
            all.sort_by_key(|(id, _)| id.abs());
            all.into_iter().map(|(_, who)| who).collect::<Vec<_>>()
        };
        assert_eq!(reviewers(), ["master", "user", "master", "master"]);
        mark(json!(-3), true).unwrap();
        assert!(mark(json!(-9), true).is_err());
        // Another proposal of the master's loses neither mark.
        act(&engine, plan, "send_back", Some("smaller"));
        submit(&engine, master, items(false)).unwrap();
        assert_eq!(reviewers(), ["master", "user", "user", "master"]);

        let made = act(&engine, plan, "accept", None)["made"].clone();
        let id = |at: usize| made[at].as_i64().unwrap();
        assert_eq!(reviewers(), ["master", "user", "user", "master"]);
        // No way round a mark: not by removing the node, nor by not needing it any more.
        for args in [
            json!({"remove": [id(1)], "reason": "r"}),
            json!({"user_review": [], "reason": "r"}),
        ] {
            assert!(call("revise_graph", args).is_err());
        }
        let added = call(
            "revise_graph",
            json!({"reason": "r", "add": [{"title": "Deploy", "needs": [id(1)]}],
                   "user_review": [id(3)]}),
        )
        .unwrap()["added"][0]
            .clone();
        let off = call(
            "revise_graph",
            json!({"reason": "r", "needs": {added.to_string(): []}}),
        )
        .unwrap_err();
        assert!(off.contains("marked for the user's review"), "{off}");
        assert_eq!(reviewers(), ["master", "user", "user", "user", "master"]);

        let finish = |node: i64| {
            let session = worker(&engine, node);
            ok(
                &engine,
                "complete_card",
                json!({"session_id": session, "card_id": node, "summary": "done"}),
            )
        };
        let needs_you = || {
            ok(&engine, "board.goals", json!({}))["goals"][0]["need_you"]
                .as_u64()
                .unwrap()
        };
        // Unmarked: it waits for the master, who is told at its prompt, and not for the user.
        assert_eq!(finish(id(0))["reviewed_by"], "the goal's master");
        assert_eq!(
            (needs_you(), goal(&engine)["status"].clone()),
            (0, json!("running"))
        );
        let hook = |engine: &Engine| {
            engine
                .lock()
                .transaction(|tx| {
                    let run = tx.read().runs()?.into_iter().find(|run| run.role == MASTER);
                    tx.set_run_hook(run.unwrap().id, "stop", 1_000)
                })
                .unwrap();
        };
        hook(&engine);
        let remind = || {
            engine
                .lock()
                .transaction(|tx| engine.context_at(1_000).remind_masters(tx))
                .unwrap();
            let told = goal(&engine)["messages"].clone();
            let told = told.as_array().unwrap().iter().filter(|one| {
                one["body"].as_str().unwrap().starts_with(TO_REVIEW) && !one["from_run"].is_null()
            });
            told.count()
        };
        assert_eq!((remind(), remind()), (1, 1), "once for each node");
        // Held, it cannot: then the node is the user's.
        let hold = |held: bool| {
            ok(
                &engine,
                "board.hold_master",
                json!({"project": "/p", "goal": "auth", "held": held}),
            );
        };
        hold(true);
        assert_eq!(needs_you(), 1);
        hold(false);
        assert_eq!(
            call("accept_node", json!({"node": id(0), "reason": "r"})).unwrap()["applied"],
            true
        );

        // Marked: it waits for the user, the master's verdict a recommendation, whatever the
        // setting says; and only the user takes the mark off.
        ok(
            &engine,
            "board.set_setting",
            json!({"key": "who_accepts", "value": "master"}),
        );
        assert_eq!(finish(id(2))["reviewed_by"], "the user");
        assert_eq!(needs_you(), 1);
        let said = call("accept_node", json!({"node": id(2), "reason": "r"})).unwrap();
        assert_eq!(said["applied"], false, "{said}");
        assert!(said["note"].as_str().unwrap().contains("marked"), "{said}");
        let by_master = json!({"node": id(2), "action": "accept", "by": "master"});
        assert!(engine.call("board.node_action", by_master).is_err());
        mark(json!(id(2)), false).unwrap();
        assert_eq!(needs_you(), 0);
        let said = call("accept_node", json!({"node": id(2), "reason": "r"})).unwrap();
        assert_eq!(said["applied"], true, "{said}");
        assert!(
            mark(json!(id(2)), true).is_err(),
            "a done node has no review"
        );

        // The whole goal at once, with the nodes to come; done ones are as they were.
        mark(Value::Null, false).unwrap();
        assert_eq!(reviewers(), ["master", "master", "master"]);
        mark(Value::Null, true).unwrap();
        ok(
            &engine,
            "board.add_node",
            json!({"project": "/p", "goal": "auth", "title": "More"}),
        );
        assert_eq!(reviewers(), ["user", "user", "user", "user"]);
        // Every node being marked, the master may change the graph: what it adds is marked too.
        let swapped = json!({"remove": [id(3)], "add": [{"title": "Notes 2"}], "reason": "r"});
        call("revise_graph", swapped).unwrap();
        assert_eq!(reviewers(), ["user", "user", "user", "user"]);
    }

    #[test]
    fn a_goal_with_no_master_has_its_first_one_started_by_r_not_refused() {
        let engine = engine_on(Store::in_memory().unwrap());
        let call = |tool: &str, args: Value| engine.call(tool, args);
        call(
            "board.set_setting",
            json!({"key": "agent_program:claude-code", "value": "/usr/bin/false"}),
        )
        .unwrap();
        call(
            "board.set_deliverable",
            json!({"project": "/p", "deliverable": {"title": "Auth", "slug": "auth"}}),
        )
        .unwrap();
        // It waits: no master, so the list says so.
        let listed = call("board.goals", json!({})).unwrap();
        assert_eq!(listed["goals"][0]["status"], "waiting");
        // /p is no checkout, so the master cannot start here; what matters is that it is tried.
        let said = call(
            "board.replace_master",
            json!({"project": "/p", "goal": "auth"}),
        )
        .unwrap_err()
        .to_string();
        assert!(said.contains("no checkout of goal auth"), "{said}");
    }

    #[test]
    fn a_goal_starts_from_the_branch_it_was_made_with_and_an_old_one_from_the_default() {
        let root = std::env::temp_dir().join(format!("vbase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&["branch", "release"]);
        git(&["checkout", "-q", "release"]);
        git(&["commit", "-q", "--allow-empty", "-m", "on release"]);
        git(&["checkout", "-q", "main"]);
        let p = root.to_string_lossy().into_owned();
        let engine = engine_on(Store::in_memory().unwrap());
        let call = |tool: &str, args: Value| engine.call(tool, args);
        call(
            "board.set_setting",
            json!({"key": "agent_program:claude-code", "value": "/usr/bin/false"}),
        )
        .unwrap();
        let branches = call("board.branches", json!({"project": p})).unwrap();
        assert_eq!(
            branches,
            json!({"git": true, "default": "main", "branches": ["main", "release"]})
        );
        let none = call("board.branches", json!({"project": "/nowhere/at/all"})).unwrap();
        assert_eq!(none["git"], false);
        // A branch that is not there is refused, and no goal is made.
        let said = call(
            "board.new_goal",
            json!({"project": p, "title": "Fix", "base": "nope"}),
        )
        .unwrap_err();
        assert!(said.contains("no branch nope"), "{said}");
        let made = call(
            "board.new_goal",
            json!({"project": p, "title": "Fix", "base": "release"}),
        )
        .unwrap();
        assert_eq!(made["goal"], "fix");
        let view = call("board.goal_view", json!({"project": p, "goal": "fix"})).unwrap();
        assert_eq!(view["base"], "release");
        assert_eq!(
            git(&["rev-parse", "task/fix"]),
            git(&["rev-parse", "release"])
        );
        // A goal made before bases were kept starts from the default branch.
        call(
            "board.set_deliverable",
            json!({"project": p, "deliverable": {"title": "Old", "slug": "old"}}),
        )
        .unwrap();
        let _ = call("board.replace_master", json!({"project": p, "goal": "old"}));
        let view = call("board.goal_view", json!({"project": p, "goal": "old"})).unwrap();
        assert_eq!(view["base"], Value::Null);
        assert_eq!(git(&["rev-parse", "task/old"]), git(&["rev-parse", "main"]));
        let _ = std::fs::remove_dir_all(&root);
    }
}
