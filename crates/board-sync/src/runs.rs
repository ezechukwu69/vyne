//! Agent runs (M51): starting an agent under a host that outlives Vyne, and the reconciler,
//! which finds every run again when the engine starts.
//!
//! The order of writes makes recovery safe: the row (`starting`) and `run.json` first, then
//! the host, which writes its pids. The reconciler runs when the engine opens, before any
//! command and so before lease expiry, and again whenever the runs are asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use board_core::CardId;
use board_core::node::{self, Actor, NodeAction};
use board_host::{Client, Exit, Proc};
use board_store::{NewRun, RunRow, RunState};
use serde_json::{Value, json};

use crate::{Engine, Error, Result};

/// A run still `starting` this long after it began, with no host, never got one.
pub const START_GRACE_MS: u64 = 30_000;
/// How long a run on another machine may go unheard from before it is lost (M58).
pub const REMOTE_SILENCE_MS: u64 = 5 * 60_000;

/// What the run directory shows of a live run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub state: RunState,
    /// From `exit.json`, or from the host's own answer.
    pub exit: Option<Exit>,
    /// The host answered on its socket that the agent runs.
    pub answers: bool,
    /// The agent's pid is alive and started when the agent did.
    pub agent_alive: bool,
    /// The host wrote `host.pid`.
    pub host_started: bool,
    pub age_ms: u64,
}

/// What the reconciler does with a live run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// The host is up: the run is (still) running.
    Reattach,
    /// The agent ended: record how.
    RecordExit(Exit),
    /// The host is gone but the agent lives with no terminal: kill its group; the run is lost.
    Orphan,
    /// Nothing is left.
    Lost,
    /// The host never started.
    Failed,
    /// Starting, and too soon to tell.
    Wait,
}

/// Starts and watches agents on other machines (M57). The process that hosts the engine gives
/// one: it readies the project there, installs this build and runs `vyne agent-host` over
/// `ssh`. The engine calls it outside its lock.
pub trait Remotes: Send + Sync {
    /// Readies `project` (a folder here) on `host`, in `root` there (the *Agents run on*
    /// folder, empty for the home folder). For a goal's `node` (its goal and id) it sends the
    /// goal's branch there and makes the node's worktree on its own branch, as one is made
    /// here (M58). It writes `run` to the run directory named `id` there (its `cwd` that
    /// worktree, else the project's folder, its arguments given the board's tools) and starts
    /// the host on it.
    fn start(
        &self,
        host: &str,
        project: &str,
        root: &str,
        id: i64,
        node: Option<(&str, i64)>,
        run: board_host::Run,
    ) -> std::result::Result<RemoteStarted, String>;
    /// What the run directory `dir` on `host` shows.
    fn observe(&self, host: &str, dir: &str) -> std::result::Result<RemoteSeen, String>;
    /// Brings a node's work back: commits what its worktree `worktree` on `host` left
    /// uncommitted, and fetches its branch into the project at `here` (M58).
    fn bring(
        &self,
        host: &str,
        worktree: &str,
        here: &Path,
        goal: &str,
        node: i64,
    ) -> std::result::Result<(), String>;
    /// Removes a merged node's worktree and branch on `host`. Best effort.
    fn forget(&self, host: &str, worktree: &str);
    /// A directory here whose host socket reaches the host of the run directory `dir` on
    /// `host`, so it is peeked at, typed to and opened as a run here is (M58). It may not
    /// answer yet: the forward is made in the background.
    fn here(&self, _host: &str, _dir: &str) -> Option<PathBuf> {
        None
    }
    /// Closes what `here` opened for the run directory `dir` on `host`: its run has ended.
    fn let_go(&self, _host: &str, _dir: &str) {}
}

/// Where the host of `run` is reached from here: its directory, or for a live run on another
/// machine the directory its socket is forwarded to.
pub(crate) fn near(remotes: Option<&dyn Remotes>, run: &RunRow) -> String {
    match (&run.host, remotes) {
        (Some(host), Some(remotes)) if run.state.is_live() => remotes
            .here(host, &run.dir)
            .map_or_else(|| run.dir.clone(), |dir| dir.to_string_lossy().into_owned()),
        _ => run.dir.clone(),
    }
}

/// Where a run on another machine was started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteStarted {
    /// Its run directory there.
    pub dir: String,
    /// Where its agent works there.
    pub worktree: String,
}

/// A run directory on another machine, as `Remotes::observe` found it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteSeen {
    pub exit: Option<Exit>,
    /// Its host still runs.
    pub alive: bool,
    /// Its host wrote `host.pid`.
    pub started: bool,
}

/// What has been seen of the runs on other machines, written by the threads that ask.
#[derive(Default)]
pub(crate) struct RemoteWatch {
    /// What each run's directory last showed.
    seen: BTreeMap<i64, RemoteSeen>,
    /// When each run's host last answered.
    heard: BTreeMap<i64, u64>,
    /// The runs being asked about now.
    asking: std::collections::BTreeSet<i64>,
}

/// The reconciler's decision, from what was observed alone.
pub fn decide(seen: &Observed) -> Action {
    if let Some(exit) = &seen.exit {
        Action::RecordExit(exit.clone())
    } else if seen.answers {
        Action::Reattach
    } else if seen.agent_alive {
        Action::Orphan
    } else if seen.state == RunState::Starting && seen.age_ms < START_GRACE_MS {
        Action::Wait
    } else if seen.state == RunState::Starting && !seen.host_started {
        Action::Failed
    } else {
        Action::Lost
    }
}

/// Looks at a run's directory and its host.
fn observe(run: &RunRow, now: u64) -> (Observed, Option<Proc>, Option<Proc>, Option<u64>) {
    let dir = Path::new(&run.dir);
    let host: Option<Proc> = board_host::read_json(&dir.join(board_host::HOST_PID));
    let agent: Option<Proc> = board_host::read_json(&dir.join(board_host::AGENT_PID));
    let mut exit: Option<Exit> = board_host::read_json(&dir.join(board_host::EXIT));
    let (mut answers, mut output_ms) = (false, None);
    if exit.is_none()
        && let Ok((running, said, printed)) =
            Client::connect(dir).and_then(|mut host| host.status())
    {
        answers = running;
        exit = said;
        output_ms = printed;
    }
    // The pid the row holds is the one to trust if the file is gone.
    let agent = agent.or_else(|| {
        run.agent_pid.map(|pid| Proc {
            pid,
            started: run.agent_started.clone(),
        })
    });
    let seen = Observed {
        state: run.state,
        agent_alive: !answers && exit.is_none() && agent.as_ref().is_some_and(Proc::alive),
        exit,
        answers,
        host_started: host.is_some(),
        age_ms: now.saturating_sub(run.started_ms),
    };
    (seen, host, agent, output_ms)
}

impl Engine {
    pub(crate) fn runs_dir(&self) -> Option<&Path> {
        self.runs.as_deref()
    }

    /// Looks at the live runs on other machines, one `ssh` each, outside the lock: the beat
    /// does, so that the reconciles every screen asks for stay quick.
    /// Asks each live run's host on another machine what its directory shows, each on a
    /// thread of its own, so a slow or silent host holds up neither the beat nor the other
    /// runs; a run still being asked about is not asked again. Returns the threads (the beat
    /// lets them go; tests wait on them).
    pub(crate) fn watch_remote(&self) -> Result<Vec<std::thread::JoinHandle<()>>> {
        let Some(remotes) = &self.remotes else {
            return Ok(Vec::new());
        };
        let live: Vec<RunRow> = self
            .lock()
            .read()
            .live_runs()?
            .into_iter()
            .filter(|run| run.host.is_some())
            .collect();
        let mut watch = self
            .remote_seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ids: Vec<i64> = live.iter().map(|run| run.id).collect();
        watch.seen.retain(|id, _| ids.contains(id));
        watch.heard.retain(|id, _| ids.contains(id));
        let mut asked = Vec::new();
        for run in live {
            if !watch.asking.insert(run.id) {
                continue;
            }
            let (remotes, shared, clock) = (
                remotes.clone(),
                self.remote_seen.clone(),
                self.clock.clone(),
            );
            let host = run.host.unwrap_or_default();
            asked.push(std::thread::spawn(move || {
                let found = remotes.observe(&host, &run.dir);
                let mut watch = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                watch.asking.remove(&run.id);
                // A host that cannot be reached says nothing: the run waits, until it is lost.
                if let Ok(found) = found {
                    watch.seen.insert(run.id, found);
                    watch.heard.insert(run.id, clock());
                }
            }));
        }
        Ok(asked)
    }

    /// Finds every live run again: reattaches, records exits, kills orphans and marks the
    /// lost. Returns the run directories that have no row.
    pub fn reconcile(&self) -> Result<Vec<PathBuf>> {
        let live = self.lock().read().live_runs()?;
        let now = (self.clock)();
        let (remote_seen, heard) = {
            let watch = self
                .remote_seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (watch.seen.clone(), watch.heard.clone())
        };
        let mut decided = Vec::new();
        for run in live {
            if run.host.is_some() {
                // A run on another machine is decided from what was last seen there; one whose
                // host has not answered for too long is lost, and frees its place.
                let last = heard.get(&run.id).copied().unwrap_or(run.started_ms);
                let silent = now.saturating_sub(last) > REMOTE_SILENCE_MS;
                let action = if silent {
                    Action::Lost
                } else {
                    remote_seen.get(&run.id).map_or(Action::Wait, |found| {
                        decide(&Observed {
                            state: run.state,
                            exit: found.exit.clone(),
                            answers: found.alive,
                            agent_alive: false,
                            host_started: found.started,
                            age_ms: now.saturating_sub(run.started_ms),
                        })
                    })
                };
                decided.push((run, action, None, None, None));
                continue;
            }
            let (seen, host, agent, output_ms) = observe(&run, now);
            let action = decide(&seen);
            if action == Action::Orphan
                && let Some(agent) = &agent
            {
                agent.kill_group();
            }
            decided.push((run, action, host, agent, output_ms));
        }
        // The runs on other machines that end here: what reaches them from here is closed.
        let ended: Vec<(String, String)> = decided
            .iter()
            .filter(|(_, action, ..)| !matches!(action, Action::Wait | Action::Reattach))
            .filter_map(|(run, ..)| Some((run.host.clone()?, run.dir.clone())))
            .collect();
        self.lock().transaction(|tx| {
            for (run, action, host, agent, output_ms) in &decided {
                // The poll that finds the run also says when its agent last printed.
                if let Some(at) = *output_ms
                    && run.output_ms.is_none_or(|before| at > before)
                {
                    tx.set_run_output(run.id, at)?;
                }
                if host.is_some() || agent.is_some() {
                    tx.set_run_pids(
                        run.id,
                        host.as_ref().map(|host| host.pid),
                        agent.as_ref().map(|agent| agent.pid),
                        agent.as_ref().and_then(|agent| agent.started.as_deref()),
                    )?;
                }
                let (state, kind, exit) = match action {
                    Action::Wait => continue,
                    Action::Reattach if run.state == RunState::Running => continue,
                    Action::Reattach => (RunState::Running, "run.running", None),
                    Action::RecordExit(exit) => (
                        RunState::Exited,
                        "run.exited",
                        Some((exit.code, exit.signal)),
                    ),
                    Action::Orphan => (RunState::Lost, "run.orphan_killed", None),
                    Action::Lost => (RunState::Lost, "run.lost", None),
                    Action::Failed => (RunState::Failed, "run.failed", None),
                };
                // Another reconcile got there first: no second event.
                if !tx.set_run_state(run.id, state, now, exit)? {
                    continue;
                }
                let mut why = fs::read_to_string(Path::new(&run.dir).join(board_host::FAILED)).ok();
                // The node follows its run: lost, it is ready again (blocked past the limit);
                // ended, as the exit rules say.
                // A master's end does not move its plan node: it has a count of its own, and
                // is started again (`restart_masters`).
                let moved = match action {
                    _ if run.role == crate::master::MASTER => None,
                    Action::RecordExit(exit) => tx
                        .read()
                        .card(run.node)?
                        .and_then(|card| node::on_exit(card.node, exit.code)),
                    Action::Orphan | Action::Lost | Action::Failed => Some(NodeAction::Lost),
                    _ => None,
                };
                let mut node_status = None;
                if let Some(moved) = moved
                    && let Some(mut card) = tx.read().card(run.node)?
                    && card.node_go(moved, Actor::Engine, true, now).is_ok()
                {
                    if moved == NodeAction::EndedSilently {
                        why = Some(format!(
                            "ended without reporting. Its last lines:\n{}",
                            last_lines(Path::new(&run.dir), 20)
                        ));
                    }
                    tx.save_card(&card)?;
                    node_status = Some(card.node.as_str());
                }
                tx.log(
                    now,
                    kind,
                    None,
                    Some(run.node),
                    &json!({ "run": run.id, "exit": exit, "why": why, "node": node_status }),
                )?;
            }
            Ok::<_, Error>(())
        })?;
        if let Some(remotes) = &self.remotes {
            for (host, dir) in &ended {
                remotes.let_go(host, dir);
            }
        }
        let ended = decided
            .iter()
            .filter(|(_, action, ..)| !matches!(action, Action::Wait | Action::Reattach));
        self.tidy_masters(&crate::worktrees::master_folders(
            ended.map(|(run, ..)| run),
        ))?;
        self.strays()
    }

    /// Run directories with no row: the store was restored from an older copy.
    fn strays(&self) -> Result<Vec<PathBuf>> {
        let Some(runs) = self.runs_dir() else {
            return Ok(Vec::new());
        };
        let known: BTreeSet<String> = self
            .lock()
            .read()
            .runs()?
            .into_iter()
            .map(|run| run.dir)
            .collect();
        let Ok(entries) = fs::read_dir(runs) else {
            return Ok(Vec::new());
        };
        let mut strays: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir() && !known.contains(&path.to_string_lossy().into_owned()))
            .collect();
        strays.sort();
        Ok(strays)
    }

    /// Starts an agent on a node under a host of its own. The row and `run.json` are written
    /// before the host starts.
    pub(crate) fn start_run(&self, start: &RunStart) -> Result<Value> {
        let remote = match start.host.as_deref() {
            Some(host) => match &self.remotes {
                Some(remotes) => Some((host, remotes)),
                None => {
                    return Err(Error::refused(format!(
                        "this engine cannot start agents on {host}: it has no way to reach \
                         other machines"
                    )));
                }
            },
            None => None,
        };
        let (Some(runs), Some(vyne)) = (self.runs_dir(), self.vyne.as_deref()) else {
            return Err(Error::refused(
                "this engine has no place for runs: it was not opened over a store file",
            ));
        };
        if start.program.is_empty() {
            return Err(Error::refused("the run needs a program"));
        }
        let cwd = PathBuf::from(&start.cwd);
        if !cwd.is_dir() {
            return Err(Error::refused(format!("{} is not a directory", start.cwd)));
        }
        let now = (self.clock)();
        let node = CardId(start.node);
        let (args, own) =
            if remote.is_none() && start.role.as_deref() == Some(crate::master::MASTER) {
                crate::master::with_session(&start.program, start.args.clone())
            } else {
                (start.args.clone(), None)
            };
        let (id, dir) = self.lock().transaction(|tx| {
            let Some(mut card) = tx.read().card(node)? else {
                return Err(Error::refused(format!("there is no node {}", start.node)));
            };
            // Its node starts with it, unless it already runs (a run started again). A master's
            // plan node is the goal's plan: once approved (done) it stays so.
            let master = start.role.as_deref() == Some(crate::master::MASTER);
            if card.node != node::NodeStatus::Running
                && !(master && card.node == node::NodeStatus::Done)
            {
                let all = match &card.deliverable {
                    Some(goal) => tx
                        .read()
                        .cards(Some(&card.project))?
                        .into_iter()
                        .filter(|other| other.deliverable.as_deref() == Some(goal))
                        .collect(),
                    None => vec![card.clone()],
                };
                let ready = crate::goals::ready(&card, &all);
                card.node_go(NodeAction::Start, Actor::Engine, ready, now)
                    .map_err(|error| Error::refused(error.to_string()))?;
                tx.save_card(&card)?;
            }
            let id = tx.new_run(&NewRun {
                node,
                role: start.role.clone().unwrap_or_else(|| "worker".to_owned()),
                agent: start.agent.clone().unwrap_or_else(|| "custom".to_owned()),
                model: start.model.clone(),
                dir: String::new(),
                worktree: start.cwd.clone(),
                started_ms: now,
                host: start.host.clone(),
            })?;
            let dir = runs.join(id.to_string());
            tx.set_run_dir(id, &dir.to_string_lossy())?;
            if let Some(own) = &own {
                tx.set_run_transcript(id, own, None)?;
            }
            if master {
                tx.set_run_remote(id, crate::remote_control::asked(&args))?;
            }
            tx.log(now, "run.starting", None, Some(node), &json!({ "run": id }))?;
            Ok((id, dir))
        })?;
        let mut env = start.env.clone();
        env.insert("VYNE_BOARD_RUN".to_owned(), id.to_string());
        // The user's installed hooks know no other way to this engine: without it, one started
        // with `--socket` would have them tell another engine of a run that is not its own.
        if let (None, Some(socket)) = (&remote, &self.server_socket) {
            env.insert(
                "VYNE_SOCKET".to_owned(),
                socket.to_string_lossy().into_owned(),
            );
        }
        // OpenCode runs no hooks: its host tells the board what its server says. On another
        // machine the words are those of the engine's socket there (`Remotes::start`).
        let hook = match &self.server_socket {
            Some(socket) if remote.is_none() && board_host::is_opencode(&start.program) => vec![
                board_integrations::claude_code::INJECTED.to_owned(),
                "--socket".to_owned(),
                socket.to_string_lossy().into_owned(),
            ],
            _ => Vec::new(),
        };
        let run = board_host::Run {
            hook,
            program: start.program.clone(),
            args,
            cwd,
            env,
            cols: 120,
            rows: 40,
        };
        let started = match remote {
            // There, the run directory is the remote's: the row is told it once it is made.
            Some((host, remotes)) => {
                // Read on its own: the store's lock must be let go before `ssh`, and before
                // the row is told the directory.
                let root = self.lock().read().setting(crate::AGENT_ROOT);
                root.map_err(std::io::Error::other)
                    .and_then(|root| {
                        let root = root.unwrap_or_default();
                        let node = start.goal.as_deref().map(|goal| (goal, start.node));
                        remotes
                            .start(host, &start.cwd, &root, id, node, run)
                            .map_err(std::io::Error::other)
                    })
                    .and_then(|there| {
                        self.lock()
                            .transaction(|tx| {
                                tx.set_run_dir(id, &there.dir)?;
                                tx.set_run_worktree(id, &there.worktree)
                            })
                            .map_err(std::io::Error::other)
                    })
            }
            None => fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&dir)
                .and_then(|()| board_host::write_json(&dir.join(board_host::RUN), &run))
                .and_then(|()| board_host::spawn(vyne, &dir)),
        };
        if let Err(error) = started {
            self.lock().transaction(|tx| {
                if !tx.set_run_state(id, RunState::Failed, now, None)? {
                    return Ok(());
                }
                if let Some(mut card) = tx.read().card(node)?
                    && card
                        .node_go(NodeAction::Lost, Actor::Engine, true, now)
                        .is_ok()
                {
                    tx.save_card(&card)?;
                }
                tx.log(
                    now,
                    "run.failed",
                    None,
                    Some(node),
                    &json!({ "run": id, "why": error.to_string() }),
                )
            })?;
            return Err(Error::refused(format!("the agent did not start: {error}")));
        }
        Ok(json!({ "run": id, "dir": dir }))
    }

    /// Every run, after reconciling, and the run directories with no row.
    pub(crate) fn list_runs(&self) -> Result<Value> {
        let strays = self.reconcile()?;
        let now = (self.clock)();
        let store = self.lock();
        let read = store.read();
        let mut runs = Vec::new();
        for run in read.runs()? {
            let node = read.card(run.node)?.map(|card| card.node);
            runs.push(json!({
                "id": run.id, "node": run.node.0, "role": run.role, "agent": run.agent,
                "dir": near(self.remotes.as_deref(), &run), "worktree": run.worktree,
                "state": run.state.as_str(), "host": run.host,
                "host_pid": run.host_pid,
                "agent_pid": run.agent_pid, "exit_code": run.exit_code,
                "exit_signal": run.exit_signal, "started_ms": run.started_ms,
                "ended_ms": run.ended_ms, "session": run.session, "report": run.report,
                "live": live_of(&run, node, now).as_str(), "paused": run.paused_ms.is_some(),
            }));
        }
        Ok(json!({ "runs": runs, "strays": strays }))
    }

    /// The last lines a run's agent printed, from its host, or from its log once the host is
    /// gone.
    pub(crate) fn run_tail(
        &self,
        id: i64,
        lines: usize,
        size: Option<(u16, u16)>,
    ) -> Result<Value> {
        let run = self
            .lock()
            .read()
            .run(id)?
            .ok_or_else(|| Error::refused(format!("there is no run {id}")))?;
        let near = near(self.remotes.as_deref(), &run);
        let dir = Path::new(&near);
        // A live run's screen as it shows, where the engine's host keeps one (Peek, M55);
        // else what it printed, escapes and all.
        if run.state.is_live()
            && let Some(text) = self.peek.as_ref().and_then(|peek| peek(dir, lines, size))
        {
            return Ok(json!({ "run": id, "text": text, "screen": true }));
        }
        let text = Client::connect(dir)
            .and_then(|mut host| host.tail(lines))
            .unwrap_or_else(|_| last_lines(dir, lines));
        Ok(json!({ "run": id, "text": text }))
    }
}

/// Whether an OpenCode agent waits for the user's answer, as its server says.
pub(crate) fn asks(run: &RunRow) -> bool {
    run.agent == "opencode" && run.hook.as_deref() == Some(node::Hook::Permission.as_str())
}

/// What a run's agent is doing, from its row and its node's status.
pub(crate) fn live_of(run: &RunRow, node: Option<node::NodeStatus>, now: u64) -> node::LiveState {
    let seen = node::Seen {
        exited: !run.state.is_live(),
        paused: run.paused_ms.is_some(),
        asked: node == Some(node::NodeStatus::Blocked),
        reported_ms: run.report_ms,
        hook: run
            .hook
            .as_deref()
            .and_then(node::Hook::parse)
            .zip(run.hook_ms),
        // OpenCode says when an answer came, and paints its screen while it waits for one.
        output_ms: run.output_ms.filter(|_| !asks(run)),
    };
    node::live_state(&seen, now)
}

/// The last lines of a run's log.
fn last_lines(dir: &Path, lines: usize) -> String {
    let log = fs::read(dir.join(board_host::LOG)).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let all: Vec<&str> = log.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The arguments of `board.run_start`.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct RunStart {
    pub node: i64,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub cwd: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub role: Option<String>,
    pub agent: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// The machine it runs on (M57), `None` for this one: `cwd` is then the project here,
    /// which `Remotes::start` readies there.
    #[serde(default)]
    pub host: Option<String>,
    /// The goal of the node, for a run on another machine: its worktree there is the node's.
    #[serde(default)]
    pub goal: Option<String>,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use board_core::node::NodeStatus;
    use board_store::Store;

    use super::*;
    use crate::Timing;

    /// A node with a running run whose directory holds `exit`, or nothing.
    fn node_with_run(engine: &Engine, name: &str, exit: Option<i32>) -> (CardId, i64) {
        let made = engine
            .call(
                "board.add_card",
                json!({"deliverable": "g", "project": "/p", "title": name}),
            )
            .unwrap();
        let node = CardId(made["card"]["id"].as_i64().unwrap());
        let dir = std::env::temp_dir().join(format!("vrun-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(board_host::LOG), "one\ntwo\n").unwrap();
        if let Some(code) = exit {
            let exit = Exit {
                code: Some(code),
                signal: None,
                at_ms: 1,
            };
            board_host::write_json(&dir.join(board_host::EXIT), &exit).unwrap();
        }
        let run = engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(node)?.unwrap();
                card.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                tx.save_card(&card)?;
                start_row(tx, node, &dir)
            })
            .unwrap();
        (node, run)
    }

    fn start_row(tx: &board_store::Tx<'_>, node: CardId, dir: &Path) -> Result<i64> {
        let id = tx.new_run(&NewRun {
            node,
            role: "worker".to_owned(),
            agent: "fake".to_owned(),
            model: None,
            dir: dir.to_string_lossy().into_owned(),
            worktree: "/p".to_owned(),
            started_ms: 1,
            host: None,
        })?;
        tx.set_run_state(id, RunState::Running, 1, None)?;
        Ok(id)
    }

    fn node_of(engine: &Engine, node: CardId) -> (NodeStatus, u32) {
        let card = engine.lock().read().card(node).unwrap().unwrap();
        (card.node, card.attempt)
    }

    /// A stand-in for the server's `ssh`: what it was asked to start, and what it says it sees.
    #[derive(Default)]
    struct Elsewhere {
        started: std::sync::Mutex<Vec<(String, String, i64, String)>>,
        seen: std::sync::Mutex<Option<RemoteSeen>>,
        forgotten: std::sync::Mutex<Vec<String>>,
        let_go: std::sync::Mutex<Vec<String>>,
    }

    /// Runs git in `dir` as a test's user.
    fn git(dir: &Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
    }

    impl Remotes for Elsewhere {
        fn start(
            &self,
            host: &str,
            project: &str,
            _root: &str,
            id: i64,
            node: Option<(&str, i64)>,
            run: board_host::Run,
        ) -> std::result::Result<RemoteStarted, String> {
            let asked = (host.to_owned(), project.to_owned(), id, run.program);
            self.started.lock().unwrap().push(asked);
            let (goal, node) = node.ok_or("no node")?;
            Ok(RemoteStarted {
                dir: format!("/home/u/runs/{id}"),
                worktree: format!("/home/u/p/.vyne/worktrees/{goal}.nodes/{node}"),
            })
        }

        /// Stands for the work done there: the node's branch, made here with a file.
        fn bring(
            &self,
            _host: &str,
            _worktree: &str,
            here: &Path,
            goal: &str,
            node: i64,
        ) -> std::result::Result<(), String> {
            let goal_branch = board_git::ensure_goal(here, goal).map_err(|e| e.to_string())?;
            let work = here.with_extension("there");
            let work_path = work.to_string_lossy().into_owned();
            let branch = board_git::node_branch(goal, node);
            git(
                here,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    &branch,
                    &work_path,
                    &goal_branch,
                ],
            );
            fs::write(work.join("there.txt"), "done there\n").unwrap();
            git(&work, &["add", "there.txt"]);
            git(&work, &["commit", "-q", "-m", "work there"]);
            git(here, &["worktree", "remove", "--force", &work_path]);
            Ok(())
        }

        fn forget(&self, _host: &str, worktree: &str) {
            self.forgotten.lock().unwrap().push(worktree.to_owned());
        }

        fn here(&self, host: &str, dir: &str) -> Option<PathBuf> {
            Some(PathBuf::from(format!("/near/{host}{dir}")))
        }

        fn let_go(&self, _host: &str, dir: &str) {
            self.let_go.lock().unwrap().push(dir.to_owned());
        }

        fn observe(&self, _host: &str, _dir: &str) -> std::result::Result<RemoteSeen, String> {
            self.seen
                .lock()
                .unwrap()
                .clone()
                .ok_or("no answer".to_owned())
        }
    }

    #[test]
    fn a_run_on_another_machine_starts_there_is_watched_on_the_beat_and_its_work_merged_here() {
        let elsewhere = Arc::new(Elsewhere::default());
        let mut engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| START_GRACE_MS * 10),
            Timing::default(),
        )
        .with_remotes(elsewhere.clone());
        let here = std::env::temp_dir().join(format!("vremote-{}", std::process::id()));
        let _ = fs::remove_dir_all(&here);
        fs::create_dir_all(&here).unwrap();
        let here = here.canonicalize().unwrap();
        git(&here, &["init", "-q", "-b", "main"]);
        fs::write(here.join("a.txt"), "one\n").unwrap();
        git(&here, &["add", "a.txt"]);
        git(&here, &["commit", "-q", "-m", "first"]);
        engine.runs = Some(here.join("runs"));
        engine.vyne = Some(PathBuf::from("/usr/bin/false"));
        let p = json!(here.to_string_lossy());
        engine
            .call(
                "board.set_deliverable",
                json!({"project": p, "deliverable": {"title": "Auth", "slug": "auth"}}),
            )
            .unwrap();
        let add = |title: &str, kind: Option<&str>| {
            engine
                .call(
                    "board.add_node",
                    json!({"project": p, "goal": "auth", "title": title, "kind": kind}),
                )
                .unwrap()["node"]["id"]
                .as_i64()
                .unwrap()
        };
        add("Plan", Some("plan"));
        let node = add("Schema", None);

        let started = engine
            .start_run(&RunStart {
                node,
                program: "claude".to_owned(),
                args: Vec::new(),
                cwd: here.to_string_lossy().into_owned(),
                env: BTreeMap::new(),
                role: None,
                agent: None,
                model: None,
                host: Some("ssh:devbox".to_owned()),
                goal: Some("auth".to_owned()),
            })
            .unwrap();
        let id = started["run"].as_i64().unwrap();
        let asked = elsewhere.started.lock().unwrap().clone();
        assert_eq!(
            asked,
            [(
                "ssh:devbox".to_owned(),
                here.to_string_lossy().into_owned(),
                id,
                "claude".to_owned()
            )]
        );
        let row = |engine: &Engine| engine.lock().read().run(id).unwrap().unwrap();
        assert_eq!(row(&engine).host.as_deref(), Some("ssh:devbox"));
        assert_eq!(row(&engine).dir, format!("/home/u/runs/{id}"));
        let there = format!("/home/u/p/.vyne/worktrees/auth.nodes/{node}");
        assert_eq!(row(&engine).worktree, there);
        // Nothing here for it: a reconcile between beats leaves it, far past the grace.
        assert!(!here.join("runs").join(id.to_string()).exists());
        engine.reconcile().unwrap();
        assert_eq!(row(&engine).state, RunState::Starting);
        // A host that does not answer leaves it too.
        for asked in engine.watch_remote().unwrap() {
            asked.join().unwrap();
        }
        engine.reconcile().unwrap();
        assert_eq!(row(&engine).state, RunState::Starting);

        *elsewhere.seen.lock().unwrap() = Some(RemoteSeen {
            exit: None,
            alive: true,
            started: true,
        });
        for asked in engine.watch_remote().unwrap() {
            asked.join().unwrap();
        }
        engine.reconcile().unwrap();
        assert_eq!(row(&engine).state, RunState::Running);

        // Its work is brought here, its branch merged into the goal's, its worktree there let go.
        let context = engine.context();
        let accepted = engine
            .lock()
            .transaction(|tx| {
                let card = tx.read().card(CardId(node))?.unwrap();
                context.accepting(tx, &card)
            })
            .unwrap();
        assert_eq!(accepted, NodeAction::Accept);
        let merged = std::process::Command::new("git")
            .arg("-C")
            .arg(&here)
            .args(["show", "task/auth:there.txt"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&merged.stdout), "done there\n");
        assert_eq!(*elsewhere.forgotten.lock().unwrap(), [there]);

        *elsewhere.seen.lock().unwrap() = Some(RemoteSeen {
            exit: Some(Exit {
                code: Some(0),
                signal: None,
                at_ms: 5,
            }),
            alive: false,
            started: true,
        });
        for asked in engine.watch_remote().unwrap() {
            asked.join().unwrap();
        }
        engine.reconcile().unwrap();
        assert_eq!(row(&engine).state, RunState::Exited);
        let _ = fs::remove_dir_all(&here);
        let _ = fs::remove_dir_all(here.with_extension("there"));
    }

    #[test]
    fn on_another_machine_each_ready_node_starts_in_a_worktree_of_its_own_and_a_silent_one_is_lost()
    {
        let elsewhere = Arc::new(Elsewhere::default());
        let clock = Arc::new(std::sync::atomic::AtomicU64::new(1_000));
        let time = clock.clone();
        let mut engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(move || time.load(std::sync::atomic::Ordering::SeqCst)),
            Timing::default(),
        )
        .with_remotes(elsewhere.clone());
        let here = std::env::temp_dir().join(format!("vremote-two-{}", std::process::id()));
        fs::create_dir_all(here.join(".git")).unwrap();
        engine.runs = Some(here.join("runs"));
        engine.vyne = Some(PathBuf::from("/usr/bin/false"));
        let p = json!(here.to_string_lossy());
        let call = |tool: &str, args: Value| engine.call(tool, args).unwrap();
        call(
            "board.set_setting",
            json!({"key": "agent_host", "value": "ssh:devbox"}),
        );
        call(
            "board.set_setting",
            json!({"key": "agent_program:claude-code", "value": "/usr/bin/false"}),
        );
        call(
            "board.set_deliverable",
            json!({"project": p, "deliverable": {"title": "Auth", "slug": "auth"}}),
        );
        let add = |title: &str, kind: Option<&str>| {
            call(
                "board.add_node",
                json!({"project": p, "goal": "auth", "title": title, "kind": kind}),
            )["node"]["id"]
                .as_i64()
                .unwrap()
        };
        let plan = add("Plan", Some("plan"));
        add("Schema", None);
        add("Login", None);
        engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(CardId(plan))?.unwrap();
                card.node = NodeStatus::Done;
                tx.save_card(&card)
            })
            .unwrap();

        // Two ready nodes: both start, each in its own worktree there; the next beat starts none.
        assert_eq!(engine.dispatch().unwrap().len(), 2);
        assert_eq!(engine.dispatch().unwrap().len(), 0);
        let worktrees: Vec<String> = engine
            .lock()
            .read()
            .runs()
            .unwrap()
            .into_iter()
            .map(|run| run.worktree)
            .collect();
        assert_eq!(worktrees.len(), 2);
        assert_ne!(worktrees[0], worktrees[1]);
        // A live one is reached, peeked at and opened through the directory near here.
        let listed = engine.list_runs().unwrap();
        let dir = listed["runs"][0]["dir"].as_str().unwrap();
        assert!(dir.starts_with("/near/ssh:devbox/home/u/runs/"), "{dir}");

        // Their host never answers: within the limit they wait, past it they are lost.
        let lost = |engine: &Engine| {
            for asked in engine.watch_remote().unwrap() {
                asked.join().unwrap();
            }
            engine.reconcile().unwrap();
            let runs = engine.lock().read().runs().unwrap();
            runs.iter()
                .filter(|run| run.state == RunState::Lost)
                .count()
        };
        clock.store(
            1_000 + REMOTE_SILENCE_MS,
            std::sync::atomic::Ordering::SeqCst,
        );
        assert_eq!(lost(&engine), 0);
        assert!(elsewhere.let_go.lock().unwrap().is_empty());
        clock.store(
            2_000 + REMOTE_SILENCE_MS,
            std::sync::atomic::Ordering::SeqCst,
        );
        assert_eq!(lost(&engine), 2);
        // Lost, their forwards here are closed.
        assert_eq!(elsewhere.let_go.lock().unwrap().len(), 2);
        let _ = fs::remove_dir_all(&here);
    }

    #[test]
    fn the_node_follows_its_run_when_it_is_lost_or_ends() {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| START_GRACE_MS * 10),
            Timing::default(),
        );
        let (lost, _) = node_with_run(&engine, "lost", None);
        let (silent, _) = node_with_run(&engine, "silent", Some(0));
        let (broken, _) = node_with_run(&engine, "broken", Some(3));
        let (reported, _) = node_with_run(&engine, "reported", Some(0));
        engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(reported)?.unwrap();
                card.node_go(NodeAction::Complete, Actor::Agent, true, 2)
                    .unwrap();
                tx.save_card(&card)
            })
            .unwrap();

        engine.reconcile().unwrap();
        assert_eq!(
            node_of(&engine, lost),
            (NodeStatus::Open, 1),
            "lost: ready again"
        );
        assert_eq!(node_of(&engine, silent).0, NodeStatus::Blocked);
        assert_eq!(node_of(&engine, broken).0, NodeStatus::Failed);
        assert_eq!(node_of(&engine, reported).0, NodeStatus::NeedsReview);
        let events = engine.lock().read().events(0, 100).unwrap();
        let why = events
            .iter()
            .find(|(_, _, kind, data)| kind == "run.exited" && data["node"] == "blocked")
            .map(|(_, _, _, data)| data["why"].as_str().unwrap().to_owned())
            .unwrap();
        assert!(
            why.starts_with("ended without reporting") && why.contains("two"),
            "{why}"
        );

        // Reconciling again changes nothing.
        engine.reconcile().unwrap();
        assert_eq!(node_of(&engine, lost), (NodeStatus::Open, 1));
        for name in ["lost", "silent", "broken", "reported"] {
            let dir = std::env::temp_dir().join(format!("vrun-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn retrying_a_node_whose_worker_is_still_there_stops_it_and_readies_the_node() {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| START_GRACE_MS * 10),
            Timing::default(),
        );
        // The owner's node #2: its worker asked, then sat idle, its run still running.
        let (asked, run) = node_with_run(&engine, "asked", None);
        let (running, other) = node_with_run(&engine, "idle", None);
        engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(asked)?.unwrap();
                card.node_go(NodeAction::Ask, Actor::Agent, true, 2)
                    .unwrap();
                tx.save_card(&card)
            })
            .unwrap();
        let retry = |node: CardId| {
            engine
                .call(
                    "board.node_action",
                    json!({"node": node.0, "action": "retry", "by": "user"}),
                )
                .unwrap()
        };
        for (node, run) in [(asked, run), (running, other)] {
            let said = retry(node);
            // There is no host here to stop: that it was asked to is the proof.
            assert!(said["host"].is_string(), "{said}");
            assert_eq!(said["node"]["node"], "open", "{said}");
            assert_eq!(node_of(&engine, node), (NodeStatus::Open, 0));
            let events = engine.lock().read().events(0, 100).unwrap();
            assert!(
                events
                    .iter()
                    .any(|(_, _, kind, data)| kind == "user_action" && data["stopped"] == run),
                "{events:?}"
            );
        }
        // A node accepted while its worker waits (Claude Code does not exit after
        // complete_card): the worker is stopped too, so it holds no slot of *Agents at once*.
        let (finished, _) = node_with_run(&engine, "finished", None);
        engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(finished)?.unwrap();
                card.node_go(NodeAction::Complete, Actor::Agent, true, 2)
                    .unwrap();
                tx.save_card(&card)
            })
            .unwrap();
        let said = engine
            .call(
                "board.node_action",
                json!({"node": finished.0, "action": "accept", "by": "user"}),
            )
            .unwrap();
        assert_eq!(said["node"]["node"], "done", "{said}");
        assert!(
            said["host"].is_string(),
            "its worker was asked to stop: {said}"
        );
        // A node sent back while its worker waits: the worker is stopped, else the node stays
        // ready for ever, as the dispatcher starts no node with a live run (a live test).
        let (back, _) = node_with_run(&engine, "back", None);
        engine
            .lock()
            .transaction(|tx| {
                let mut card = tx.read().card(back)?.unwrap();
                card.node_go(NodeAction::Complete, Actor::Agent, true, 2)
                    .unwrap();
                tx.save_card(&card)
            })
            .unwrap();
        let said = engine
            .call(
                "board.node_action",
                json!({"node": back.0, "action": "send_back", "by": "user", "note": "again"}),
            )
            .unwrap();
        assert_eq!(said["node"]["node"], "open", "{said}");
        assert!(
            said["host"].is_string(),
            "its worker was asked to stop: {said}"
        );
        // Its host says it exited: the node stays ready, for the dispatcher to start anew.
        let dir = std::env::temp_dir().join(format!("vrun-{}-asked", std::process::id()));
        let exit = Exit {
            code: Some(0),
            signal: None,
            at_ms: 3,
        };
        board_host::write_json(&dir.join(board_host::EXIT), &exit).unwrap();
        engine.reconcile().unwrap();
        assert_eq!(node_of(&engine, asked), (NodeStatus::Open, 0));
        assert!(!engine.lock().read().has_live_run(asked).unwrap());
        for name in ["asked", "idle", "finished", "back"] {
            let dir = std::env::temp_dir().join(format!("vrun-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_node_whose_runs_keep_getting_lost_is_blocked_after_the_limit() {
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| START_GRACE_MS * 10),
            Timing::default(),
        );
        let (node, _) = node_with_run(&engine, "again", None);
        let dir = std::env::temp_dir().join(format!("vrun-{}-again", std::process::id()));
        for attempt in 1..node::LOST_LIMIT {
            engine.reconcile().unwrap();
            assert_eq!(node_of(&engine, node), (NodeStatus::Open, attempt));
            engine
                .lock()
                .transaction(|tx| {
                    let mut card = tx.read().card(node)?.unwrap();
                    card.node_go(NodeAction::Start, Actor::Engine, true, 3)
                        .unwrap();
                    tx.save_card(&card)?;
                    start_row(tx, node, &dir)
                })
                .unwrap();
        }
        engine.reconcile().unwrap();
        assert_eq!(node_of(&engine, node).0, NodeStatus::Blocked);
        let _ = fs::remove_dir_all(dir);
    }

    fn seen(state: RunState) -> Observed {
        Observed {
            state,
            exit: None,
            answers: false,
            agent_alive: false,
            host_started: false,
            age_ms: START_GRACE_MS,
        }
    }

    #[test]
    fn every_case_of_the_reconciler_is_decided() {
        let exit = Exit {
            code: Some(0),
            signal: None,
            at_ms: 1,
        };
        let cases: Vec<(&str, Observed, Action)> = vec![
            (
                "an exit wins over a host still answering",
                Observed {
                    exit: Some(exit.clone()),
                    answers: true,
                    ..seen(RunState::Running)
                },
                Action::RecordExit(exit),
            ),
            (
                "a host that answers is reattached",
                Observed {
                    answers: true,
                    ..seen(RunState::Running)
                },
                Action::Reattach,
            ),
            (
                "a starting run whose host answers is running",
                Observed {
                    answers: true,
                    age_ms: 1,
                    ..seen(RunState::Starting)
                },
                Action::Reattach,
            ),
            (
                "an agent alive with no host is an orphan",
                Observed {
                    agent_alive: true,
                    host_started: true,
                    ..seen(RunState::Running)
                },
                Action::Orphan,
            ),
            (
                "a young starting run waits",
                Observed {
                    age_ms: START_GRACE_MS - 1,
                    ..seen(RunState::Starting)
                },
                Action::Wait,
            ),
            (
                "an old starting run with no host failed",
                seen(RunState::Starting),
                Action::Failed,
            ),
            (
                "an old starting run whose host died is lost",
                Observed {
                    host_started: true,
                    ..seen(RunState::Starting)
                },
                Action::Lost,
            ),
            (
                "a running run with nothing left is lost",
                Observed {
                    host_started: true,
                    ..seen(RunState::Running)
                },
                Action::Lost,
            ),
        ];
        for (name, observed, wanted) in cases {
            assert_eq!(decide(&observed), wanted, "{name}");
        }
    }
}
