//! Workers and how they coordinate (M54). A worker is a run with the role `worker` on one
//! node of a goal that has a master, in the node's own worktree.
//!
//! - **Dispatch.** On the engine's beat, each ready node of an approved goal that is not held
//!   gets a worker, with the agent the master chose (else Claude Code), up to *Agents at once*.
//!   An external agent of the chosen kind can still take one with `next_work`.
//! - **Isolation.** The goal's branch is `task/<goal>`; a node works on `task/<goal>-node-<id>`
//!   in `.vyne/worktrees/<goal>.nodes/<id>`, made from the goal's branch when it starts.
//!   Accepting a node merges it into the goal's branch; a conflict blocks it instead, as a
//!   `conflict` event for the master, which retries it with a note (the fixer is the node's
//!   next run, in the same worktree, which brings the goal in with `update_from_goal`).
//! - **Handoffs.** `complete_card` takes a `handoff`, which the nodes after it get in
//!   `get_context`, with the goal, its context, their review note and messages to them.
//! - **Overlaps.** Nodes that may run side by side and name the same files are an `overlap`
//!   event when the plan is approved, and so are live worktrees that change the same files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use board_core::node::{self, NodeAction, NodeKind, NodeStatus};
use board_core::{Card, CardId, ProjectId, overlapping};
use board_store::Tx;
use serde_json::{Value, json};

use crate::goals::{nodes, ready};
use crate::master::{MASTER, plan_node, planned_files, with_board, with_board_env};
use crate::runs::RunStart;
use crate::{Context, Engine, Error, Result, max_agents};

/// The setting that names the program an agent kind runs as: `agent_program:<agent>`, an
/// absolute path. Without one, `claude-code` runs `claude` and `codex` runs `codex`.
pub const AGENT_PROGRAM: &str = "agent_program:";

/// The goal of a node whose goal has a master (a plan node), if it is one.
pub(crate) fn mastered(tx: &Tx<'_>, card: &Card) -> Result<Option<String>> {
    let Some(goal) = card.deliverable.as_deref() else {
        return Ok(None);
    };
    if card.kind == NodeKind::Plan {
        return Ok(None);
    }
    Ok(plan_node(tx, &card.project, goal)?.map(|_| goal.to_owned()))
}

/// A goal as agents are told of it (slug, title, description, criteria), and its context.
fn goal_about(tx: &Tx<'_>, project: &ProjectId, goal: &str) -> Result<(Value, Vec<Value>)> {
    let read = tx.read();
    let about: Value = read
        .deliverables(project)?
        .into_iter()
        .find(|row| row.slug == goal)
        .and_then(|row| serde_json::from_str(&row.data).ok())
        .unwrap_or(Value::Null);
    let context = read
        .context(project, goal)?
        .into_iter()
        .map(|item| json!({"kind": item.kind.as_str(), "title": item.title, "body": item.body}))
        .collect();
    Ok((
        json!({"slug": goal, "title": about["title"], "description": about["description"],
               "criteria": about["criteria"]}),
        context,
    ))
}

/// The agent and model chosen for a node: the master's (or the user's) pick, else Claude Code.
pub(crate) fn chosen(tx: &Tx<'_>, card: &Card) -> Result<(String, Option<String>)> {
    let Some(data) = tx.read().assignment(card.id)? else {
        return Ok(("claude-code".to_owned(), None));
    };
    let picked: board_core::Assignment = serde_json::from_str(&data)
        .map_err(|error| Error::refused(format!("a node's assignment is damaged: {error}")))?;
    Ok((picked.agent, picked.model))
}

/// The program an agent kind runs as, if the board can start it.
pub(crate) fn program(tx: &Tx<'_>, agent: &str) -> Result<Option<String>> {
    if let Some(path) = tx.read().setting(&format!("{AGENT_PROGRAM}{agent}"))? {
        return Ok(Some(path));
    }
    Ok(match agent {
        "claude-code" => Some("claude".to_owned()),
        "codex" => Some("codex".to_owned()),
        "opencode" => Some("opencode".to_owned()),
        _ => None,
    })
}

/// What a worker is told when it starts.
fn prompt(goal: &str, card: &Card) -> String {
    format!(
        "You are a worker on node #{id} \"{title}\" of the goal {goal}, which a master agent runs. \
         Call sync_start, then get_context: it holds the goal, your node, the handoffs of the \
         nodes yours needs, the master's messages and any review note. Work only in this \
         directory, your node's own worktree, and commit your work there. Say what you are doing \
         with report_status and report_step. If you are stuck, ask_user: the master answers. \
         Work you find outside your node goes to report_new_work. If you need what other nodes \
         merged since you started, call update_from_goal. When you are done, call complete_card \
         with a summary and a handoff for the nodes after yours: the goal's master, or the user \
         where the node is marked for their review, then checks it. If you cannot do it, fail_card. \
         Then exit.",
        id = card.id.0,
        title = card.title,
    )
}

/// A node a worker is started on.
struct Start {
    node: Card,
    goal: String,
    root: PathBuf,
    agent: String,
    model: Option<String>,
    program: String,
    /// The machine it runs on, empty for this one (M57).
    host: String,
}

impl Start {
    /// Its model, if one was chosen, and its first prompt.
    fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(model) = self.model.as_deref().filter(|model| !model.is_empty()) {
            args.extend(["--model".to_owned(), model.to_owned()]);
        }
        // Its bare word is a folder.
        if board_host::is_opencode(&self.program) {
            args.push("--prompt".to_owned());
        }
        args.push(prompt(&self.goal, &self.node));
        args
    }
}

/// Pairs of a goal's nodes that may run side by side (neither needs the other, however far)
/// and name the same files, by `files_of`.
pub(crate) fn overlaps(
    all: &[Card],
    files_of: impl Fn(&Card) -> Vec<String>,
) -> Vec<(CardId, CardId, Vec<String>)> {
    let needs: BTreeMap<CardId, Vec<CardId>> = all
        .iter()
        .map(|card| (card.id, card.needs.clone()))
        .collect();
    let before = |from: CardId| -> BTreeSet<CardId> {
        let mut seen = BTreeSet::new();
        let mut left = vec![from];
        while let Some(at) = left.pop() {
            for need in needs.get(&at).into_iter().flatten() {
                if seen.insert(*need) {
                    left.push(*need);
                }
            }
        }
        seen
    };
    let work: Vec<&Card> = all
        .iter()
        .filter(|card| card.kind != NodeKind::Plan)
        .collect();
    let mut found = Vec::new();
    for (at, one) in work.iter().enumerate() {
        for other in &work[at + 1..] {
            if before(one.id).contains(&other.id) || before(other.id).contains(&one.id) {
                continue;
            }
            let shared = overlapping(&files_of(one), &files_of(other));
            if !shared.is_empty() {
                found.push((one.id, other.id, shared));
            }
        }
    }
    found
}

impl Context<'_> {
    /// The project's root, from Vyne's projects, or the project's own path if it is a git
    /// repository (an engine with no registry: tests, and `vyne mcp` alone).
    pub(crate) fn root_of(&self, project: &ProjectId) -> Option<PathBuf> {
        self.root(project).or_else(|| {
            let path = PathBuf::from(&project.0);
            path.join(".git").exists().then_some(path)
        })
    }

    /// The worktree of a node whose goal has a master, made if it is not there.
    pub(crate) fn node_worktree(&self, tx: &Tx<'_>, card: &Card) -> Result<Option<PathBuf>> {
        let (Some(goal), Some(root)) = (mastered(tx, card)?, self.root_of(&card.project)) else {
            return Ok(None);
        };
        board_git::ensure_node(&root, &goal, card.id.0)
            .map(Some)
            .map_err(|error| {
                Error::refused(format!("the worktree of node #{}: {error}", card.id.0))
            })
    }

    /// What accepting a node does: a node of a goal with a master is merged into the goal's
    /// branch first, and a conflict blocks it instead (`MergeConflict`). Others are accepted.
    pub(crate) fn accepting(&self, tx: &Tx<'_>, card: &Card) -> Result<NodeAction> {
        let Some(goal) = mastered(tx, card)? else {
            return Ok(NodeAction::Accept);
        };
        let Some(root) = self.root_of(&card.project) else {
            return Ok(NodeAction::Accept);
        };
        // Work done on another machine is brought here first: its branch fetched, after what
        // its worktree there left uncommitted is committed, so it is merged as work done here.
        // shortcut: `ssh` and `git fetch` run under the store's lock, as the merge here does;
        // accepting is the user's one key, not a beat.
        let remote = tx
            .read()
            .runs()?
            .into_iter()
            .rev()
            .find(|run| run.node == card.id)
            .and_then(|run| run.host.map(|host| (host, run.worktree)));
        if let Some((host, worktree)) = &remote {
            let remotes = self.remotes.ok_or_else(|| {
                Error::refused(format!(
                    "node #{} was worked on {host}, which this engine cannot reach",
                    card.id.0
                ))
            })?;
            remotes
                .bring(host, worktree, &root, &goal, card.id.0)
                .map_err(|why| {
                    Error::refused(format!(
                        "node #{}'s work could not be brought from {host}: {why}",
                        card.id.0
                    ))
                })?;
        }
        // A node worked outside its worktree (an external agent's) has nothing to merge.
        let branch = board_git::node_branch(&goal, card.id.0);
        if !board_git::node_dir(&root, &goal, card.id.0).exists()
            && !board_git::has_branch(&root, &branch)
        {
            return Ok(NodeAction::Accept);
        }
        match board_git::merge_node(&root, &goal, card.id.0) {
            Ok(board_git::Merged::Clean) => {
                let _ = board_git::remove_node(&root, &goal, card.id.0);
                if let (Some((host, worktree)), Some(remotes)) = (&remote, self.remotes) {
                    remotes.forget(host, worktree);
                }
                tx.log(
                    self.now,
                    "node.merged",
                    None,
                    Some(card.id),
                    &json!({"goal": goal, "into": board_git::goal_branch(&goal)}),
                )?;
                Ok(NodeAction::Accept)
            }
            Ok(board_git::Merged::Conflict(files)) => {
                tx.log(
                    self.now,
                    node::events::CONFLICT,
                    None,
                    Some(card.id),
                    &json!({"goal": goal, "files": files,
                            "fix": "retry the node with a note: its next run brings the goal in \
                                    with update_from_goal and resolves the conflict"}),
                )?;
                Ok(NodeAction::MergeConflict)
            }
            Err(error) => Err(Error::refused(format!(
                "node #{} could not be merged into {}: {error}",
                card.id.0,
                board_git::goal_branch(&goal)
            ))),
        }
    }

    /// The files a node changed: in its worktree if it has one, else what it was planned to.
    pub(crate) fn changed_files(&self, tx: &Tx<'_>, card: &Card) -> Result<Vec<String>> {
        if let (Some(goal), Some(root)) = (mastered(tx, card)?, self.root_of(&card.project))
            && board_git::node_dir(&root, &goal, card.id.0).exists()
            && let Ok(files) = board_git::node_files(&root, &goal, card.id.0)
        {
            return Ok(files);
        }
        Ok(planned_files(card))
    }

    /// `update_from_goal`: brings the goal's branch into the node's worktree.
    pub(crate) fn update_from_goal(&self, tx: &Tx<'_>, card: &Card) -> Result<Value> {
        let (Some(goal), Some(root)) = (mastered(tx, card)?, self.root_of(&card.project)) else {
            return Err(Error::refused(format!(
                "card #{} is not a node of a goal with a master, so it has no goal to update from",
                card.id.0
            )));
        };
        let merged = board_git::update_node(&root, &goal, card.id.0)
            .map_err(|error| Error::refused(format!("update_from_goal: {error}")))?;
        Ok(match merged {
            board_git::Merged::Clean => json!({"updated": true}),
            board_git::Merged::Conflict(files) => json!({
                "updated": false,
                "conflicts": files,
                "hint": "the merge was aborted: change these files so they agree with the goal, \
                         commit, and call update_from_goal again",
            }),
        })
    }

    /// `report_new_work`: an event the goal's master reads, and decides on.
    pub(crate) fn report_new_work(
        &self,
        tx: &Tx<'_>,
        card: &Card,
        title: &str,
        why: &str,
        files: &[String],
    ) -> Result<Value> {
        let Some(goal) = mastered(tx, card)? else {
            return Err(Error::refused(format!(
                "card #{} is not a node of a goal with a master: add a card for the work instead",
                card.id.0
            )));
        };
        tx.log(
            self.now,
            "new_work",
            card.claim.map(|claim| claim.session),
            Some(card.id),
            &json!({"goal": goal, "title": title, "why": why, "files": files}),
        )?;
        Ok(json!({"reported": true, "to": "the goal's master"}))
    }

    /// What a worker on `card` is told by `get_context`, if its goal has a master.
    pub(crate) fn node_context(&self, tx: &Tx<'_>, card: &Card) -> Result<Option<Value>> {
        let Some(goal) = mastered(tx, card)? else {
            return Ok(None);
        };
        let read = tx.read();
        let (about, context) = goal_about(tx, &card.project, &goal)?;
        let mut needs = Vec::new();
        for need in &card.needs {
            if let Some(done) = read.card(*need)? {
                needs.push(json!({"node": done.id.0, "title": done.title,
                                  "status": done.node.as_str(), "handoff": done.handoff}));
            }
        }
        let runs: BTreeSet<i64> = read
            .runs()?
            .into_iter()
            .filter(|run| run.node == card.id)
            .map(|run| run.id)
            .collect();
        let messages: Vec<Value> = read
            .messages(&card.project, &goal)?
            .into_iter()
            .filter(|message| message.to_run.is_some_and(|run| runs.contains(&run)))
            .map(|message| json!({"body": message.body, "at_ms": message.at_ms}))
            .collect();
        Ok(Some(json!({
            "node": card.id.0,
            "title": card.title,
            "detail": card.detail,
            "goal": about,
            "goal_context": context,
            "needs": needs,
            "review": card.review,
            "reviewed_by": self.reviewer(tx, card)?,
            "messages": messages,
            "branch": board_git::node_branch(&goal, card.id.0),
        })))
    }

    /// Who looks at the node's work once it is done, in words for its worker.
    pub(crate) fn reviewer(&self, tx: &Tx<'_>, card: &Card) -> Result<&'static str> {
        let accepts = crate::swarm::Accepts::read(tx)?;
        Ok(match self.users_to_accept(tx, &accepts, card)? {
            Some(_) => "the user",
            None => "the goal's master",
        })
    }

    /// What a master on its goal's plan node `card` is told by `get_context`: the goal, its
    /// context, the plan's review note and the user's messages to the goal or its masters.
    pub(crate) fn master_context(&self, tx: &Tx<'_>, card: &Card) -> Result<Option<Value>> {
        let Some(goal) = card
            .deliverable
            .as_deref()
            .filter(|_| card.kind == NodeKind::Plan)
        else {
            return Ok(None);
        };
        let (about, context) = goal_about(tx, &card.project, goal)?;
        let read = tx.read();
        let masters: BTreeSet<i64> = read
            .runs()?
            .into_iter()
            .filter(|run| run.node == card.id)
            .map(|run| run.id)
            .collect();
        let messages: Vec<Value> = read
            .messages(&card.project, goal)?
            .into_iter()
            .filter(|message| {
                message.from_run.is_none()
                    && message.to_run.is_none_or(|run| masters.contains(&run))
            })
            .map(|message| json!({"body": message.body, "at_ms": message.at_ms}))
            .collect();
        Ok(Some(json!({
            "plan_node": card.id.0,
            "goal": about,
            "goal_context": context,
            "review": card.review,
            "messages": messages,
        })))
    }

    /// The ready nodes of goals with a master that an external agent of `agent` may take with
    /// `next_work`: those the master chose that kind of agent for, when the board cannot start
    /// that kind itself (it starts Claude Code, Codex and OpenCode, and any kind given a program).
    pub(crate) fn external_offers(
        &self,
        tx: &Tx<'_>,
        project: &ProjectId,
        agent: &str,
    ) -> Result<Vec<Card>> {
        if program(tx, agent)?.is_some() {
            return Ok(Vec::new());
        }
        let read = tx.read();
        let all = read.cards(Some(project))?;
        let mut offered = Vec::new();
        for card in &all {
            if card.node != NodeStatus::Open
                || card.claim.is_some()
                || mastered(tx, card)?.is_none()
                || read.has_live_run(card.id)?
            {
                continue;
            }
            let goal = card.deliverable.as_deref().unwrap_or_default();
            let siblings: Vec<Card> = all
                .iter()
                .filter(|other| other.deliverable.as_deref() == Some(goal))
                .cloned()
                .collect();
            if ready(card, &siblings) && approved(&siblings) && chosen(tx, card)?.0 == agent {
                offered.push(card.clone());
            }
        }
        Ok(offered)
    }
}

/// Whether a goal's plan was approved: its plan node is done.
fn approved(all: &[Card]) -> bool {
    all.iter()
        .any(|card| card.kind == NodeKind::Plan && card.node == NodeStatus::Done)
}

impl Engine {
    /// Starts workers on the ready nodes of approved goals with masters, up to *Agents at
    /// once*. Returns the runs started.
    pub(crate) fn dispatch(&self) -> Result<Vec<i64>> {
        let context = self.context_at((self.clock)());
        let starts: Vec<Start> = self.lock().transaction(|tx| {
            let read = tx.read();
            let busy = read
                .live_runs()?
                .iter()
                .filter(|run| run.role != MASTER)
                .count() as u64;
            let mut room = max_agents(&read)?.saturating_sub(busy);
            let mut starts = Vec::new();
            let plans: Vec<Card> = read
                .cards(None)?
                .into_iter()
                .filter(|card| card.kind == NodeKind::Plan && card.node == NodeStatus::Done)
                .collect();
            for plan in plans {
                let Some(goal) = plan.deliverable.clone() else {
                    continue;
                };
                if room == 0 {
                    break;
                }
                if read.goal_completed(&plan.project, &goal)?.is_some()
                    || read.held(&plan.project, &goal)?.is_some()
                {
                    continue;
                }
                let Some(root) = context.root_of(&plan.project) else {
                    continue;
                };
                let all = nodes(tx, &plan.project, &goal)?;
                for card in &all {
                    if room == 0 {
                        break;
                    }
                    if card.kind == NodeKind::Plan
                        || card.node != NodeStatus::Open
                        || card.claim.is_some()
                        || !ready(card, &all)
                        || read.has_live_run(card.id)?
                    {
                        continue;
                    }
                    let host = context.host_of(tx, card)?;
                    let (agent, model) = chosen(tx, card)?;
                    // An agent the board cannot start is left to take it with next_work.
                    let Some(program) = program(tx, &agent)? else {
                        continue;
                    };
                    starts.push(Start {
                        node: card.clone(),
                        goal: goal.clone(),
                        root: root.clone(),
                        agent,
                        model,
                        program,
                        host,
                    });
                    room -= 1;
                }
            }
            Ok::<_, Error>(starts)
        })?;
        let mut started = Vec::new();
        for start in starts {
            let id = start.node.id;
            if !start.host.is_empty() {
                started.extend(self.start_remote_worker(&start)?);
                continue;
            }
            let worktree = match board_git::ensure_node(&start.root, &start.goal, id.0) {
                Ok(worktree) => worktree,
                Err(error) => {
                    self.note_failed(id, &start.goal, &error.to_string())?;
                    continue;
                }
            };
            let mut args = start.args();
            let mut env = BTreeMap::new();
            if let (Some(vyne), Some(socket)) =
                (self.vyne.as_deref(), self.server_socket.as_deref())
            {
                let project = &start.node.project.0;
                with_board_env(&start.program, vyne, socket, project, &mut env);
                args = with_board(&start.program, vyne, socket, project, args);
            }
            env.insert("VYNE_BOARD_ROLE".to_owned(), "worker".to_owned());
            match self.start_run(&RunStart {
                node: id.0,
                program: start.program.clone(),
                args,
                cwd: worktree.to_string_lossy().into_owned(),
                env,
                role: Some("worker".to_owned()),
                agent: Some(start.agent.clone()),
                model: start.model.clone(),
                host: None,
                goal: None,
            }) {
                Ok(said) => started.extend(said["run"].as_i64()),
                Err(error) => self.note_failed(id, &start.goal, &error.to_string())?,
            }
        }
        Ok(started)
    }

    /// A worker on another machine (M57): in the node's own worktree there, which
    /// `Remotes::start` makes from the goal's branch sent there (M58), with the board's tools.
    fn start_remote_worker(&self, start: &Start) -> Result<Option<i64>> {
        let id = start.node.id;
        let args = start.args();
        let mut env = BTreeMap::new();
        env.insert("VYNE_BOARD_ROLE".to_owned(), "worker".to_owned());
        match self.start_run(&RunStart {
            node: id.0,
            program: start.program.clone(),
            args,
            cwd: start.root.to_string_lossy().into_owned(),
            env,
            role: Some("worker".to_owned()),
            agent: Some(start.agent.clone()),
            model: start.model.clone(),
            host: Some(start.host.clone()),
            goal: Some(start.goal.clone()),
        }) {
            Ok(said) => Ok(said["run"].as_i64()),
            Err(error) => {
                self.note_failed(id, &start.goal, &error.to_string())?;
                Ok(None)
            }
        }
    }

    /// A worker that could not be started: an event for the master, and nothing else.
    fn note_failed(&self, node: CardId, goal: &str, why: &str) -> Result<()> {
        let now = (self.clock)();
        self.lock().transaction(|tx| {
            tx.log(
                now,
                "dispatch.failed",
                None,
                Some(node),
                &json!({"goal": goal, "why": why}),
            )?;
            Ok::<_, Error>(())
        })
    }

    /// Compares the files that live workers' worktrees changed; two nodes of a goal that
    /// change the same file are an `overlap` event, once for each pair and set of files.
    pub(crate) fn watch_overlaps(&self) -> Result<usize> {
        let context = self.context_at((self.clock)());
        let live: Vec<(String, PathBuf, Card)> = self.lock().transaction(|tx| {
            let mut live = Vec::new();
            for run in tx
                .read()
                .live_runs()?
                .into_iter()
                .filter(|run| run.role != MASTER)
            {
                let Some(card) = tx.read().card(run.node)? else {
                    continue;
                };
                let (Some(goal), Some(root)) =
                    (mastered(tx, &card)?, context.root_of(&card.project))
                else {
                    continue;
                };
                live.push((goal, root, card));
            }
            Ok::<_, Error>(live)
        })?;
        let mut changed: BTreeMap<CardId, Vec<String>> = BTreeMap::new();
        for (goal, root, card) in &live {
            if let Ok(files) = board_git::node_files(root, goal, card.id.0) {
                changed.insert(card.id, files);
            }
        }
        let mut by_goal: BTreeMap<String, Vec<Card>> = BTreeMap::new();
        for (goal, _, card) in live {
            by_goal.entry(goal).or_default().push(card);
        }
        let mut fresh = Vec::new();
        {
            let mut seen = self
                .overlaps
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (goal, cards) in &by_goal {
                for (one, other, files) in overlaps(cards, |card| {
                    changed.get(&card.id).cloned().unwrap_or_default()
                }) {
                    let key = format!("{}-{}:{}", one.0, other.0, files.join(","));
                    if seen.insert(key) {
                        fresh.push((goal.clone(), one, other, files));
                    }
                }
            }
        }
        if fresh.is_empty() {
            return Ok(0);
        }
        let now = (self.clock)();
        let count = fresh.len();
        self.lock().transaction(|tx| {
            for (goal, one, other, files) in &fresh {
                tx.log(
                    now,
                    node::events::OVERLAP,
                    None,
                    Some(*one),
                    &json!({"goal": goal, "nodes": [one.0, other.0], "files": files,
                            "when": "running"}),
                )?;
            }
            Ok::<_, Error>(())
        })?;
        Ok(count)
    }
}

/// The overlaps of a plan just made into nodes: logged once, for the master to decide.
pub(crate) fn log_planned_overlaps(tx: &Tx<'_>, now: u64, goal: &str, all: &[Card]) -> Result<()> {
    for (one, other, files) in overlaps(all, planned_files) {
        tx.log(
            now,
            node::events::OVERLAP,
            None,
            Some(one),
            &json!({"goal": goal, "nodes": [one.0, other.0], "files": files, "when": "plan"}),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use board_core::ProjectId;

    use super::*;

    fn node(id: i64, needs: &[i64], files: &[&str]) -> Card {
        let mut card = Card::new(CardId(id), ProjectId("/p".to_owned()), "n", "", 1);
        card.needs = needs.iter().copied().map(CardId).collect();
        card.detail =
            crate::master::with_files("", &files.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        card
    }

    #[test]
    fn only_nodes_that_may_run_side_by_side_overlap() {
        let all = [
            node(1, &[], &["src/db.rs"]),
            node(2, &[1], &["src/db.rs"]),
            node(3, &[], &["src/db.rs", "src/ui"]),
            node(4, &[3], &["src/ui/login.rs"]),
            node(5, &[2], &["README"]),
        ];
        let found = overlaps(&all, planned_files);
        let pairs: Vec<(i64, i64)> = found.iter().map(|(a, b, _)| (a.0, b.0)).collect();
        // 1 and 2 are in order; 3 runs beside both; 4 comes after 3 but beside nothing
        // that names its files; 5 is after 2, and so after 1.
        assert_eq!(pairs, [(1, 3), (2, 3)]);
        assert_eq!(found[0].2, ["src/db.rs"]);
    }

    #[test]
    fn a_worker_is_given_its_model_and_its_prompt_as_its_agent_takes_them() {
        let mut start = Start {
            node: node(7, &[], &[]),
            goal: "auth".to_owned(),
            root: PathBuf::new(),
            agent: "opencode".to_owned(),
            model: Some("a/b".to_owned()),
            program: "/x/opencode".to_owned(),
            host: "ssh:devbox".to_owned(),
        };
        let args = start.args();
        assert_eq!(args[..3], ["--model", "a/b", "--prompt"]);
        assert!(args[3].starts_with("You are a worker on node #7"));
        start.program = "codex".to_owned();
        assert_eq!(start.args()[1..3], ["a/b".to_owned(), args[3].clone()]);
    }
}
