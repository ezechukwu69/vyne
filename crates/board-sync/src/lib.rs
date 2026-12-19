//! The engine: sessions, heartbeats, claims, the command bus and the guardrails. Only this
//! crate changes the board's state; the UI, the orchestrator and the MCP relay send it
//! commands, and each runs alone, in one transaction, with its event in the log.
//!
//! The command bus is [`Command`]: one enum, named as the MCP tools are, so that a call
//! over the socket and a command from the UI are the same thing. The agents' tools are
//! plain names; the board's own (made by the UI, the orchestrator and tests, never
//! offered to agents) start with `board.`. Whatever arrives is untrusted, and is
//! checked here: sizes, paths, who holds a card, and whether the session is still live.
//!
//! The lifecycle and the claims are `board-core`'s; this crate only moves cards through
//! them. A lease that lapses is found when the next command runs, so nothing here needs
//! a timer.
//!
//! The orchestrator's tools (`submit_plan`, `assign`, `propose_rule`) and the checking of
//! its output are in `orchestrator` (M42), with `schema` for the JSON Schemas.
//!
//! Worktrees (M45) are `board-git`'s; the claim and `report_step` path guards are here.
//!
//! Routing rules (M43) and deliverables (M39) are in `rules`: the rules apply before the
//! orchestrator, and a card with no live agent waits for one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use board_core::{
    Attachment, AttachmentId, AttachmentKind, Card, CardError, CardId, Knowledge, KnowledgeId,
    KnowledgeKind, Origin, ProjectId, ProjectRegistry, Remote, Session, SessionId, Status,
    StepKind, StepStatus, inside, overlapping, takeable, valid_slug, waiting_on,
};
use board_store::{Reader, Store, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

mod chat;
mod goals;
mod master;
mod screens;
mod swarm;
mod workers;
mod worktrees;
pub use master::{MASTER, MasterStart};
pub use swarm::{ACCEPT_PATHS, SwarmCommand, WHO_ACCEPTS};
pub use workers::AGENT_PROGRAM;
mod opencode;
mod orchestrator;
mod polish;
mod remote_control;
mod rules;
mod runs;
pub use runs::{Action, Observed, RemoteSeen, RemoteStarted, Remotes, RunStart, decide};

pub use polish::CommitWatch;
mod schema;

pub use orchestrator::CallEntry;
pub use rules::{GLOBAL, kind_of};
pub use schema::validate;

/// How long a claim lasts without a heartbeat.
pub const LEASE_MS: u64 = 60_000;

/// How long a session counts as live without being heard from.
pub const SESSION_MS: u64 = 60_000;

/// The longest title, in characters.
const TITLE: usize = 200;
/// The longest text of any other kind.
const TEXT: usize = 16 * 1024;
/// How many files one claim may name, and how long each name may be.
const FILES: usize = 200;
const FILE: usize = 512;
/// The most that one search or context returns.
const MOST: usize = 50;
/// The most attachments one card may have, and the longest link.
const ATTACHMENTS: usize = 32;
const URL: usize = 2048;
/// The extensions of the pictures that agents and the panel show as pictures.
const IMAGES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
/// The settings that may be changed, and no others.
const SETTINGS: &[&str] = &[
    "keep_background",
    "start_at_login",
    "paused",
    SPAWN,
    NOTIFY,
    remote_control::REMOTE_CONTROL,
];
/// Whether the editor shows a desktop notification when an agent needs the user or a goal is
/// done (M56; on unless turned off).
pub const NOTIFY: &str = "notify";
/// The goal screen's panels the user shows, comma-separated: of `timeline`, `graph`, `agents`.
pub const GOAL_PANELS: &str = "goal_panels";
pub const ALL_PANELS: &str = "timeline,graph,agents";
/// Whether Vyne starts an agent for a card that waits for one (on unless turned off).
const SPAWN: &str = "spawn_agents";
/// The port of `vyne mcp --http`, which the user sets (1024 to 65535) in the Board's
/// Settings; the endpoint is started with it by whoever launches `vyne mcp`.
pub const HTTP_PORT: &str = "http_port";
pub const DEFAULT_HTTP_PORT: u16 = 7637;
/// The setting of how many agent sessions may hold cards at once, across the board.
pub const MAX_AGENTS: &str = "max_agents";
pub const DEFAULT_MAX_AGENTS: u64 = 3;
/// The settings of the model each agent Vyne starts runs with, unless its card names one;
/// blank (the default) for the agent's own.
const MODELS: &[&str] = &["model.claude-code", "model.codex", "model.opencode"];
/// The host the Board's `s` starts a card's agent on over ssh ("" for this machine), as
/// Vyne's agent picker takes one, and the folder there projects are cloned into.
const AGENT_HOST: &str = "agent_host";
const AGENT_ROOT: &str = "agent_root";
/// The agent a new goal's master is, unless the goal names one (M58): `claude-code` (the
/// default), `codex` or `opencode`.
pub const MASTER_AGENT: &str = "master_agent";
/// The most `max_agents` may be.
const MOST_AGENTS: u64 = 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] board_store::Error),
    #[error("{0}")]
    Card(#[from] CardError),
    /// A guardrail: the message says what to do instead.
    #[error("{0}")]
    Refused(String),
}

impl Error {
    fn refused(why: impl Into<String>) -> Self {
        Self::Refused(why.into())
    }
}

const INJECTED: usize = 20;

type Result<T> = std::result::Result<T, Error>;

/// The entries a session starts with, at most `INJECTED`: those linked to the cards it
/// holds or to their files first, then the project's conventions, known issues and
/// decisions, then the latest of the rest. Closed entries are never in it.
fn relevant_knowledge(
    read: &board_store::Reader<'_>,
    project: &ProjectId,
    held: &[Card],
) -> Result<Vec<Knowledge>> {
    let cards: Vec<CardId> = held.iter().map(|card| card.id).collect();
    let files: Vec<String> = held.iter().flat_map(|card| card.files.clone()).collect();
    let mut found = read.knowledge_linked(project, &cards, &files, INJECTED)?;
    for kind in [
        KnowledgeKind::Convention,
        KnowledgeKind::KnownIssue,
        KnowledgeKind::Decision,
    ] {
        found.extend(read.knowledge_of_kind(project, kind, INJECTED)?);
    }
    found.extend(read.recent_knowledge(project, INJECTED)?);
    let mut seen = std::collections::HashSet::new();
    found.retain(|entry| seen.insert(entry.id));
    found.truncate(INJECTED);
    Ok(found)
}

/// What the agents' tools and the board's commands are.
#[derive(Debug, Deserialize)]
#[serde(tag = "tool", content = "args")]
pub enum Command {
    #[serde(rename = "sync_start")]
    SyncStart {
        agent: String,
        cwd: String,
        project: Option<String>,
        model: Option<String>,
        origin: Option<String>,
        /// The Vyne terminal tab, from `vyne mcp` in a Vyne terminal.
        #[serde(default)]
        tab: Option<String>,
        /// The agent run it is (M52): `VYNE_BOARD_RUN`, which `vyne mcp` alone passes on.
        #[serde(default)]
        run: Option<i64>,
    },
    #[serde(rename = "next_work")]
    NextWork { session_id: SessionId },
    #[serde(rename = "claim")]
    Claim {
        session_id: SessionId,
        card_id: CardId,
        #[serde(default)]
        files: Vec<String>,
    },
    #[serde(rename = "release")]
    Release {
        session_id: SessionId,
        card_id: CardId,
    },
    #[serde(rename = "get_context")]
    GetContext { session_id: SessionId },
    #[serde(rename = "search_knowledge")]
    SearchKnowledge {
        session_id: SessionId,
        query: String,
        limit: Option<usize>,
    },
    #[serde(rename = "record_knowledge")]
    RecordKnowledge {
        session_id: SessionId,
        kind: KnowledgeKind,
        title: String,
        body: String,
        card_id: Option<CardId>,
        #[serde(default)]
        files: Vec<String>,
        /// An entry this one replaces: it leaves search and injection.
        supersedes: Option<KnowledgeId>,
    },
    /// What the agent says it is doing now (M52): the board shows it with its live state.
    #[serde(rename = "report_status")]
    ReportStatus {
        session_id: SessionId,
        status: String,
    },
    #[serde(rename = "report_step")]
    ReportStep {
        session_id: SessionId,
        card_id: CardId,
        title: String,
        #[serde(default)]
        detail: String,
        kind: StepKind,
        status: Option<StepStatus>,
        /// The files the step touched: inside the deliverable's worktree.
        #[serde(default)]
        files: Vec<String>,
    },
    #[serde(rename = "attach_screenshot")]
    AttachScreenshot {
        session_id: SessionId,
        card_id: CardId,
        path: String,
        title: Option<String>,
    },
    #[serde(rename = "ask_user")]
    AskUser {
        session_id: SessionId,
        card_id: CardId,
        question: String,
    },
    #[serde(rename = "complete_card")]
    CompleteCard {
        session_id: SessionId,
        card_id: CardId,
        #[serde(default)]
        summary: String,
        /// What the nodes after a goal's node must know (M54).
        #[serde(default)]
        handoff: Option<String>,
    },
    #[serde(rename = "fail_card")]
    FailCard {
        session_id: SessionId,
        card_id: CardId,
        reason: String,
    },
    /// Work a goal's worker found outside its node (M54), for the master.
    #[serde(rename = "report_new_work")]
    ReportNewWork {
        session_id: SessionId,
        card_id: CardId,
        title: String,
        why: String,
        #[serde(default)]
        files: Vec<String>,
    },
    /// Brings the goal's branch into a worker's node worktree (M54).
    #[serde(rename = "update_from_goal")]
    UpdateFromGoal {
        session_id: SessionId,
        card_id: CardId,
    },
    /// Sent by the relay while its agent's connection lives; not an MCP tool.
    #[serde(rename = "board.heartbeat")]
    Heartbeat { session_id: SessionId },
    #[serde(rename = "board.end_session")]
    EndSession { session_id: SessionId },
    /// An agent's lifecycle hook, as `vyne hook` forwards it: Claude Code's event name and
    /// the JSON it wrote to the hook's standard input.
    #[serde(rename = "board.hook")]
    Hook { event: String, payload: Value },
    /// Vyne asks which of its agent terminals, idle at their prompt, are to be given a card,
    /// and with what words; `tabs` are those still running.
    #[serde(rename = "board.wake")]
    Wake { tabs: Vec<String> },
    #[serde(rename = "board.add_card")]
    AddCard {
        project: String,
        title: String,
        #[serde(default)]
        detail: String,
        assignee: Option<String>,
        /// The slug of the goal the card is a node of (M58: every card is of a goal). A goal
        /// not there yet is made, waiting for its master.
        deliverable: Option<String>,
        /// Made as a draft: nothing routes or offers it until the user promotes it.
        #[serde(default)]
        draft: bool,
        /// The machine its agent runs on, as the Agents run on setting takes one.
        #[serde(default)]
        host: Option<String>,
    },
    /// The user attaches one thing to a card or a draft: a file or picture by its absolute
    /// path (a copy is kept in the project), a piece of text, or a link.
    #[serde(rename = "board.attach")]
    Attach {
        card_id: CardId,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        url: Option<String>,
    },
    #[serde(rename = "board.detach")]
    Detach { attachment_id: AttachmentId },
    #[serde(rename = "board.assign")]
    Assign {
        card_id: CardId,
        agent: String,
        /// The model the agent runs with; none for the agent's default.
        #[serde(default)]
        model: Option<String>,
    },
    #[serde(rename = "board.answer")]
    Answer { card_id: CardId, answer: String },
    #[serde(rename = "board.retry")]
    Retry { card_id: CardId },
    /// The user stops a card; it fails, and may be retried.
    #[serde(rename = "board.cancel")]
    Cancel { card_id: CardId },
    /// Sets the cards of its project a card needs completed before an agent may take it.
    #[serde(rename = "board.set_needs")]
    SetNeeds { card_id: CardId, needs: Vec<CardId> },
    /// Sets the machine a card's agent runs on: a host as the Agents run on setting takes
    /// one, `local` for this machine, or empty to follow the deliverable and the setting.
    #[serde(rename = "board.set_host")]
    SetHost { card_id: CardId, host: String },
    /// What happened after event `after`, for a window that keeps its view live: it asks
    /// again, and refetches when `seq` moved.
    #[serde(rename = "board.changes")]
    Changes {
        #[serde(default)]
        after: i64,
    },
    /// A project's active knowledge: the best matches of `query`, or the latest entries.
    #[serde(rename = "board.knowledge")]
    Knowledge {
        project: String,
        query: Option<String>,
        limit: Option<usize>,
    },
    #[serde(rename = "board.cards")]
    Cards { project: Option<String> },
    #[serde(rename = "board.card")]
    CardDetail { card_id: CardId },
    #[serde(rename = "board.sessions")]
    Sessions {},
    #[serde(rename = "board.settings")]
    Settings {},
    #[serde(rename = "board.set_setting")]
    SetSetting { key: String, value: String },
    #[serde(rename = "board.projects")]
    Projects {},
    #[serde(rename = "board.add_project")]
    AddProject { path: String },
    #[serde(rename = "board.remove_project")]
    RemoveProject { project: String },
    #[serde(rename = "board.remotes")]
    Remotes {},
    /// Adds a remote, or replaces the one of the same name.
    #[serde(rename = "board.set_remote")]
    SetRemote { remote: Remote },
    #[serde(rename = "board.remove_remote")]
    RemoveRemote { name: String },
    /// Starts an agent on a node under a host that outlives Vyne (M51).
    #[serde(rename = "board.run_start")]
    RunStart(RunStart),
    /// Makes the goal's plan node if it has none, and starts its master (M53).
    #[serde(rename = "board.start_master")]
    StartMaster(MasterStart),
    /// `R`: a new master for the goal; the old one is asked to quit (M53).
    #[serde(rename = "board.replace_master")]
    ReplaceMaster { project: String, goal: String },
    /// The engine's beat: runs reconciled, lost masters started again, messages typed in.
    #[serde(rename = "board.tick")]
    Tick {},
    /// Every agent run, after reconciling, and run directories with no row.
    #[serde(rename = "board.runs")]
    Runs {},
    /// The last lines a run's agent printed.
    #[serde(rename = "board.run_tail")]
    RunTail {
        run: i64,
        lines: Option<usize>,
        /// The size of the window the peek is shown in; 120 by 40 when not said.
        cols: Option<u16>,
        rows: Option<u16>,
    },
    /// The orchestrator's tools (M42): only a session of the `orchestrator` agent may call
    /// them, and the arguments are the orchestrator's output, checked against a schema.
    #[serde(rename = "submit_plan")]
    SubmitPlan {
        session_id: SessionId,
        #[serde(flatten)]
        output: serde_json::Map<String, Value>,
    },
    #[serde(rename = "assign")]
    OrchestratorAssign {
        session_id: SessionId,
        #[serde(flatten)]
        output: serde_json::Map<String, Value>,
    },
    #[serde(rename = "propose_rule")]
    ProposeRule {
        session_id: SessionId,
        #[serde(flatten)]
        output: serde_json::Map<String, Value>,
    },
    #[serde(rename = "board.plans")]
    Plans { project: String },
    #[serde(rename = "board.reject_plan")]
    RejectPlan { plan_id: i64 },
    #[serde(rename = "board.deliverables")]
    Deliverables { project: String },
    #[serde(rename = "board.set_deliverable")]
    SetDeliverable {
        project: String,
        deliverable: board_core::Deliverable,
    },
    /// Drops a goal with its nodes, context and agents; its branches are kept.
    #[serde(rename = "board.remove_deliverable")]
    RemoveDeliverable { project: String, slug: String },
    #[serde(rename = "board.orchestrator_settings")]
    OrchestratorSettings {},
    #[serde(rename = "board.set_orchestrator_settings")]
    SetOrchestratorSettings {
        settings: board_core::OrchestratorSettings,
    },
    /// What the orchestrator's calls cost today, against its budget.
    #[serde(rename = "board.orchestrator_budget")]
    OrchestratorBudget {},
    /// Logs one call to the orchestrator's backend, with its cost.
    #[serde(rename = "board.orchestrator_log")]
    OrchestratorLog { entry: CallEntry },
    #[serde(rename = "board.orchestrator_calls")]
    OrchestratorCalls { limit: Option<usize> },
    /// A commit on a deliverable's branch, from the commit watcher: a step of its card.
    #[serde(rename = "board.record_commit")]
    RecordCommit {
        project: String,
        slug: String,
        sha: String,
        subject: String,
    },
    /// A project's active knowledge as `markdown` (default) or `json`, written to `path` or
    /// to `.vyne/knowledge.{md,json}` under the project's root.
    #[serde(rename = "board.knowledge_export")]
    KnowledgeExport {
        project: String,
        format: Option<String>,
        path: Option<String>,
    },
    /// A queued card the orchestrator could not be asked about goes to Needs You.
    #[serde(rename = "board.orchestrator_blocked")]
    OrchestratorBlocked {
        session_id: i64,
        card_id: CardId,
        reason: String,
    },
}

impl Command {
    /// Whether an agent sends it, and so is stopped while syncing is paused.
    fn is_agents(&self) -> bool {
        !matches!(
            self,
            Command::Heartbeat { .. }
                | Command::EndSession { .. }
                | Command::AddCard { .. }
                | Command::Attach { .. }
                | Command::Detach { .. }
                | Command::Assign { .. }
                | Command::Answer { .. }
                | Command::Retry { .. }
                | Command::Cancel { .. }
                | Command::SetNeeds { .. }
                | Command::SetHost { .. }
                | Command::Changes { .. }
                | Command::Knowledge { .. }
                | Command::Cards { .. }
                | Command::CardDetail { .. }
                | Command::Sessions {}
                | Command::Settings {}
                | Command::SetSetting { .. }
                | Command::Projects {}
                | Command::AddProject { .. }
                | Command::RemoveProject { .. }
                | Command::Remotes {}
                | Command::SetRemote { .. }
                | Command::RemoveRemote { .. }
                | Command::RunStart(_)
                | Command::StartMaster(_)
                | Command::ReplaceMaster { .. }
                | Command::Tick {}
                | Command::Runs {}
                | Command::RunTail { .. }
                | Command::Plans { .. }
                | Command::RejectPlan { .. }
                | Command::Deliverables { .. }
                | Command::SetDeliverable { .. }
                | Command::RemoveDeliverable { .. }
                | Command::OrchestratorSettings {}
                | Command::SetOrchestratorSettings { .. }
                | Command::OrchestratorBudget {}
                | Command::OrchestratorLog { .. }
                | Command::OrchestratorCalls { .. }
                | Command::RecordCommit { .. }
                | Command::KnowledgeExport { .. }
                | Command::OrchestratorBlocked { .. }
        )
    }
}

/// Times and limits, which tests change.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub lease_ms: u64,
    pub session_ms: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            lease_ms: LEASE_MS,
            session_ms: SESSION_MS,
        }
    }
}

type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The time now, in milliseconds since the epoch.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
    })
}

/// The engine. One per user, hosted by the server; its one lock is the one writer.
pub struct Engine {
    store: Arc<Mutex<Store>>,
    registry: Option<Arc<dyn ProjectRegistry>>,
    clock: Clock,
    timing: Timing,
    /// The program that stands for `ssh` (tests); `ssh` itself when absent.
    ssh: Option<PathBuf>,
    /// Where each agent run has its directory (M51): beside the store.
    runs: Option<PathBuf>,
    /// The `vyne` binary, which hosts each agent.
    vyne: Option<PathBuf>,
    /// The socket of the server this engine is in, which a master's `vyne mcp` is told.
    server_socket: Option<PathBuf>,
    /// The overlaps of live worktrees already told (M54), so each is an event once.
    overlaps: Mutex<std::collections::BTreeSet<String>>,
    /// Held through a beat (`board.tick`), so two never dispatch at once.
    beat: Mutex<()>,
    /// The last rows of a live run's screen (M55), from the process that hosts the engine.
    peek: Option<Peek>,
    /// The home folder agents keep their transcripts under, in place of the user's (tests).
    agent_home: Option<PathBuf>,
    /// What starts and watches agents on other machines (M57).
    remotes: Option<Arc<dyn runs::Remotes>>,
    /// What was last seen of each live run on another machine, filled off the beat (M58).
    remote_seen: Arc<Mutex<runs::RemoteWatch>>,
    /// What is known of each master's Remote Control, its link among it: never stored.
    remote_control: remote_control::SeenRuns,
    /// Held while text is typed into an agent, so two never mix.
    typing: Mutex<()>,
}

/// What reads the last `lines` rows of the screen of the run in a directory, as text: the
/// server that hosts the engine keeps a headless emulator for each (Peek, M55).
pub type Peek = Arc<dyn Fn(&Path, usize, Option<(u16, u16)>) -> Option<String> + Send + Sync>;

impl Engine {
    /// A project's root, where Vyne knows it.
    /// What a command runs with, at `now`.
    pub(crate) fn context_at(&self, now: u64) -> Context<'_> {
        Context {
            now,
            timing: self.timing,
            registry: self.registry.as_deref(),
            remotes: self.remotes.as_deref(),
            seen: &self.remote_control,
        }
    }

    pub(crate) fn registered_root(&self, project: &str) -> Option<PathBuf> {
        self.registry
            .as_deref()?
            .project(&ProjectId(project.to_owned()))
            .map(|info| info.root)
    }

    pub fn new(
        store: Store,
        registry: Option<Arc<dyn ProjectRegistry>>,
        clock: Clock,
        timing: Timing,
    ) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            registry,
            clock,
            timing,
            ssh: None,
            runs: None,
            vyne: None,
            server_socket: None,
            overlaps: Mutex::new(std::collections::BTreeSet::new()),
            beat: Mutex::new(()),
            peek: None,
            agent_home: None,
            remotes: None,
            remote_seen: Arc::default(),
            remote_control: Mutex::default(),
            typing: Mutex::new(()),
        }
    }

    /// Reaches remote hosts with `program` in place of `ssh`.
    /// Tells the engine the socket of the server it is in, so that the agents it starts reach
    /// it with `vyne mcp --socket`.
    /// Reads a live run's screen with `peek`, over the raw tail of its output (M55).
    pub fn with_peek(mut self, peek: Peek) -> Self {
        self.peek = Some(peek);
        self
    }

    /// Looks for agents' transcripts under `home`, not the user's home folder.
    pub fn with_agent_home(mut self, home: impl Into<PathBuf>) -> Self {
        self.agent_home = Some(home.into());
        self
    }

    /// Starts and watches agents on other machines with `remotes` (M57).
    pub fn with_remotes(mut self, remotes: Arc<dyn runs::Remotes>) -> Self {
        self.remotes = Some(remotes);
        self
    }

    pub fn with_server_socket(mut self, socket: impl Into<PathBuf>) -> Self {
        self.server_socket = Some(socket.into());
        self
    }

    pub fn with_ssh_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.ssh = Some(program.into());
        self
    }

    fn context(&self) -> Context<'_> {
        Context {
            now: (self.clock)(),
            timing: self.timing,
            registry: self.registry.as_deref(),
            remotes: self.remotes.as_deref(),
            seen: &self.remote_control,
        }
    }

    /// An engine over the store in `path`, with the system's clock.
    pub fn open(path: &Path, registry: Option<Arc<dyn ProjectRegistry>>) -> Result<Self> {
        let store = Store::open(path)?;
        let mut engine = Self::new(store, registry, system_clock(), Timing::default());
        engine.runs = path.parent().map(|dir| dir.join("runs"));
        engine.vyne = std::env::current_exe().ok();
        // Before any command, and so before lease expiry: a claim whose agent still runs
        // under its host is not stale.
        engine.reconcile()?;
        Ok(engine)
    }

    fn lock(&self) -> MutexGuard<'_, Store> {
        // A command that panicked wrote nothing: its transaction was not committed.
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs a tool or command given as the socket gives it.
    pub fn call(&self, tool: &str, args: Value) -> std::result::Result<Value, String> {
        let args = if args.is_null() { json!({}) } else { args };
        if goals::GoalCommand::TOOLS.contains(&tool) {
            let command: goals::GoalCommand =
                serde_json::from_value(json!({ "tool": tool, "args": args }))
                    .map_err(|error| bad_call(tool, &error))?;
            let context = self.context();
            // Effects go through agents' hosts after the commit, outside the lock.
            let (said, effects) = self
                .lock()
                .transaction(|tx| {
                    context.expire_leases(tx)?;
                    context.goal_act(tx, command)
                })
                .map_err(|error| error.to_string())?;
            return Ok(self.applied(said, effects));
        }
        if screens::ScreenCommand::TOOLS.contains(&tool) {
            let command: screens::ScreenCommand =
                serde_json::from_value(json!({ "tool": tool, "args": args }))
                    .map_err(|error| bad_call(tool, &error))?;
            return self.screen(command).map_err(|error| error.to_string());
        }
        if swarm::SwarmCommand::TOOLS.contains(&tool) {
            let command: swarm::SwarmCommand =
                serde_json::from_value(json!({ "tool": tool, "args": args }))
                    .map_err(|error| bad_call(tool, &error))?;
            return self.swarm(command).map_err(|error| error.to_string());
        }
        let command: Command = serde_json::from_value(json!({ "tool": tool, "args": args }))
            .map_err(|error| bad_call(tool, &error))?;
        self.run(command).map_err(|error| error.to_string())
    }

    /// Runs one command alone, in one transaction.
    pub fn run(&self, command: Command) -> Result<Value> {
        // These do not run inside a transaction: an agent's host is started, and runs are
        // reconciled, without holding the one lock.
        match &command {
            Command::RunStart(start) => return self.start_run(start),
            Command::StartMaster(start) => return self.start_master(start),
            Command::ReplaceMaster { project, goal } => {
                return self.replace_master(project, goal);
            }
            Command::Tick {} => return self.tick(),
            Command::Runs {} => return self.list_runs(),
            // Drops a goal; its agents are stopped through their hosts after the commit.
            Command::RemoveDeliverable { project, slug } => {
                let context = self.context();
                let (said, effects) = self.lock().transaction(|tx| {
                    context.expire_leases(tx)?;
                    context.drop_goal(tx, project, slug)
                })?;
                let mut said = self.applied(said, effects);
                said["worktrees"] = json!(self.worktrees_of(project, slug));
                return Ok(said);
            }
            Command::RunTail {
                run,
                lines,
                cols,
                rows,
            } => {
                return self.run_tail(*run, lines.unwrap_or(40), cols.zip(*rows));
            }
            _ => {}
        }
        let now = (self.clock)();
        let mut store = self.lock();
        if command.is_agents() && paused(&store.read())? {
            return Err(Error::refused(
                "syncing is paused by the user: nothing changes until they resume it",
            ));
        }
        let context = self.context_at(now);
        store.transaction(|tx| {
            context.expire_leases(tx)?;
            context.handle(tx, command)
        })
    }
}

/// Why a call's arguments were not understood, as an agent can use it.
fn bad_call(tool: &str, error: &serde_json::Error) -> String {
    let text = error.to_string();
    if text.contains(&format!("unknown variant `{tool}`")) {
        format!("there is no tool {tool}")
    } else {
        format!("bad arguments to {tool}: {text}")
    }
}

/// The step a tool use of Claude Code is, if it is one worth showing: reading is not.
fn step_of(payload: &Value) -> Option<(String, StepKind)> {
    let tool = payload["tool_name"].as_str()?;
    let input = &payload["tool_input"];
    let (what, kind) = match tool {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => (
            input["file_path"]
                .as_str()
                .or(input["notebook_path"].as_str()),
            StepKind::Edit,
        ),
        "Bash" => {
            let command = input["command"].as_str();
            let test = command.is_some_and(|c| c.contains("test"));
            (
                command,
                if test {
                    StepKind::Test
                } else {
                    StepKind::Command
                },
            )
        }
        _ => return None,
    };
    let what: String = what.unwrap_or_default().chars().take(120).collect();
    Some((format!("{tool} {what}").trim().to_owned(), kind))
}

fn paused(read: &Reader<'_>) -> Result<bool> {
    Ok(read.setting("paused")?.as_deref() == Some("true"))
}

impl board_ipc::Engine for Engine {
    fn call(&self, tool: &str, args: Value) -> std::result::Result<Value, String> {
        Engine::call(self, tool, args)
    }

    fn status(&self) -> board_ipc::Status {
        let now = (self.clock)();
        let store = self.lock();
        let read = store.read();
        let sessions = read.open_sessions().unwrap_or_default();
        let live = sessions
            .iter()
            .filter(|session| session.live(now, self.timing.session_ms))
            .count();
        let needs_you = read
            .cards(None)
            .unwrap_or_default()
            .iter()
            .filter(|card| card.status == Status::NeedsYou)
            .count();
        board_ipc::Status {
            pid: std::process::id(),
            sessions: u32::try_from(live).unwrap_or(u32::MAX),
            needs_you: u32::try_from(needs_you).unwrap_or(u32::MAX),
            paused: paused(&read).unwrap_or(false),
        }
    }
}

/// What a command needs besides the transaction.
struct Context<'a> {
    now: u64,
    timing: Timing,
    registry: Option<&'a dyn ProjectRegistry>,
    /// What reaches other machines, for a node worked there (M58).
    remotes: Option<&'a dyn runs::Remotes>,
    /// What is known of masters' Remote Control.
    seen: &'a remote_control::SeenRuns,
}

fn text(what: &str, value: &str, most: usize) -> Result<()> {
    if value.trim().is_empty() {
        return Err(Error::refused(format!("{what} is empty")));
    }
    if value.chars().count() > most {
        return Err(Error::refused(format!(
            "{what} is longer than {most} characters"
        )));
    }
    if value.contains('\0') {
        return Err(Error::refused(format!("{what} holds a NUL character")));
    }
    Ok(())
}

/// Files are named relative to the project, inside it: agents write only inside their
/// deliverable's worktree.
fn files(names: &[String]) -> Result<()> {
    if names.len() > FILES {
        return Err(Error::refused(format!("name at most {FILES} files")));
    }
    for name in names {
        let inside = !name.is_empty()
            && name.len() <= FILE
            && !name.starts_with('/')
            && !name.contains(['\0', '\\'])
            && !name.split('/').any(|part| part == "..");
        if !inside {
            return Err(Error::refused(format!(
                "{name:?} is not a path inside the project: use a relative path without `..`"
            )));
        }
    }
    Ok(())
}

/// Refuses a host `ssh` would read as an option or split: see `board_core::valid_host`.
fn check_host(host: &str) -> Result<()> {
    if board_core::valid_host(host) {
        return Ok(());
    }
    Err(Error::refused(
        "a host may not start with -, hold a space or a control character",
    ))
}

fn card_json(card: &Card) -> Value {
    serde_json::to_value(card).unwrap_or(Value::Null)
}

/// How many cards a session completed or failed: over none, it is being reused.
fn finished(read: &Reader<'_>, session: SessionId) -> Result<u64> {
    Ok(read.session_events(session, "card.completed")?
        + read.session_events(session, "card.failed")?)
}

/// Sets what `card` needs: cards of its project, not itself, and none that needs it, however
/// far along, so that no card waits for itself.
pub(crate) fn set_needs(tx: &Tx<'_>, card: &Card, needs: &[CardId]) -> Result<()> {
    let cards = tx.read().cards(Some(&card.project))?;
    for need in needs {
        if *need == card.id {
            return Err(Error::refused("a card cannot need itself"));
        }
        if !cards.iter().any(|other| other.id == *need) {
            return Err(Error::refused(format!(
                "card #{} is not a card of this project",
                need.0
            )));
        }
    }
    let edges: std::collections::BTreeMap<CardId, Vec<CardId>> = cards
        .iter()
        .filter(|other| other.id != card.id)
        .map(|other| (other.id, other.needs.clone()))
        .collect();
    if needs
        .iter()
        .any(|need| board_core::node::would_cycle(&edges, card.id, *need))
    {
        return Err(Error::refused(
            "that would make the card wait for itself, through the cards it needs",
        ));
    }
    Ok(tx.set_needs(card.id, needs)?)
}

/// How many agents may hold cards at once (the `max_agents` setting).
fn max_agents(read: &Reader<'_>) -> Result<u64> {
    Ok(read
        .setting(MAX_AGENTS)?
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_MAX_AGENTS))
}

/// The sessions that hold a card now.
fn busy_sessions(read: &Reader<'_>) -> Result<Vec<SessionId>> {
    let mut busy: Vec<SessionId> = read
        .claimed_cards()?
        .iter()
        .filter_map(|card| card.claim.as_ref().map(|claim| claim.session))
        .collect();
    busy.sort_by_key(|id| id.0);
    busy.dedup();
    Ok(busy)
}

/// Events of the work loop: an agent waits at its prompt, is given a prompt, is offered a card.
const IDLE: &str = "agent.idle";
const BUSY: &str = "agent.busy";
const OFFERED: &str = "card.next_offered";
const SPAWNED: &str = "card.agent_started";
/// How long an offered card is left for its agent before it may be offered again.
const OFFER_MS: u64 = 2 * 60 * 1000;

/// Whether a queued card nobody was given is open to any agent of its project: no rule took
/// it, and the orchestrator, which would choose, is off.
fn queue_is_open(read: &Reader<'_>) -> Result<bool> {
    Ok(!orchestrator::settings(read)?.enabled)
}

/// Whether an agent of kind `agent` is offered `card`: assigned to its kind and not held, or
/// queued for anyone when the queue is open.
fn offered_to(agent: &str, card: &Card, open: bool) -> bool {
    card.claim.is_none()
        && match card.status {
            Status::Assigned => card.assignee.as_deref() == Some(agent),
            Status::Queued => open && card.assignee.is_none(),
            _ => false,
        }
}

/// Whether a session may be reused for `card`: a card whose model was picked goes only to a
/// session that recorded exactly that name, as a running agent's model is not changed. A
/// session that recorded none, or a full id for an alias, leaves the card to a new agent. The
/// model in Settings is for every card, and is not compared.
fn runs_model(read: &Reader<'_>, card: &Card, session: &Session) -> Result<bool> {
    Ok(picked_model(read, card, &session.agent)?
        .is_none_or(|model| session.model.as_ref() == Some(&model)))
}

/// Whether a card still waits for the agent it was offered to a moment ago: its project has
/// that agent coming, so no other is woken or started there.
fn offer_stands(read: &Reader<'_>, card: &Card, now: u64) -> Result<bool> {
    Ok(card.claim.is_none()
        && matches!(card.status, Status::Queued | Status::Assigned)
        && read
            .last_card_event(card.id, OFFERED)?
            .is_some_and(|at| at + OFFER_MS > now))
}

/// A card as its agent is given it: with what the user attached, whose files and pictures
/// are absolute paths the agent can open.
fn card_with_attachments(read: &Reader<'_>, card: &Card) -> Result<Value> {
    let mut value = card_json(card);
    value["attachments"] = json!(read.attachments(card)?);
    Ok(value)
}

/// Makes a folder of copies the engine keeps in a project, with a `.gitignore` that keeps
/// them out of git: they are this machine's, and are not carried over by version control.
fn ignored_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let ignore = dir.join(".gitignore");
    if ignore.exists() {
        Ok(())
    } else {
        std::fs::write(ignore, "*\n")
    }
}

/// Checks a file named by its path: absolute, there, a file, and at most 20 MiB. Gives its
/// extension, in lower case.
fn checked_file(what: &str, path: &str) -> Result<Option<String>> {
    text("path", path, FILE * 2)?;
    let file = Path::new(path);
    let meta = std::fs::metadata(file).map_err(|_| {
        Error::refused(format!(
            "{what} is not a file that exists: give its absolute path"
        ))
    })?;
    if !file.is_absolute() || !meta.is_file() || meta.len() > 20 * 1024 * 1024 {
        return Err(Error::refused(format!(
            "{what} must be an absolute path to a file of at most 20 MiB"
        )));
    }
    Ok(file
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase))
}

impl Context<'_> {
    /// Takes back every card whose holder stopped sending heartbeats.
    fn expire_leases(&self, tx: &Tx<'_>) -> board_store::Result<()> {
        for mut card in tx.read().claimed_cards()? {
            let holder = card.claim.map(|claim| claim.session);
            // A node whose agent runs under a host keeps its claim: the host's life holds it.
            if tx.read().has_live_run(card.id)? {
                continue;
            }
            if card.expire(self.now) {
                tx.withdraw_questions(card.id)?;
                tx.save_card(&card)?;
                tx.log(
                    self.now,
                    "card.lease_expired",
                    holder,
                    Some(card.id),
                    &json!({}),
                )?;
            }
        }
        Ok(())
    }

    fn project(&self, id: &str) -> Result<ProjectId> {
        text("the project", id, 1024)?;
        let id = ProjectId(id.to_owned());
        match self.registry {
            Some(registry) if registry.project(&id).is_none() => {
                Err(Error::refused(format!("Vyne knows no project {}", id.0)))
            }
            _ => Ok(id),
        }
    }

    /// The live session an agent says it is, which this call proves is still heard from.
    fn session(&self, tx: &Tx<'_>, id: SessionId) -> Result<Session> {
        let session = tx
            .read()
            .session(id)?
            .ok_or_else(|| Error::refused("no such session: call sync_start first"))?;
        if session.ended_ms.is_some() || !session.live(self.now, self.timing.session_ms) {
            return Err(Error::refused(
                "this session has ended or went quiet: call sync_start again",
            ));
        }
        tx.heard_from(id, self.now)?;
        let mut session = session;
        if session.project.is_none()
            && let Some(found) = self
                .registry
                .and_then(|registry| registry.project_for_path(Path::new(&session.cwd)))
        {
            tx.set_session_project(id, &found.id)?;
            session.project = Some(found.id);
        }
        Ok(session)
    }

    fn card(&self, tx: &Tx<'_>, id: CardId) -> Result<Card> {
        tx.read()
            .card(id)?
            .ok_or_else(|| Error::refused(format!("there is no card {}", id.0)))
    }

    /// A card of the session's own project, as agents may touch.
    fn card_of(&self, tx: &Tx<'_>, session: &Session, id: CardId) -> Result<Card> {
        let card = self.card(tx, id)?;
        match &session.project {
            Some(project) if project == &card.project => Ok(card),
            Some(_) => Err(Error::refused(format!(
                "card {} belongs to another project than this session's",
                id.0
            ))),
            None => Err(Error::refused(
                "this session belongs to no project, so it can take no card: start it with a \
                 project, or in a directory of one",
            )),
        }
    }

    fn save(&self, tx: &Tx<'_>, card: &Card, kind: &str, session: Option<SessionId>) -> Result<()> {
        tx.save_card(card)?;
        let data = json!({ "status": card.status.as_str(), "assignee": card.assignee });
        tx.log(self.now, kind, session, Some(card.id), &data)?;
        Ok(())
    }

    fn context(&self, tx: &Tx<'_>, session: &Session) -> Result<Value> {
        let read = tx.read();
        let held: Vec<Card> = read
            .claimed_cards()?
            .into_iter()
            .filter(|card| card.claim.is_some_and(|c| c.session == session.id))
            .collect();
        let knowledge = match &session.project {
            Some(project) => relevant_knowledge(&read, project, &held)?,
            None => Vec::new(),
        };
        let mut answers = Vec::new();
        for card in &held {
            for question in read.questions(card.id)? {
                if let Some(answer) = &question.answer {
                    answers.push(json!({
                        "card_id": card.id,
                        "question": question.text,
                        "answer": answer,
                    }));
                }
            }
        }
        // A node of a goal with a master: its goal, context, needs' handoffs and messages.
        let mut nodes = Vec::new();
        for card in &held {
            nodes.extend(self.node_context(tx, card)?);
        }
        // A master's goal: its plan node is not a node of the graph, and the master may hold no claim.
        let master = match self.master_run(tx, session.id)? {
            Some(run) => self.master_context(tx, &self.card(tx, run.node)?)?,
            None => None,
        };
        let held = held
            .iter()
            .map(|card| card_with_attachments(&read, card))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({
            "project": session.project,
            "knowledge": knowledge,
            "holding": held,
            "answers": answers,
            "nodes": nodes,
            "master": master,
        }))
    }

    /// A hook of Claude Code, or of Codex or OpenCode (`vyne_agent`). Hooks carry the agent's own session
    /// id, which the board does not keep: a hook is matched to the live session of that
    /// agent in its directory (the
    /// one `vyne mcp` made, if the agent has the board's tools), and starts one if there
    /// is none. Any hook counts as hearing from the session. A tool the agent used becomes
    /// a step of the card that session holds. Nothing here ends a session: `SessionEnd`
    /// also fires on `/clear`, and a quiet session lapses by itself.
    fn hook(&self, tx: &Tx<'_>, event: &str, payload: &Value) -> Result<Value> {
        let agent = match payload["vyne_agent"].as_str() {
            Some("codex") => "codex",
            Some("opencode") => "opencode",
            _ => "claude-code",
        };
        let cwd = payload["cwd"].as_str().unwrap_or_default();
        text("cwd", cwd, FILE * 4)?;
        // An agent in a Vyne terminal is told apart by its tab (`vyne hook` passes it), so
        // agents working side by side in one project are not taken for one.
        let tab = payload["vyne_tab"].as_str();
        // An agent the board started says which run it is (`vyne hook` passes it).
        let run = match payload["vyne_run"].as_str().map(str::parse) {
            Some(Ok(run)) => tx.read().run(run)?,
            _ => None,
        };
        // One given hooks by the engine is heard through those alone: the user's installed ones
        // fire too, perhaps from an older Vyne, and would count everything twice.
        if payload["vyne_injected"] != true && run.as_ref().is_some_and(master::has_own_hooks) {
            return Ok(json!({}));
        }
        // A session's end takes the connection away: that does not turn it off for the next.
        if let Some(run) = run.as_ref().filter(|run| run.state.is_live())
            && event != "SessionEnd"
        {
            self.heard_remote(tx, run, payload["vyne_bridge"].as_str())?;
        }
        let of_run = run.is_some();
        // Its hook events feed its live state.
        if let Some(hook) =
            board_core::node::Hook::of_event(event, payload["message"].as_str().unwrap_or_default())
            && let Some(run) = run.filter(|run| run.state.is_live())
        {
            tx.set_run_hook(run.id, hook.as_str(), self.now)?;
            let path = payload["transcript_path"].as_str();
            // OpenCode keeps its sessions in a database: the session is enough.
            if let Some(own) = payload["session_id"].as_str()
                && own.len() <= 128
                && path.map_or(agent == "opencode", |path| path.len() <= 4096)
            {
                tx.set_run_transcript(run.id, own, path)?;
            }
        }
        let mine: Vec<Session> = tx
            .read()
            .open_sessions()?
            .into_iter()
            .filter(|s| {
                s.agent == agent
                    && s.cwd == cwd
                    && s.live(self.now, self.timing.session_ms)
                    && (tab.is_none() || s.tab.as_deref() == tab)
            })
            .collect();
        for session in &mine {
            tx.heard_from(session.id, self.now)?;
        }
        // A run's session is the one its `sync_start` binds: its first hook comes before that.
        if mine.is_empty() && event != "SessionEnd" && !of_run {
            let project = self
                .registry
                .and_then(|registry| registry.project_for_path(Path::new(cwd)))
                .map(|found| found.id);
            let model = payload["model"].as_str();
            let session = tx.new_session(
                agent,
                Origin::External,
                model,
                cwd,
                project.as_ref(),
                self.now,
            )?;
            tx.log(
                self.now,
                "session.started",
                Some(session.id),
                None,
                &json!({ "agent": agent, "cwd": cwd, "hook": event }),
            )?;
            return self.nudge(tx, agent, event, cwd);
        }
        if event == "PostToolUse"
            && let Some((title, kind)) = step_of(payload)
        {
            let holder = tx.read().claimed_cards()?.into_iter().find_map(|card| {
                let session = card.claim?.session;
                mine.iter()
                    .any(|s| s.id == session)
                    .then_some((card.id, session))
            });
            if let Some((card, session)) = holder {
                let id = tx.add_step(
                    card,
                    session,
                    &title,
                    "",
                    kind,
                    StepStatus::Done,
                    None,
                    self.now,
                )?;
                tx.log(
                    self.now,
                    "step.reported",
                    Some(session),
                    Some(card),
                    &json!({ "id": id }),
                )?;
            }
        }
        if event == "Stop" {
            // It waits at its prompt, and may be woken (`board.wake`) with its next card.
            for session in &mine {
                tx.log(self.now, IDLE, Some(session.id), None, &json!({}))?;
            }
            return Ok(json!({}));
        }
        if event == "UserPromptSubmit" {
            for session in &mine {
                tx.log(self.now, BUSY, Some(session.id), None, &json!({}))?;
            }
        }
        self.nudge(tx, agent, event, cwd)
    }

    /// The agents in Vyne terminals that wait at their prompt and are to be given a card, as
    /// `{tab, prompt}`, for Vyne to type. A session is idle when its last Stop offered it
    /// nothing and no prompt came since. Each is given one card it can claim, under Agents
    /// at once, and not within [`OFFER_MS`] of its last offer; a card offered to anyone in
    /// that time is not offered again, so two agents are not sent after one card. A session
    /// that finished cards is reused for the next, so that tabs do not pile up.
    fn wake_idle(&self, tx: &Tx<'_>, tabs: &[String]) -> Result<Value> {
        let read = tx.read();
        let busy = busy_sessions(&read)?;
        let mut room = max_agents(&read)?.saturating_sub(busy.len() as u64);
        let open = queue_is_open(&read)?;
        let recent = |at: Option<u64>| at.is_some_and(|at| at + OFFER_MS > self.now);
        // The projects an agent was woken in now, and those with an idle agent that can take
        // a card of theirs, offered now or later: no new agent is started in the latter.
        let mut woken: Vec<ProjectId> = Vec::new();
        let mut idle: Vec<ProjectId> = Vec::new();
        let mut wakes = Vec::new();
        for session in read.open_sessions()? {
            if room == 0 {
                break;
            }
            let Some(tab) = session.tab.clone() else {
                continue;
            };
            if session.origin != Origin::VyneTerminal
                || !tabs.contains(&tab)
                || busy.contains(&session.id)
                || !session.live(self.now, self.timing.session_ms)
            {
                continue;
            }
            let last = read.last_session_event(session.id, &[IDLE, BUSY])?;
            if last.as_ref().is_none_or(|(kind, _)| kind != IDLE) {
                continue;
            }
            let project = session.project.clone().or_else(|| {
                self.registry
                    .and_then(|registry| registry.project_for_path(Path::new(&session.cwd)))
                    .map(|found| found.id)
            });
            let Some(project) = project else {
                continue;
            };
            // One agent at a time in a project, as with starting one (`starts`).
            if read
                .claimed_cards()?
                .iter()
                .any(|card| card.project == project)
            {
                continue;
            }
            let cards = read.cards(Some(&project))?;
            let mut coming = woken.contains(&project);
            for card in &cards {
                coming = coming || offer_stands(&read, card, self.now)?;
            }
            let mut next = None;
            for card in &cards {
                if offered_to(&session.agent, card, open)
                    && takeable(card, &cards)
                    && runs_model(&read, card, &session)?
                    && !recent(read.last_card_event(card.id, SPAWNED)?)
                {
                    next = Some(card.clone());
                    break;
                }
            }
            let Some(card) = next else {
                continue;
            };
            idle.push(project.clone());
            let offered = read.last_session_event(session.id, &[OFFERED])?;
            if coming || recent(offered.map(|(_, at)| at)) {
                continue;
            }
            tx.log(
                self.now,
                OFFERED,
                Some(session.id),
                Some(card.id),
                &json!({}),
            )?;
            woken.push(project);
            room -= 1;
            wakes.push(json!({
                "tab": tab,
                "prompt": format!(
                    "Vyne Board: card #{} \"{}\" waits for you. Call the board's next_work tool, \
                     claim the card you take, then do it and complete it.",
                    card.id.0, card.title
                ),
            }));
        }
        let starts = self.starts(tx, room, idle)?;
        Ok(json!({ "wakes": wakes, "starts": starts }))
    }

    /// The cards to start an agent for, once idle agents were given theirs, outside the
    /// projects that have an idle agent to reuse (`idle`), while the `spawn_agents` setting
    /// is on: up to `room`, less the agents started in the last
    /// [`OFFER_MS`] that have not claimed yet, each card once in that time. An agent is started
    /// for a card of Claude Code, Codex or OpenCode, or nobody's (Claude Code), as `{card, agent,
    /// directory, prompt}`; the directory is the card's project.
    fn starts(&self, tx: &Tx<'_>, room: u64, idle: Vec<ProjectId>) -> Result<Vec<Value>> {
        let read = tx.read();
        let on = read.setting(SPAWN)?.is_none_or(|value| value == "true");
        if !on || room == 0 {
            return Ok(Vec::new());
        }
        let open = queue_is_open(&read)?;
        let recent = |at: Option<u64>| at.is_some_and(|at| at + OFFER_MS > self.now);
        let cards = read.cards(None)?;
        let mut starting = 0;
        // shortcut: one agent at a time in a project, which shares one checkout, so agents
        // do not edit over each other; per-card worktrees or dependencies would allow more.
        let mut working: Vec<ProjectId> = idle;
        for card in &cards {
            let started = card.claim.is_none() && recent(read.last_card_event(card.id, SPAWNED)?);
            if started {
                starting += 1;
            }
            if started || card.claim.is_some() || offer_stands(&read, card, self.now)? {
                working.push(card.project.clone());
            }
        }
        let mut room = room.saturating_sub(starting);
        // Where agents run, if not here: each card's host, else the Agents run on setting.
        let root = read.setting(AGENT_ROOT)?.unwrap_or_default();
        let mut starts = Vec::new();
        let cards_now = cards.clone();
        for card in cards {
            if room == 0 {
                break;
            }
            let agent = card
                .assignee
                .clone()
                .unwrap_or_else(|| "claude-code".to_owned());
            let waiting = card.claim.is_none()
                && match card.status {
                    Status::Queued => open && card.assignee.is_none(),
                    Status::Assigned | Status::WaitingForAgent => true,
                    _ => false,
                };
            if !waiting
                || !takeable(&card, &cards_now)
                || !matches!(agent.as_str(), "claude-code" | "codex" | "opencode")
                || working.contains(&card.project)
                || recent(read.last_card_event(card.id, SPAWNED)?)
            {
                continue;
            }
            let model = model_for(&read, &card, &agent)?;
            let host = self.host_of(tx, &card)?;
            tx.log(
                self.now,
                SPAWNED,
                None,
                Some(card.id),
                &json!({ "agent": agent, "model": model }),
            )?;
            working.push(card.project.clone());
            room -= 1;
            let mut start = json!({
                "card": card.id.0,
                "agent": agent,
                "model": model,
                "directory": card.project.0,
                "prompt": format!(
                    "Work on Vyne Board card #{} \"{}\". First call the board's claim tool for \
                     card {}, then do the work it describes, reporting your steps to the board.",
                    card.id.0, card.title, card.id.0
                ),
            });
            if !host.is_empty() {
                start["host"] = json!(host);
                start["root"] = json!(root);
            }
            starts.push(start);
        }
        Ok(starts)
    }

    /// The machine a card's agent runs on, empty for this one: the card's own host, else its
    /// deliverable's, else the Agents run on setting. `local` names this machine over the
    /// setting.
    pub(crate) fn host_of(&self, tx: &Tx<'_>, card: &Card) -> Result<String> {
        let own = card.host.clone().filter(|h| !h.is_empty());
        let chosen = match own {
            Some(host) => Some(host),
            None => self.deliverable(tx, card)?.and_then(|d| d.host),
        };
        let host = match chosen.filter(|h| !h.is_empty()) {
            Some(host) => host,
            None => tx.read().setting(AGENT_HOST)?.unwrap_or_default(),
        };
        Ok(if host == "local" { String::new() } else { host })
    }

    /// The hook's answer: when the agent starts or is given a prompt in a project where
    /// cards wait for it, it is told so, as context, so that it calls `next_work`. An agent
    /// never asks the board by itself.
    fn nudge(&self, tx: &Tx<'_>, agent: &str, event: &str, cwd: &str) -> Result<Value> {
        if !matches!(event, "SessionStart" | "UserPromptSubmit") {
            return Ok(json!({}));
        }
        let Some(project) = self
            .registry
            .and_then(|registry| registry.project_for_path(Path::new(cwd)))
        else {
            return Ok(json!({}));
        };
        let read = tx.read();
        let open = queue_is_open(&read)?;
        let cards = read.cards(Some(&project.id))?;
        let waiting: Vec<String> = cards
            .iter()
            .filter(|card| offered_to(agent, card, open) && takeable(card, &cards))
            .map(|card| format!("#{} {}", card.id.0, card.title))
            .collect();
        if waiting.is_empty() {
            return Ok(json!({}));
        }
        let context = format!(
            "Vyne Board: {} card(s) of {} wait for an agent: {}. Call the board's next_work \
             tool, then claim the card you take, when you are free to work on it.",
            waiting.len(),
            project.name,
            waiting.join("; ")
        );
        Ok(json!({
            "hookSpecificOutput": { "hookEventName": event, "additionalContext": context }
        }))
    }

    fn handle(&self, tx: &Tx<'_>, command: Command) -> Result<Value> {
        match command {
            command @ (Command::SubmitPlan { .. }
            | Command::OrchestratorAssign { .. }
            | Command::ProposeRule { .. }
            | Command::Plans { .. }
            | Command::RejectPlan { .. }
            | Command::OrchestratorSettings {}
            | Command::SetOrchestratorSettings { .. }
            | Command::OrchestratorBudget {}
            | Command::OrchestratorLog { .. }
            | Command::OrchestratorCalls { .. }) => self.orchestrator_command(tx, command),
            command @ (Command::RecordCommit { .. }
            | Command::KnowledgeExport { .. }
            | Command::OrchestratorBlocked { .. }) => self.polish_command(tx, command),
            command @ (Command::Deliverables { .. } | Command::SetDeliverable { .. }) => {
                self.rules_command(tx, command)
            }
            Command::RunStart(_)
            | Command::StartMaster(_)
            | Command::ReplaceMaster { .. }
            | Command::Tick {}
            | Command::Runs {}
            | Command::RunTail { .. }
            | Command::RemoveDeliverable { .. } => {
                Err(Error::refused("this command does not run in a transaction"))
            }
            Command::SyncStart {
                agent,
                cwd,
                project,
                model,
                origin,
                tab,
                run,
            } => {
                text("agent", &agent, 100)?;
                text("cwd", &cwd, FILE * 4)?;
                if let Some(model) = &model {
                    text("model", model, 100)?;
                }
                let project = match project {
                    Some(id) => Some(self.project(&id)?),
                    None => self
                        .registry
                        .and_then(|registry| registry.project_for_path(Path::new(&cwd)))
                        .map(|found| found.id),
                };
                let origin = origin
                    .as_deref()
                    .and_then(Origin::parse)
                    .unwrap_or(Origin::External);
                if agent == board_core::ORCHESTRATOR_AGENT && origin != Origin::VyneAcp {
                    return Err(Error::refused(
                        "the orchestrator is Vyne's own session: choose another agent name",
                    ));
                }
                let mut session = tx.new_session(
                    &agent,
                    origin,
                    model.as_deref(),
                    &cwd,
                    project.as_ref(),
                    self.now,
                )?;
                // Only a Vyne terminal has a tab to jump to.
                if let (Some(tab), Origin::VyneTerminal) = (&tab, origin) {
                    text("tab", tab, FILE)?;
                    tx.set_session_tab(session.id, tab)?;
                    session.tab = Some(tab.clone());
                }
                tx.log(
                    self.now,
                    "session.started",
                    Some(session.id),
                    None,
                    &json!({ "agent": agent, "cwd": cwd }),
                )?;
                // An agent the engine started under a host: its session is its run's, and the
                // run says which node it works on and in what role.
                let bound = match run {
                    None => Value::Null,
                    Some(run) => {
                        let row = tx
                            .read()
                            .run(run)?
                            .filter(|row| row.state.is_live())
                            .ok_or_else(|| Error::refused(format!("there is no live run {run}")))?;
                        tx.bind_run(run, session.id.0)?;
                        // Its session holds the node; the live host keeps the claim from
                        // lapsing (`expire_leases`), so no heartbeat is needed.
                        if let Some(mut card) = tx.read().card(row.node)? {
                            card.claim = Some(board_core::Claim {
                                session: session.id,
                                until_ms: self.now + self.timing.lease_ms,
                            });
                            tx.save_card(&card)?;
                        }
                        tx.log(
                            self.now,
                            "run.bound",
                            Some(session.id),
                            Some(row.node),
                            &json!({ "run": run }),
                        )?;
                        json!({ "id": run, "node": row.node.0, "role": row.role })
                    }
                };
                self.wake(tx, session.project.as_ref())?;
                let context = self.context(tx, &session)?;
                Ok(json!({
                    "session_id": session.id,
                    "project": session.project,
                    "context": context,
                    "heartbeat_every_secs": self.timing.lease_ms / 3000,
                    "run": bound,
                }))
            }
            Command::Hook { event, payload } => self.hook(tx, &event, &payload),
            Command::Wake { tabs } => self.wake_idle(tx, &tabs),
            Command::Heartbeat { session_id } => {
                // Extends the leases of the cards it holds, too.
                let session = self.session(tx, session_id)?;
                for mut card in tx.read().claimed_cards()? {
                    if card
                        .heartbeat(session.id, self.now, self.timing.lease_ms)
                        .is_ok()
                    {
                        tx.save_card(&card)?;
                    }
                }
                Ok(json!({}))
            }
            Command::EndSession { session_id } => {
                tx.end_session(session_id, self.now)?;
                for mut card in tx.read().claimed_cards()? {
                    let mine = card.claim.is_some_and(|claim| claim.session == session_id);
                    if mine && card.release(session_id, self.now).is_err() {
                        // Asking: the holder is gone, so the question goes with it.
                        card.claim = card.claim.map(|mut claim| {
                            claim.until_ms = 0;
                            claim
                        });
                        card.expire(self.now);
                        tx.withdraw_questions(card.id)?;
                    }
                    if mine {
                        self.save(tx, &card, "card.released", Some(session_id))?;
                    }
                }
                tx.log(
                    self.now,
                    "session.ended",
                    Some(session_id),
                    None,
                    &json!({}),
                )?;
                Ok(json!({}))
            }
            Command::NextWork { session_id } => {
                let session = self.session(tx, session_id)?;
                // A session of no project is offered nothing: no project's work is its.
                let reused = finished(&tx.read(), session.id)? > 0;
                let cards = match &session.project {
                    Some(project) => {
                        self.wake(tx, Some(project))?;
                        tx.read().cards(Some(project))?
                    }
                    None => Vec::new(),
                };
                let open = queue_is_open(&tx.read())?;
                let mut offered = Vec::new();
                for card in &cards {
                    // A fresh agent may have been started for the card, with its model.
                    if offered_to(&session.agent, card, open)
                        && takeable(card, &cards)
                        && (!reused || runs_model(&tx.read(), card, &session)?)
                    {
                        offered.push(card_with_attachments(&tx.read(), card)?);
                    }
                }
                // A goal's ready node whose master chose this kind of agent (M54).
                if let Some(project) = &session.project {
                    for card in self.external_offers(tx, project, &session.agent)? {
                        offered.push(card_with_attachments(&tx.read(), &card)?);
                    }
                }
                let context = self.context(tx, &session)?;
                Ok(
                    json!({ "cards": offered, "holding": context["holding"], "answers": context["answers"] }),
                )
            }
            Command::Claim {
                session_id,
                card_id,
                files: named,
            } => {
                let session = self.session(tx, session_id)?;
                let mut card = self.card_of(tx, &session, card_id)?;
                let waiting = waiting_on(&card, &tx.read().cards(Some(&card.project))?);
                if !waiting.is_empty() {
                    let list: Vec<String> = waiting.iter().map(|id| format!("#{}", id.0)).collect();
                    return Err(Error::refused(format!(
                        "card #{} needs {} completed first",
                        card.id.0,
                        list.join(", ")
                    )));
                }
                // A goal's node a worker the board started is on is that worker's (M54).
                if tx.read().has_live_run(card.id)?
                    && !tx
                        .read()
                        .runs()?
                        .iter()
                        .any(|run| run.node == card.id && run.session == Some(session.id.0))
                {
                    return Err(Error::refused(format!(
                        "card #{} has an agent the board started on it",
                        card.id.0
                    )));
                }
                let busy = busy_sessions(&tx.read())?;
                let most = max_agents(&tx.read())?;
                if !busy.contains(&session.id) && busy.len() as u64 >= most {
                    return Err(Error::refused(format!(
                        "{most} agents already hold cards, as many as the board's Agents at once \
                         setting allows; claim it when one of them finishes"
                    )));
                }
                // A queued card nobody will be given goes to whoever claims it.
                if card.status == Status::Queued
                    && card.assignee.is_none()
                    && queue_is_open(&tx.read())?
                {
                    card.assign(&session.agent, self.now)?;
                    self.save(tx, &card, "card.assigned", Some(session.id))?;
                }
                let worktree = self.worktree(tx, &card)?;
                let named = self.named(worktree.as_deref(), &named)?;
                card.claim(
                    session.id,
                    &session.agent,
                    named.clone(),
                    self.now,
                    self.timing.lease_ms,
                )?;
                self.save(tx, &card, "card.claimed", Some(session.id))?;
                let mut overlaps = Vec::new();
                let claimed = tx.read().claimed_cards()?;
                // Paths are relative to the project, so only its own cards can share them.
                for other in claimed.iter().filter(|other| other.project == card.project) {
                    let shared = overlapping(&named, &other.files);
                    if other.id != card.id && !shared.is_empty() {
                        // A warning on both cards, to read in their steps (not a refusal).
                        for (on, session, with) in [
                            (card.id, session.id, other.id),
                            (
                                other.id,
                                other.claim.map_or(session.id, |c| c.session),
                                card.id,
                            ),
                        ] {
                            tx.add_step(
                                on,
                                session,
                                &format!("Warning: shares files with card {}", with.0),
                                &shared.join(", "),
                                StepKind::Edit,
                                StepStatus::Failed,
                                None,
                                self.now,
                            )?;
                        }
                        overlaps.push(json!({ "card_id": other.id, "files": shared }));
                    }
                }
                let card = card_with_attachments(&tx.read(), &card)?;
                Ok(json!({ "card": card, "overlaps": overlaps, "worktree": worktree }))
            }
            Command::Release {
                session_id,
                card_id,
            } => {
                let session = self.session(tx, session_id)?;
                let mut card = self.card_of(tx, &session, card_id)?;
                card.release(session.id, self.now)?;
                tx.withdraw_questions(card.id)?;
                self.save(tx, &card, "card.released", Some(session.id))?;
                self.wake(tx, Some(&card.project))?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::GetContext { session_id } => {
                let session = self.session(tx, session_id)?;
                self.context(tx, &session)
            }
            Command::SearchKnowledge {
                session_id,
                query,
                limit,
            } => {
                let session = self.session(tx, session_id)?;
                let Some(project) = &session.project else {
                    return Ok(json!({ "entries": [] }));
                };
                let found =
                    tx.read()
                        .search_knowledge(project, &query, limit.unwrap_or(10).min(MOST))?;
                Ok(json!({ "entries": found }))
            }
            Command::RecordKnowledge {
                session_id,
                kind,
                title,
                body,
                card_id,
                files: named,
                supersedes,
            } => {
                text("title", &title, TITLE)?;
                text("body", &body, TEXT)?;
                files(&named)?;
                let session = self.session(tx, session_id)?;
                let project = session.project.clone().ok_or_else(|| {
                    Error::refused(
                        "this session belongs to no project, so there is nowhere to record it: \
                         start it with a project, or in a directory of one",
                    )
                })?;
                if let Some(id) = card_id {
                    self.card_of(tx, &session, id)?;
                }
                let old = match supersedes {
                    Some(old) => Some(
                        tx.read()
                            .knowledge(old)?
                            .filter(|entry| entry.project == project)
                            .ok_or_else(|| {
                                Error::refused(format!(
                                    "there is no entry {} in this project",
                                    old.0
                                ))
                            })?,
                    ),
                    None => None,
                };
                let id =
                    tx.add_knowledge(&project, kind, &title, &body, card_id, &named, self.now)?;
                if let Some(old) = old
                    && !tx.close_knowledge(old.id, old.kind.closed_as())?
                {
                    return Err(Error::refused(format!(
                        "entry {} is closed already",
                        old.id.0
                    )));
                }
                tx.log(
                    self.now,
                    "knowledge.recorded",
                    Some(session.id),
                    card_id,
                    &json!({ "id": id }),
                )?;
                Ok(json!({ "id": id }))
            }
            Command::ReportStatus { session_id, status } => {
                text("status", &status, TITLE)?;
                let session = self.session(tx, session_id)?;
                let run = tx.read().run_of_session(session.id.0)?.ok_or_else(|| {
                    Error::refused("only an agent the board started has a status to report")
                })?;
                tx.set_run_report(run.id, &status, self.now)?;
                Ok(json!({}))
            }
            Command::ReportStep {
                session_id,
                card_id,
                title,
                detail,
                kind,
                status,
                files: touched,
            } => {
                text("title", &title, TITLE)?;
                if !detail.is_empty() {
                    text("detail", &detail, TEXT)?;
                }
                let session = self.session(tx, session_id)?;
                let card = self.card_of(tx, &session, card_id)?;
                self.holds(&card, &session)?;
                let touched = self.named(self.worktree(tx, &card)?.as_deref(), &touched)?;
                let detail = match touched.is_empty() {
                    true => detail,
                    false => format!("{detail}\nfiles: {}", touched.join(", "))
                        .trim_start()
                        .to_owned(),
                };
                let id = tx.add_step(
                    card.id,
                    session.id,
                    &title,
                    &detail,
                    kind,
                    status.unwrap_or(StepStatus::Done),
                    None,
                    self.now,
                )?;
                tx.log(
                    self.now,
                    "step.reported",
                    Some(session.id),
                    Some(card.id),
                    &json!({ "id": id }),
                )?;
                Ok(json!({ "id": id }))
            }
            Command::AttachScreenshot {
                session_id,
                card_id,
                path,
                title,
            } => {
                let session = self.session(tx, session_id)?;
                let card = self.card_of(tx, &session, card_id)?;
                self.holds(&card, &session)?;
                let path = self.screenshot(&card, &path)?;
                let title = title.unwrap_or_else(|| "Screenshot".to_owned());
                text("title", &title, TITLE)?;
                let id = tx.add_step(
                    card.id,
                    session.id,
                    &title,
                    "",
                    StepKind::Visual,
                    StepStatus::Done,
                    Some(&path),
                    self.now,
                )?;
                tx.log(
                    self.now,
                    "step.reported",
                    Some(session.id),
                    Some(card.id),
                    &json!({ "id": id }),
                )?;
                Ok(json!({ "id": id }))
            }
            Command::AskUser {
                session_id,
                card_id,
                question,
            } => {
                text("question", &question, TEXT)?;
                let session = self.session(tx, session_id)?;
                let mut card = self.card_of(tx, &session, card_id)?;
                card.ask(session.id, self.now)?;
                let id = tx.add_question(card.id, session.id, &question, self.now)?;
                self.save(tx, &card, "card.asked", Some(session.id))?;
                Ok(json!({
                    "question_id": id,
                    "note": "the user is asked; carry on with other work, and read the answer in next_work or get_context",
                }))
            }
            Command::CompleteCard {
                session_id,
                card_id,
                summary,
                handoff,
            } => {
                let session = self.session(tx, session_id)?;
                let mut card = self.card_of(tx, &session, card_id)?;
                card.complete(session.id, self.now)?;
                if let Some(handoff) = handoff.filter(|handoff| !handoff.trim().is_empty()) {
                    text("handoff", &handoff, TEXT)?;
                    card.handoff = Some(handoff);
                }
                if !summary.is_empty() {
                    text("summary", &summary, TEXT)?;
                    tx.add_step(
                        card.id,
                        session.id,
                        "Completed",
                        &summary,
                        StepKind::Command,
                        StepStatus::Done,
                        None,
                        self.now,
                    )?;
                }
                self.save(tx, &card, "card.completed", Some(session.id))?;
                // A card less for its agent: another that waited for room may go.
                self.wake(tx, Some(&card.project))?;
                let mut said = json!({ "card": card_json(&card) });
                if workers::mastered(tx, &card)?.is_some() {
                    said["reviewed_by"] = json!(self.reviewer(tx, &card)?);
                }
                Ok(said)
            }
            Command::FailCard {
                session_id,
                card_id,
                reason,
            } => {
                text("reason", &reason, TEXT)?;
                let session = self.session(tx, session_id)?;
                let mut card = self.card_of(tx, &session, card_id)?;
                card.fail(session.id, self.now)?;
                tx.add_step(
                    card.id,
                    session.id,
                    "Failed",
                    &reason,
                    StepKind::Command,
                    StepStatus::Failed,
                    None,
                    self.now,
                )?;
                self.save(tx, &card, "card.failed", Some(session.id))?;
                self.wake(tx, Some(&card.project))?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::ReportNewWork {
                session_id,
                card_id,
                title,
                why,
                files: named,
            } => {
                text("title", &title, TITLE)?;
                text("why", &why, TEXT)?;
                files(&named)?;
                let session = self.session(tx, session_id)?;
                let card = self.card_of(tx, &session, card_id)?;
                self.report_new_work(tx, &card, &title, &why, &named)
            }
            Command::UpdateFromGoal {
                session_id,
                card_id,
            } => {
                let session = self.session(tx, session_id)?;
                let card = self.card_of(tx, &session, card_id)?;
                self.update_from_goal(tx, &card)
            }
            Command::AddCard {
                project,
                title,
                detail,
                assignee,
                deliverable,
                draft,
                host,
            } => {
                text("title", &title, TITLE)?;
                if let Some(host) = &host {
                    check_host(host)?;
                }
                if !detail.is_empty() {
                    text("detail", &detail, TEXT)?;
                }
                let Some(slug) = deliverable else {
                    return Err(Error::refused(
                        "a card is a node of a goal: name its goal (deliverable)",
                    ));
                };
                if !valid_slug(&slug) {
                    return Err(Error::refused(format!(
                        "{slug:?} is not a deliverable slug: use a-z, 0-9 and -"
                    )));
                }
                let project = self.project(&project)?;
                // A goal not there yet is made, so that no card is of none (M58).
                if !tx
                    .read()
                    .deliverables(&project)?
                    .iter()
                    .any(|row| row.slug == slug)
                {
                    let goal = board_core::Deliverable {
                        slug: slug.clone(),
                        title: slug.clone(),
                        ..board_core::Deliverable::default()
                    };
                    let data = serde_json::to_string(&goal)
                        .map_err(|error| Error::refused(error.to_string()))?;
                    tx.put_deliverable(&project, &slug, &data, self.now)?;
                    tx.log(
                        self.now,
                        "deliverable.created",
                        None,
                        None,
                        &json!({ "project": project.0, "slug": slug }),
                    )?;
                }
                let mut card = tx.new_card(&project, &title, &detail, self.now)?;
                card.deliverable = Some(slug);
                card.host = host.filter(|h| !h.is_empty());
                tx.save_card(&card)?;
                tx.log(
                    self.now,
                    "card.created",
                    None,
                    Some(card.id),
                    &json!({ "title": title }),
                )?;
                if draft {
                    card.shelve(self.now)?;
                    if let Some(agent) = assignee {
                        text("assignee", &agent, 100)?;
                        card.choose(&agent, self.now)?;
                    }
                    self.save(tx, &card, "card.drafted", None)?;
                } else if let Some(agent) = assignee {
                    text("assignee", &agent, 100)?;
                    card.assign(&agent, self.now)?;
                    self.settle(tx, &mut card)?;
                    self.save(tx, &card, "card.assigned", None)?;
                } else {
                    self.route(tx, &mut card)?;
                }
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::Attach {
                card_id,
                title,
                path,
                text,
                url,
            } => self.attach(tx, card_id, title, path, text, url),
            Command::Detach { attachment_id } => self.detach(tx, attachment_id),
            Command::Assign {
                card_id,
                agent,
                model,
            } => {
                text("agent", &agent, 100)?;
                if let Some(model) = &model {
                    orchestrator::name("model", model)?;
                }
                let mut card = self.card(tx, card_id)?;
                // A draft keeps the agent chosen, and goes to it once it is promoted.
                if card.status == Status::Draft {
                    card.choose(&agent, self.now)?;
                } else if card.status == Status::NeedsYou {
                    card.pick(&agent, self.now)?;
                    // The orchestrator's question about whom to pick is answered.
                    tx.withdraw_questions(card.id)?;
                } else {
                    card.assign(&agent, self.now)?;
                    self.settle(tx, &mut card)?;
                }
                self.record_override(tx, card.id, &agent, model)?;
                self.save(tx, &card, "card.assigned", None)?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::Answer { card_id, answer } => {
                text("answer", &answer, TEXT)?;
                let mut card = self.card(tx, card_id)?;
                card.answer(self.now)?;
                if !tx.answer_question(card.id, &answer, self.now)? {
                    return Err(Error::refused("the card has no open question"));
                }
                self.save(tx, &card, "card.answered", None)?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::Retry { card_id } => {
                let mut card = self.card(tx, card_id)?;
                card.retry(self.now)?;
                self.save(tx, &card, "card.retried", None)?;
                self.route(tx, &mut card)?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::SetNeeds { card_id, needs } => {
                let card = self.card(tx, card_id)?;
                set_needs(tx, &card, &needs)?;
                let data = json!({ "needs": needs.iter().map(|id| id.0).collect::<Vec<_>>() });
                tx.log(self.now, "card.needs_set", None, Some(card.id), &data)?;
                Ok(json!({ "card": card_json(&self.card(tx, card_id)?) }))
            }
            Command::SetHost { card_id, host } => {
                check_host(&host)?;
                let mut card = self.card(tx, card_id)?;
                card.host = Some(host).filter(|h| !h.is_empty());
                tx.save_card(&card)?;
                let data = json!({ "host": card.host });
                tx.log(self.now, "card.host_set", None, Some(card.id), &data)?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::Cancel { card_id } => {
                let mut card = self.card(tx, card_id)?;
                card.cancel(self.now)?;
                tx.withdraw_questions(card.id)?;
                self.save(tx, &card, "card.cancelled", None)?;
                Ok(json!({ "card": card_json(&card) }))
            }
            Command::Changes { after } => {
                let events = tx.read().events(after, 500)?;
                let seq = events.last().map_or(after, |event| event.0);
                let kinds: Vec<&str> = events.iter().map(|event| event.2.as_str()).collect();
                let more = events.len() == 500;
                let events: Vec<Value> = events
                    .iter()
                    .map(|event| json!({ "kind": event.2, "data": event.3 }))
                    .collect();
                Ok(json!({ "seq": seq, "more": more, "kinds": kinds, "events": events }))
            }
            Command::Knowledge {
                project,
                query,
                limit,
            } => {
                let project = ProjectId(project);
                let limit = limit.unwrap_or(50).min(200);
                let read = tx.read();
                let entries = match query.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
                    Some(text) => read.search_knowledge(&project, text, limit)?,
                    None => read.recent_knowledge(&project, limit)?,
                };
                Ok(json!({ "knowledge": entries }))
            }
            Command::Cards { project } => {
                let project = project.map(ProjectId);
                Ok(json!({ "cards": tx.read().cards(project.as_ref())? }))
            }
            Command::CardDetail { card_id } => {
                let card = self.card(tx, card_id)?;
                let read = tx.read();
                // The worktree's changes are for the panel; a repository that cannot be read
                // shows none, rather than failing the card.
                let changes = match (&card.deliverable, self.root(&card.project)) {
                    (Some(slug), Some(root)) => board_git::changes(&root, slug).ok(),
                    _ => None,
                };
                let who = match &card.deliverable {
                    Some(goal) => {
                        let master = master::master_json(tx, &card.project, goal)?;
                        self.reviewer_why(tx, &swarm::Accepts::read(tx)?, &master, &card)?
                    }
                    None => None,
                };
                Ok(json!({
                    "card": card_json(&card),
                    "reviewer": who.as_ref().map(|why| if why.is_some() { "user" } else { "master" }),
                    "reviewer_why": who.flatten(),
                    "steps": read.steps(card.id)?,
                    "questions": read.questions(card.id)?,
                    "attachments": read.attachments(&card)?,
                    "assignment": self.assignment_of(tx, card.id)?,
                    "worktree": changes,
                    "runs_on": self.host_of(tx, &card)?,
                }))
            }
            Command::Sessions {} => {
                let open = tx.read().open_sessions()?;
                let live: Vec<&Session> = open
                    .iter()
                    .filter(|s| s.live(self.now, self.timing.session_ms))
                    .collect();
                Ok(json!({ "sessions": live }))
            }
            Command::Settings {} => {
                let read = tx.read();
                let mut settings = serde_json::Map::new();
                for key in SETTINGS {
                    let default = if *key == "keep_background" || *key == SPAWN || *key == NOTIFY {
                        "true"
                    } else {
                        "false"
                    };
                    let value = read.setting(key)?.unwrap_or_else(|| default.to_owned());
                    settings.insert((*key).to_owned(), Value::String(value));
                }
                let most = max_agents(&read)?;
                settings.insert(MAX_AGENTS.to_owned(), Value::String(most.to_string()));
                for key in MODELS
                    .iter()
                    .chain(&[AGENT_HOST, AGENT_ROOT, swarm::ACCEPT_PATHS])
                {
                    let model = read.setting(key)?.unwrap_or_default();
                    settings.insert((*key).to_owned(), Value::String(model));
                }
                for (key, default) in [
                    (MASTER_AGENT, "claude-code"),
                    (swarm::WHO_ACCEPTS, "master"),
                ] {
                    let value = read.setting(key)?.unwrap_or_else(|| default.to_owned());
                    settings.insert(key.to_owned(), Value::String(value));
                }
                let port = read.setting(HTTP_PORT)?;
                settings.insert(
                    HTTP_PORT.to_owned(),
                    Value::String(port.unwrap_or_else(|| DEFAULT_HTTP_PORT.to_string())),
                );
                Ok(Value::Object(settings))
            }
            Command::SetSetting { key, value } => {
                let port = key == HTTP_PORT && value.parse::<u16>().is_ok_and(|port| port >= 1024);
                let agents = key == MAX_AGENTS
                    && value
                        .parse::<u64>()
                        .is_ok_and(|n| (1..=MOST_AGENTS).contains(&n));
                if key == MAX_AGENTS && !agents {
                    return Err(Error::refused(format!(
                        "agents at once is a number from 1 to {MOST_AGENTS}"
                    )));
                }
                let model = MODELS.contains(&key.as_str());
                if model && !value.is_empty() {
                    orchestrator::name("model", &value)?;
                }
                // Handed to ssh as its host: nothing it would read as an option or split.
                let text = key == AGENT_HOST || key == AGENT_ROOT;
                if text
                    && (value.starts_with('-')
                        || value.chars().any(char::is_control)
                        || (key == AGENT_HOST && value.chars().any(char::is_whitespace)))
                {
                    return Err(Error::refused(format!(
                        "{key} may not start with - or hold a control character, and a host no space"
                    )));
                }
                // Who accepts a finished node (M53), and the paths the user keeps.
                let accepts = key == swarm::WHO_ACCEPTS;
                if accepts && !matches!(value.as_str(), "user" | "master" | "master_except") {
                    return Err(Error::refused(
                        "who accepts nodes is user, master or master_except",
                    ));
                }
                let master = key == MASTER_AGENT;
                if master {
                    orchestrator::name("agent", &value)?;
                }
                let paths = key == swarm::ACCEPT_PATHS;
                if paths {
                    let named: Vec<String> = value
                        .split(',')
                        .map(|path| path.trim().to_owned())
                        .filter(|path| !path.is_empty())
                        .collect();
                    files(&named)?;
                }
                // The program an agent kind runs as (M54): an absolute path. Not an agent's
                // tool: only Vyne and the user's own `vyne` calls reach settings.
                let panels = key == GOAL_PANELS;
                if panels
                    && !value
                        .split(',')
                        .filter(|panel| !panel.is_empty())
                        .all(|panel| ALL_PANELS.split(',').any(|known| known == panel))
                {
                    return Err(Error::refused(format!(
                        "the goal's panels are some of {ALL_PANELS}, comma-separated"
                    )));
                }
                let program = key.starts_with(workers::AGENT_PROGRAM);
                if program {
                    orchestrator::name("agent", &key[workers::AGENT_PROGRAM.len()..])?;
                    if !Path::new(&value).is_absolute() || value.chars().any(char::is_control) {
                        return Err(Error::refused(format!(
                            "{key} is the absolute path of the program to run"
                        )));
                    }
                }
                if !port
                    && !program
                    && !agents
                    && !model
                    && !text
                    && !accepts
                    && !master
                    && !paths
                    && !panels
                    && (!SETTINGS.contains(&key.as_str())
                        || !matches!(value.as_str(), "true" | "false"))
                {
                    return Err(Error::refused(format!(
                        "settings are {SETTINGS:?}, each true or false"
                    )));
                }
                tx.set_setting(&key, &value)?;
                tx.log(
                    self.now,
                    "setting.changed",
                    None,
                    None,
                    &json!({ key: value }),
                )?;
                Ok(json!({}))
            }
            Command::Remotes {} => Ok(json!({ "remotes": remotes(&tx.read())? })),
            Command::SetRemote { remote } => {
                remote.check().map_err(Error::Refused)?;
                let mut all = remotes(&tx.read())?;
                all.retain(|have| have.name != remote.name);
                all.push(remote.clone());
                save_remotes(tx, &all)?;
                let data = json!({ "name": remote.name });
                tx.log(self.now, "remote.set", None, None, &data)?;
                Ok(json!({}))
            }
            Command::RemoveRemote { name } => {
                let mut all = remotes(&tx.read())?;
                let before = all.len();
                all.retain(|have| have.name != name);
                if all.len() == before {
                    return Err(Error::refused(format!("no remote is named {name}")));
                }
                save_remotes(tx, &all)?;
                tx.log(
                    self.now,
                    "remote.removed",
                    None,
                    None,
                    &json!({ "name": name }),
                )?;
                Ok(json!({}))
            }
            Command::Projects {} => {
                let projects = self.registry.map(|r| r.projects()).unwrap_or_default();
                Ok(json!({ "projects": projects }))
            }
            Command::AddProject { path } => {
                let registry = self
                    .registry
                    .ok_or_else(|| Error::refused("no project registry"))?;
                let added = registry
                    .add_project(Path::new(&path))
                    .map_err(Error::Refused)?;
                tx.log(
                    self.now,
                    "project.added",
                    None,
                    None,
                    &json!({ "id": added.id }),
                )?;
                Ok(json!({ "project": added }))
            }
            Command::RemoveProject { project } => {
                let registry = self
                    .registry
                    .ok_or_else(|| Error::refused("no project registry"))?;
                registry
                    .remove_project(&ProjectId(project.clone()))
                    .map_err(Error::Refused)?;
                tx.log(
                    self.now,
                    "project.removed",
                    None,
                    None,
                    &json!({ "id": project }),
                )?;
                Ok(json!({}))
            }
        }
    }

    /// Only the holder reports on a card.
    fn holds(&self, card: &Card, session: &Session) -> Result<()> {
        match card.claim {
            Some(claim) if claim.session == session.id => Ok(()),
            _ => Err(Error::refused(format!(
                "this session does not hold card {}: claim it first",
                card.id.0
            ))),
        }
    }

    /// A project's root, where Vyne knows it.
    fn root(&self, project: &ProjectId) -> Option<PathBuf> {
        self.registry?.project(project).map(|info| info.root)
    }

    /// The worktree a card works in, made if it is not there yet. Cards of no deliverable
    /// have none, and neither do those of a project Vyne has no root for.
    fn worktree(&self, tx: &Tx<'_>, card: &Card) -> Result<Option<PathBuf>> {
        // A node of a goal with a master works in its own worktree (M54).
        if let Some(worktree) = self.node_worktree(tx, card)? {
            return Ok(Some(worktree));
        }
        let (Some(slug), Some(root)) = (&card.deliverable, self.root(&card.project)) else {
            return Ok(None);
        };
        board_git::ensure(&root, slug)
            .map(Some)
            .map_err(|error| Error::refused(format!("the worktree of {slug}: {error}")))
    }

    /// File names an agent gives. Without a worktree they are relative to the project;
    /// with one they must lie inside it (relative to it, or absolute under it), and come
    /// back relative to it: nothing outside the deliverable's worktree is named.
    fn named(&self, worktree: Option<&Path>, names: &[String]) -> Result<Vec<String>> {
        let Some(worktree) = worktree else {
            files(names)?;
            return Ok(names.to_vec());
        };
        if names.len() > FILES {
            return Err(Error::refused(format!("name at most {FILES} files")));
        }
        names
            .iter()
            .map(|name| {
                inside(worktree, name)
                    .filter(|_| name.len() <= FILE && !name.contains(['\0', '\\']))
                    .ok_or_else(|| {
                        Error::refused(format!(
                            "{name:?} is outside this deliverable's worktree {}: agents write only \
                             inside it, so use a path relative to it",
                            worktree.display()
                        ))
                    })
            })
            .collect()
    }

    /// Checks a screenshot and, where the project's root is known, keeps a copy of it in
    /// `<root>/.vyne/screenshots`, so it outlives the temporary file the agent took it to.
    fn screenshot(&self, card: &Card, path: &str) -> Result<String> {
        let file = Path::new(path);
        let ext = checked_file("the screenshot", path)?
            .filter(|e| IMAGES.contains(&e.as_str()))
            .ok_or_else(|| Error::refused("the screenshot must be a png, jpg, gif or webp"))?;
        let Some(root) = self.root(&card.project) else {
            return Ok(path.to_owned());
        };
        let dir = root.join(".vyne").join("screenshots");
        let kept = dir.join(format!("card{}-{}.{ext}", card.id.0, self.now));
        let copy = ignored_dir(&dir).and_then(|()| std::fs::copy(file, &kept));
        copy.map_err(|error| Error::refused(format!("could not keep the screenshot: {error}")))?;
        Ok(kept.to_string_lossy().into_owned())
    }

    /// Where a project keeps its attachments: `<root>/.vyne/attachments`, which git is told
    /// to leave alone. None where Vyne knows no root for the project.
    fn attachments_dir(&self, project: &ProjectId) -> Option<PathBuf> {
        Some(self.root(project)?.join(".vyne").join("attachments"))
    }

    /// Keeps a copy of a file attached to `card` in its project, so the card's agent can
    /// open it wherever the original goes. A picture is an image, anything else a file.
    fn keep(&self, card: &Card, path: &str) -> Result<(AttachmentKind, String, String)> {
        let ext = checked_file("the file", path)?;
        let kind = match ext {
            Some(ext) if IMAGES.contains(&ext.as_str()) => AttachmentKind::Image,
            _ => AttachmentKind::File,
        };
        let dir = self.attachments_dir(&card.project).ok_or_else(|| {
            Error::refused(
                "Vyne knows no folder for this card's project, so the file has nowhere to be \
                 kept: add the project first",
            )
        })?;
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_owned());
        ignored_dir(&dir)
            .map_err(|error| Error::refused(format!("could not keep the file: {error}")))?;
        let mut kept = dir.join(format!("card{}-{}-{name}", card.id.0, self.now));
        let mut again = 1;
        while kept.exists() {
            kept = dir.join(format!("card{}-{}-{again}-{name}", card.id.0, self.now));
            again += 1;
        }
        std::fs::copy(path, &kept)
            .map_err(|error| Error::refused(format!("could not keep the file: {error}")))?;
        Ok((kind, name, kept.to_string_lossy().into_owned()))
    }

    /// `board.attach`: exactly one of a path, a text or a link.
    fn attach(
        &self,
        tx: &Tx<'_>,
        card_id: CardId,
        title: Option<String>,
        path: Option<String>,
        body: Option<String>,
        url: Option<String>,
    ) -> Result<Value> {
        let card = self.card(tx, card_id)?;
        if tx.read().attachments(&card)?.len() >= ATTACHMENTS {
            return Err(Error::refused(format!(
                "a card holds at most {ATTACHMENTS} attachments: remove one first"
            )));
        }
        let (kind, named, body) = match (path, body, url) {
            (Some(path), None, None) => self.keep(&card, &path)?,
            (None, Some(body), None) => {
                text("the text", &body, TEXT)?;
                let first = body
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("text");
                let named: String = first.trim().chars().take(60).collect();
                (AttachmentKind::Text, named, body)
            }
            (None, None, Some(url)) => {
                text("the link", &url, URL)?;
                let lower = url.to_ascii_lowercase();
                let web = lower.starts_with("https://") || lower.starts_with("http://");
                if !web || url.chars().any(char::is_whitespace) {
                    return Err(Error::refused("a link must be an http or https address"));
                }
                (AttachmentKind::Link, url.clone(), url)
            }
            _ => {
                return Err(Error::refused(
                    "attach one thing: a file's path, a text or a url",
                ));
            }
        };
        let title = title.unwrap_or(named);
        text("the title", &title, TITLE)?;
        let made = tx.add_attachment(&card, kind, &title, &body, self.now)?;
        let data = json!({ "attachment": made.id, "kind": kind.as_str() });
        tx.log(self.now, "card.attached", None, Some(card.id), &data)?;
        Ok(json!({ "attachment": made }))
    }

    /// `board.detach`: the attachment goes, and so does the copy kept of its file.
    fn detach(&self, tx: &Tx<'_>, id: AttachmentId) -> Result<Value> {
        let gone: Attachment = tx
            .read()
            .attachment(id)?
            .ok_or_else(|| Error::refused(format!("there is no attachment {}", id.0)))?;
        let card = self.card(tx, gone.card)?;
        if card.project != gone.project {
            return Err(Error::refused(
                "that attachment is not of its card's project",
            ));
        }
        tx.remove_attachment(gone.id)?;
        let data = json!({ "attachment": gone.id });
        tx.log(self.now, "card.detached", None, Some(card.id), &data)?;
        let kept = self.attachments_dir(&gone.project);
        let file = matches!(gone.kind, AttachmentKind::Image | AttachmentKind::File);
        // Only a copy this engine made is removed, never a file of the user's.
        if file && kept.is_some_and(|dir| Path::new(&gone.body).starts_with(dir)) {
            std::fs::remove_file(&gone.body).ok();
        }
        Ok(json!({}))
    }
}

/// The remotes the user configured, kept as JSON in one setting (no migration).
fn remotes(read: &Reader<'_>) -> Result<Vec<Remote>> {
    let text = read.setting("remotes")?.unwrap_or_else(|| "[]".to_owned());
    serde_json::from_str(&text).map_err(|error| Error::refused(format!("remotes: {error}")))
}

fn save_remotes(tx: &Tx<'_>, all: &[Remote]) -> Result<()> {
    Ok(tx.set_setting("remotes", &json!(all).to_string())?)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod orchestrator_tests;

#[cfg(test)]
mod rules_tests;

/// The model an agent started on this card runs with: the one picked for the card (with this
/// agent), else the agent's model in Settings, else none (the agent's own default).
fn model_for(read: &Reader<'_>, card: &Card, agent: &str) -> Result<Option<String>> {
    if let Some(model) = picked_model(read, card, agent)? {
        return Ok(Some(model));
    }
    let set = read.setting(&format!("model.{agent}"))?;
    Ok(set.filter(|model| !model.is_empty()))
}

/// The model picked for the card with this agent, if one was.
fn picked_model(read: &Reader<'_>, card: &Card, agent: &str) -> Result<Option<String>> {
    let Some(data) = read.assignment(card.id)? else {
        return Ok(None);
    };
    let picked: board_core::Assignment = serde_json::from_str(&data)
        .map_err(|e| Error::refused(format!("a card's assignment is damaged: {e}")))?;
    Ok(picked.model.filter(|_| picked.agent == agent))
}
