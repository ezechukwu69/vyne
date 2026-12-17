//! Everything the window knows and does, as a state machine over keys and the engine's
//! replies. It draws nothing and touches nothing: a key may leave `Job`s to run, which
//! the window runs off the UI thread, and their answers come back as `Reply`s. That makes
//! the keyboard, which drives all of it, testable without a window.

use board_core::{Card, CardId, Knowledge, Origin, ProjectId, Remote, Section, Session, Status};
use serde_json::{Value, json};

use crate::AcpAgent;
use crate::engine::{AgentRow, Polled, Work};
use crate::model::{
    self, Detail, LANES, Layout, Move, Snapshot, find_project, focused_column, step,
};
use crate::views::{Coverage, RuleView};

mod attach;
mod mouse;
mod rules;
mod work;

pub use rules::{FIELDS as RULE_FIELDS, Pane, RuleEditor, RulesTab, RulesView};
pub use work::{
    DeliverableEditor, FIELDS as DELIVERABLE_FIELDS, HINTS as DELIVERABLE_HINTS, WorkTab, WorkView,
};

/// One keystroke, as the window reads it.
#[derive(Clone, Debug, Default)]
pub struct Key {
    /// `enter`, `escape`, `backspace`, `tab`, `up`, `down`, `left`, `right`, `space`, or
    /// the key's character.
    pub name: String,
    pub ctrl: bool,
    pub alt: bool,
    /// What the key types, if it types: with Shift applied, and nothing for a chord.
    pub text: Option<String>,
}

impl Key {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            text: (name.chars().count() == 1).then(|| name.to_owned()),
            ..Self::default()
        }
    }

    pub fn ctrl(name: &str) -> Self {
        Self {
            ctrl: true,
            text: None,
            ..Self::new(name)
        }
    }

    /// The text this key types, none for a chord.
    fn typed(&self) -> Option<&str> {
        if self.ctrl || self.alt {
            None
        } else {
            self.text
                .as_deref()
                .filter(|t| !t.chars().any(char::is_control))
        }
    }

    /// Whether it is this key, with no Control or Alt.
    fn is(&self, what: &str) -> bool {
        !self.ctrl
            && !self.alt
            && match self.typed() {
                Some(text) => text == what,
                None => self.name == what,
            }
    }
}

/// A line being typed. It only appends and deletes at the end, which is all an answer, a
/// search or a port needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input(pub String);

impl Input {
    /// Applies a key to the line; whether it was one that edits.
    fn edit(&mut self, key: &Key) -> bool {
        if key.ctrl && key.name == "u" {
            self.0.clear();
        } else if key.name == "backspace" {
            self.0.pop();
        } else if let Some(text) = key.typed() {
            self.0.push_str(text);
        } else {
            return false;
        }
        true
    }
}

/// What a typed line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Answer,
    MaxAgents,
    Filter,
    Knowledge,
    Port,
    Remote,
    AddProject,
    /// The preview's description of a card.
    Preview,
    /// One field of the rule form.
    RuleField(usize),
    DeliverableField(usize),
    ImportTitle,
    ImportSplit,
    /// An orchestrator or import setting, by name.
    Setting(&'static str),
    /// The DirectApi key, typed once and handed to the keychain; never shown.
    ApiKey,
    /// The title of a new draft card of this stage, in the project being shown.
    NewDraft(board_core::Stage),
    /// A piece of text, or a link, to attach to this card.
    AttachText(CardId),
    AttachLink(CardId),
    /// The cards this card waits for, as numbers.
    Needs(CardId),
    /// The machine this card's agent runs on.
    Host(CardId),
    /// The model an agent runs with by default, by agent.
    Model(&'static str),
    /// A text setting, by key (`agent_host` or `agent_root`).
    Text(&'static str),
}

/// A choice in the command menu's style: type to narrow, arrows to move, RET to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub title: String,
    pub items: Vec<String>,
    pub filter: String,
    pub selected: usize,
    pub then: Then,
}

/// The words of the host menu that are not hosts.
pub(super) const HOST_DEFAULT: &str = "default";
pub(super) const HOST_LOCAL: &str = "local";
pub(super) const HOST_TYPED: &str = "other…";
/// The menu word for an agent's own default model.
pub(super) const DEFAULT_MODEL: &str = "default";
/// The model aliases Claude Code's `--model` takes; another model is typed in Settings.
pub(super) const CLAUDE_MODELS: &[&str] = &["opus", "sonnet", "haiku"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Reassign(CardId),
    /// The agent and model to run this card with.
    Model(CardId),
    Project,
    /// A menu of what the keys do here: each item, by its label, is the key pressed, on
    /// the card if there is one (the right-click menu).
    Press(Option<CardId>, Vec<(String, String)>),
    /// What to attach to this card.
    Attach(CardId),
    /// The machine to run this card's agent on.
    Host(CardId),
    /// The stage to put this card in.
    Stage(CardId),
    /// The agent, the model or the host of the deliverable edited.
    DeliverableAgent,
    DeliverableModel,
    DeliverableHost,
}

impl Menu {
    /// The indexes of the items the filter leaves.
    pub fn visible(&self) -> Vec<usize> {
        let filter = self.filter.to_lowercase();
        (0..self.items.len())
            .filter(|i| self.items[*i].to_lowercase().contains(&filter))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Typing(Target, Input),
    Menu(Menu),
}

/// An action that takes a second press of its key, so nothing is lost by one slip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Armed {
    CancelCard(CardId),
    RemoveProject(String),
    RemoveRemote(String),
    RotateToken,
    DeleteRule(i64),
    RemoveDeliverable(String),
    RejectPlan(i64),
    AcceptAbove,
}

/// The detail panel of one card.
#[derive(Clone, Debug)]
pub struct Panel {
    pub card: CardId,
    pub detail: Option<Detail>,
    /// Whether the answer box has been put in front of the user already for this card.
    pub asked: bool,
}

/// What the window runs for the state, off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// A `board.` command; the message is shown when it worked.
    Call {
        tool: &'static str,
        args: Value,
        done: String,
    },
    Detail(CardId),
    /// Lists the machines a card's agent can run on, for its host menu.
    /// The machines an agent can run on, for a card or, with none, the deliverable edited.
    Machines(Option<CardId>),
    Knowledge {
        project: String,
        query: String,
    },
    Detect,
    /// Show the terminal this session runs in.
    Jump(Session),
    /// Start `agent` in a Vyne terminal in `directory`, given `prompt` to begin with; on
    /// `remote`, a host and the folder there projects go in, when it is set.
    Start {
        agent: String,
        model: Option<String>,
        directory: std::path::PathBuf,
        prompt: String,
        remote: Option<(String, String)>,
    },
    Diff {
        slug: &'static str,
        install: bool,
    },
    Apply {
        slug: &'static str,
        install: bool,
    },
    Launchers,
    RotateToken,
    /// Hands the DirectApi key to the keychain.
    SetKey(String),
    ClearKey,
    /// Asks whether the keychain holds a key.
    KeyStatus,
    /// Writes a project's knowledge to `.vyne/knowledge.{md,json}`.
    Export {
        project: String,
        format: &'static str,
    },
    Rules {
        project: String,
    },
    Coverage {
        project: String,
    },
    Preview {
        project: String,
        args: Value,
    },
    RulesExport {
        project: String,
        path: std::path::PathBuf,
    },
    RulesImport {
        project: String,
        path: std::path::PathBuf,
    },
    /// The engine drafts a rule of the card.
    RuleDraft(CardId),
    Work {
        project: String,
    },
    /// The system's file picker, for files to attach to this card.
    PickFiles(CardId),
}

/// What a job, or a poll, found.
// One is sent now and then over a channel, so its size does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum Reply {
    Polled(Result<Polled, String>),
    Done(Result<String, String>),
    Detail(CardId, Result<Detail, String>),
    Knowledge(Result<Vec<Knowledge>, String>),
    /// Whether the keychain holds the DirectApi key.
    Key(bool),
    Agents(Vec<AgentRow>),
    /// The ACP agents Vyne can start, from the host.
    Acp(Vec<AcpAgent>),
    /// The machines for the host menu of a card.
    Machines(Option<CardId>, Vec<crate::Machine>),
    Diff {
        slug: &'static str,
        install: bool,
        result: Result<String, String>,
    },
    Rules(Result<Vec<RuleView>, String>),
    Coverage(Result<Coverage, String>),
    Preview(Result<Vec<String>, String>),
    Draft(Result<board_core::Rule, String>),
    Work(Result<Work, String>),
}

/// The agents screen's own state.
#[derive(Clone, Debug, Default)]
pub struct Agents {
    pub rows: Vec<AgentRow>,
    /// The ACP agents Vyne can start (M46), with the version each was given.
    pub acp: Vec<AcpAgent>,
    /// A diff shown and waiting for RET.
    pub diff: Option<(&'static str, bool, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct KnowledgeView {
    pub query: String,
    pub entries: Vec<Knowledge>,
    pub expanded: bool,
}

/// A row of the settings screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingRow {
    Flag(&'static str, &'static str),
    /// How many agents may hold cards at once (`max_agents`).
    MaxAgents,
    /// The model this agent (`claude-code` or `codex`) runs with when Vyne starts it.
    Model(&'static str),
    /// A setting typed as text: `agent_host` or `agent_root`.
    Text(&'static str),
    Launchers,
    Port,
    Rotate,
    Remote(usize),
    AddRemote,
    OrchEnabled,
    OrchBackend,
    /// The DirectApi key in the OS keychain: RET sets it, `x` clears it.
    OrchKey,
    /// A number or a name of the orchestrator's settings: `agent`, `model`, `endpoint`,
    /// `confidence`, `timeout`, `calls`, `cost`, `price_in` or `price_out`.
    Orch(&'static str),
    ImportSource(&'static str),
    /// `depth` or `threshold`.
    ImportNumber(&'static str),
    ImportAuto,
    ImportWriteBack,
}

pub struct State {
    pub screen: Section,
    pub project: Option<ProjectId>,
    pub snapshot: Snapshot,
    /// Whether the engine answered the last poll, and if not, why.
    pub error: Option<String>,
    pub message: String,
    pub now_ms: u64,
    pub synced_ms: Option<u64>,
    seq: i64,
    first: bool,
    tick: u64,
    pub focus: Option<CardId>,
    pub folded: [bool; 3],
    /// Only the cards that need the user (the docked Needs You panel).
    pub needs_only: bool,
    pub filter: String,
    pub panel: Option<Panel>,
    pub mode: Mode,
    pub armed: Option<Armed>,
    chord: Option<&'static str>,
    pub list: usize,
    pub agents: Agents,
    pub knowledge: KnowledgeView,
    /// Whether the keychain holds the DirectApi key; `None` until asked.
    pub api_key: Option<bool>,
    pub rules: RulesView,
    pub work: WorkView,
    /// What the window was asked to open, until the board has it.
    open_project: Option<String>,
    open_card: Option<CardId>,
    jobs: Vec<Job>,
}

/// The agents a card may be given to, besides those with a live session.
const KINDS: [&str; 9] = [
    "claude-code",
    "codex",
    "gemini",
    "copilot",
    "cursor",
    "amp",
    "goose",
    "opencode",
    "aider",
];

impl State {
    pub fn new(project: Option<String>, card: Option<CardId>) -> Self {
        Self {
            screen: Section::Workflow,
            project: None,
            snapshot: Snapshot::default(),
            error: Some("connecting to the engine".to_owned()),
            message: String::new(),
            now_ms: 0,
            synced_ms: None,
            seq: 0,
            first: true,
            tick: 0,
            focus: None,
            folded: [false; 3],
            needs_only: false,
            filter: String::new(),
            panel: None,
            mode: Mode::Normal,
            armed: None,
            chord: None,
            list: 0,
            agents: Agents::default(),
            knowledge: KnowledgeView::default(),
            api_key: None,
            rules: RulesView::default(),
            work: WorkView::default(),
            open_project: project,
            open_card: card,
            jobs: Vec::new(),
        }
    }

    pub fn take_jobs(&mut self) -> Vec<Job> {
        std::mem::take(&mut self.jobs)
    }

    /// What the next poll asks: after which event, whether it is the first, whether to
    /// refetch whatever happened, and which card's detail is open.
    pub fn next_poll(&mut self) -> (i64, bool, bool, Option<CardId>) {
        self.tick += 1;
        (
            self.seq,
            self.first,
            self.tick.is_multiple_of(5),
            self.panel.as_ref().map(|p| p.card),
        )
    }

    pub fn layout(&self) -> Layout {
        let mut layout = model::layout(&self.snapshot.cards, self.project.as_ref(), &self.filter);
        if self.needs_only {
            for lane in &mut layout {
                for (column, cards) in lane.iter_mut().enumerate() {
                    if column != model::Column::NeedsYou.index() {
                        cards.clear();
                    }
                }
            }
        }
        layout
    }

    /// Shows a screen the way a docked panel does: the lanes (all, or only the cards that
    /// need the user) or knowledge.
    pub fn show(&mut self, screen: Section, needs_only: bool) {
        self.needs_only = needs_only;
        if self.screen != screen {
            self.goto(screen);
        }
        self.mend_focus_after_fold();
        let layout = self.layout();
        if focused_column(&layout, self.focus).is_none() {
            self.focus = step(&layout, &self.folded, None, Move::Down);
            self.sync_panel();
        }
    }

    /// The sessions the Agents screen lists, in its order: Vyne's agent panel, Vyne's
    /// terminals, then the others. The list's rows after the tools are these.
    pub fn live_sessions(&self) -> Vec<&Session> {
        [Origin::VyneAcp, Origin::VyneTerminal, Origin::External]
            .into_iter()
            .flat_map(|origin| {
                self.snapshot
                    .sessions
                    .iter()
                    .filter(move |s| s.origin == origin)
            })
            .collect()
    }

    /// The session a card is held by, if any.
    pub fn holder_of(&self, card: CardId) -> Option<&Session> {
        let claim = self.snapshot.card(card)?.claim.as_ref()?;
        self.snapshot
            .sessions
            .iter()
            .find(|s| s.id == claim.session)
    }

    /// Asks to jump to the terminal of a session, or says why it cannot.
    fn jump_to(&mut self, session: Option<Session>) {
        match session {
            Some(s) if s.origin == Origin::VyneTerminal => self.jobs.push(Job::Jump(s)),
            Some(_) => self.message = "this agent was not started in a Vyne terminal".to_owned(),
            None => self.message = "no agent holds this card".to_owned(),
        }
    }

    /// Starts the card's agent (Claude Code if it has none) in a Vyne terminal, told to
    /// claim the card. The engine never starts agents; Vyne may, and this is how.
    fn start_agent(&mut self, card: CardId) {
        let Some(card) = self.snapshot.card(card) else {
            return;
        };
        if !startable(card.status) {
            self.message = "only a card that waits for an agent can be started".to_owned();
            return;
        }
        let most = self.max_agents();
        if self.busy_agents() >= most {
            self.message = format!(
                "{most} agents already hold cards, as many as Agents at once (Settings) allows"
            );
            return;
        }
        let agent = card
            .assignee
            .clone()
            .unwrap_or_else(|| "claude-code".to_owned());
        let picked = self
            .panel
            .as_ref()
            .filter(|p| p.card == card.id)
            .and_then(|p| p.detail.as_ref())
            .and_then(|d| d.assignment.as_ref())
            .filter(|a| a.agent == agent)
            .and_then(|a| a.model.clone());
        let model = picked.or_else(|| self.default_model(&agent));
        // The engine says where the card's agent runs once its panel is open: its own host,
        // else its deliverable's, else the setting. Otherwise its own host, else the setting.
        let detail = self
            .panel
            .as_ref()
            .filter(|p| p.card == card.id)
            .and_then(|p| p.detail.as_ref())
            .and_then(|d| d.runs_on.clone());
        let host = detail.or_else(|| match card.host.as_deref() {
            Some("local") => Some(String::new()),
            Some(host) if !host.is_empty() => Some(host.to_owned()),
            _ => self.agent_host(),
        });
        let remote = host
            .filter(|host| !host.is_empty())
            .map(|host| (host, self.agent_root()));
        self.jobs.push(Job::Start {
            agent,
            model,
            directory: card.project.0.clone().into(),
            prompt: start_prompt(card),
            remote,
        });
        self.message = "starting the agent…".to_owned();
    }

    /// The agents and models a card can run with, as `agent model`: each agent's default,
    /// its model in Settings, and for Claude Code its model aliases.
    fn model_choices(&self) -> Vec<String> {
        let mut items = Vec::new();
        for agent in ["claude-code", "codex"] {
            items.push(format!("{agent} {DEFAULT_MODEL}"));
            if let Some(set) = self.default_model(agent) {
                items.push(format!("{agent} {set}"));
            }
            if agent == "claude-code" {
                items.extend(CLAUDE_MODELS.iter().map(|m| format!("{agent} {m}")));
            }
        }
        let mut seen = Vec::new();
        items.retain(|i| {
            let new = !seen.contains(i);
            seen.push(i.clone());
            new
        });
        items
    }

    /// The model an agent runs with unless its card names one (Settings), if set.
    pub fn default_model(&self, agent: &str) -> Option<String> {
        let set = self.snapshot.settings.get(&format!("model.{agent}"));
        set.filter(|m| !m.is_empty()).cloned()
    }

    /// The host `s` starts a card's agent on (the Agents run on setting), if not this machine.
    pub fn agent_host(&self) -> Option<String> {
        let set = self.snapshot.settings.get("agent_host");
        set.filter(|h| !h.is_empty()).cloned()
    }

    /// The folder on that host projects are cloned into, by their folder's name; `~` if unset.
    pub fn agent_root(&self) -> String {
        let set = self.snapshot.settings.get("agent_root");
        set.filter(|r| !r.is_empty())
            .cloned()
            .unwrap_or_else(|| "~".to_owned())
    }

    /// The board's Agents at once setting.
    pub fn max_agents(&self) -> usize {
        self.snapshot
            .settings
            .get("max_agents")
            .and_then(|n| n.parse().ok())
            .unwrap_or(3)
    }

    /// How many agent sessions hold a card now.
    fn busy_agents(&self) -> usize {
        let mut holders: Vec<i64> = self
            .snapshot
            .cards
            .iter()
            .filter_map(|card| card.claim.as_ref().map(|claim| claim.session.0))
            .collect();
        holders.sort_unstable();
        holders.dedup();
        holders.len()
    }

    pub fn focused_card(&self) -> Option<&Card> {
        self.focus.and_then(|id| self.snapshot.card(id))
    }

    /// The project the knowledge screen and new work are about.
    fn working_project(&self) -> Option<String> {
        self.project
            .as_ref()
            .map(|p| p.0.clone())
            .or_else(|| self.snapshot.projects.first().map(|p| p.id.0.clone()))
    }

    pub fn project_name(&self) -> String {
        match &self.project {
            Some(id) => self
                .snapshot
                .projects
                .iter()
                .find(|p| &p.id == id)
                .map_or_else(|| id.0.clone(), |p| p.name.clone()),
            None => "All projects".to_owned(),
        }
    }

    /// The agents a card can be given to.
    pub fn agent_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .snapshot
            .sessions
            .iter()
            .map(|s| s.agent.clone())
            .collect();
        names.extend(KINDS.iter().map(|k| (*k).to_owned()));
        let mut seen = Vec::new();
        names.retain(|n| {
            let new = !seen.contains(n);
            seen.push(n.clone());
            new
        });
        names
    }

    pub fn settings_rows(&self) -> Vec<SettingRow> {
        let mut rows = vec![
            SettingRow::Flag("keep_background", "Keep running in the background"),
            SettingRow::Flag("start_at_login", "Start at login"),
            SettingRow::Flag("paused", "Pause sync"),
            SettingRow::Launchers,
            SettingRow::Port,
            SettingRow::Rotate,
        ];
        rows.extend((0..self.snapshot.remotes.len()).map(SettingRow::Remote));
        rows.push(SettingRow::AddRemote);
        rows.extend([
            SettingRow::OrchEnabled,
            SettingRow::OrchBackend,
            SettingRow::OrchKey,
            SettingRow::Orch("agent"),
            SettingRow::Orch("model"),
            SettingRow::Orch("endpoint"),
            SettingRow::Orch("price_in"),
            SettingRow::Orch("price_out"),
            SettingRow::Orch("confidence"),
            SettingRow::Orch("timeout"),
            SettingRow::Orch("calls"),
            SettingRow::Orch("cost"),
        ]);
        rows.extend(
            crate::views::SOURCES
                .iter()
                .map(|s| SettingRow::ImportSource(s)),
        );
        rows.extend([
            SettingRow::ImportNumber("depth"),
            SettingRow::ImportNumber("threshold"),
            SettingRow::ImportAuto,
            SettingRow::ImportWriteBack,
            SettingRow::Flag("spawn_agents", "Start agents for waiting cards"),
            SettingRow::MaxAgents,
            SettingRow::Model("claude-code"),
            SettingRow::Model("codex"),
            SettingRow::Text("agent_host"),
            SettingRow::Text("agent_root"),
        ]);
        rows
    }

    /// How many rows the current list screen has.
    fn rows(&self) -> usize {
        match self.screen {
            Section::Projects => self.snapshot.projects.len() + 1,
            Section::Agents => self.agents.rows.len() + self.snapshot.sessions.len(),
            Section::Knowledge => self.knowledge.entries.len(),
            Section::Settings => self.settings_rows().len(),
            Section::Rules => self.rules_shown().len(),
            Section::Deliverables => self.work.len(),
            Section::Workflow => 0,
        }
    }

    // ---- replies ----

    pub fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::Polled(Ok(polled)) => {
                self.error = None;
                self.seq = polled.seq;
                self.synced_ms = Some(self.now_ms);
                if let Some(snapshot) = polled.snapshot {
                    self.snapshot = snapshot;
                    self.first_open();
                    self.mend_focus();
                    if self.list >= self.rows().max(1) {
                        self.list = 0;
                    }
                    self.refetch();
                }
                self.first = false;
                if let Some((id, detail)) = polled.detail {
                    self.set_detail(id, detail);
                }
            }
            Reply::Polled(Err(why)) => self.error = Some(why),
            Reply::Done(Ok(message)) => {
                self.message = message;
                // Whatever it changed arrives as an event on the next poll; a list screen
                // asks again now, so that its own change shows at once.
                self.refetch();
            }
            Reply::Done(Err(why)) => self.message = why,
            Reply::Rules(Ok(rows)) => {
                self.rules.rows = rows;
                self.list = self.list.min(self.rows().saturating_sub(1));
            }
            Reply::Coverage(Ok(found)) => self.rules.coverage = Some(found),
            Reply::Preview(Ok(lines)) => self.rules.preview = lines,
            Reply::Draft(Ok(rule)) => self.draft_arrived(rule),
            Reply::Work(Ok(found)) => {
                self.work_arrived(found);
                self.list = self.list.min(self.rows().saturating_sub(1));
            }
            Reply::Rules(Err(why))
            | Reply::Coverage(Err(why))
            | Reply::Preview(Err(why))
            | Reply::Draft(Err(why))
            | Reply::Work(Err(why)) => self.message = why,
            Reply::Detail(id, Ok(detail)) => self.set_detail(id, detail),
            Reply::Detail(_, Err(why)) => self.message = why,
            Reply::Knowledge(Ok(entries)) => {
                self.knowledge.entries = entries;
                self.list = self
                    .list
                    .min(self.knowledge.entries.len().saturating_sub(1));
            }
            Reply::Knowledge(Err(why)) => self.message = why,
            Reply::Key(set) => self.api_key = Some(set),
            Reply::Agents(rows) => self.agents.rows = rows,
            Reply::Acp(acp) => self.agents.acp = acp,
            Reply::Machines(card, machines) => {
                self.message.clear();
                match card {
                    Some(card) => self.host_menu(card, &machines),
                    None => self.deliverable_host_menu(&machines),
                }
            }
            Reply::Diff {
                slug,
                install,
                result,
            } => match result {
                Ok(text) if text.is_empty() => {
                    self.message = format!("{slug}: nothing to change");
                    self.agents.diff = None;
                }
                Ok(text) => self.agents.diff = Some((slug, install, text)),
                Err(why) => self.message = why,
            },
        }
    }

    /// Asks again for what the screen being shown lists.
    fn refetch(&mut self) {
        match self.screen {
            Section::Rules => self.fetch_rules(),
            Section::Deliverables => self.fetch_work(),
            _ => {}
        }
    }

    /// Opens what the window was asked to: the project, and the card with its panel.
    fn first_open(&mut self) {
        if let Some(named) = self.open_project.take() {
            match find_project(&self.snapshot.projects, &named) {
                Some(found) => self.project = Some(found.id.clone()),
                None => self.message = format!("no project {named}"),
            }
        }
        if let Some(id) = self.open_card.take() {
            match self.snapshot.card(id) {
                Some(card) => {
                    self.project.get_or_insert_with(|| card.project.clone());
                    self.screen = Section::Workflow;
                    self.focus = Some(id);
                    self.open_panel(id);
                }
                None => self.message = format!("no card {}", id.0),
            }
        }
    }

    /// Keeps focus on a card that is on the board.
    fn mend_focus(&mut self) {
        let layout = self.layout();
        if focused_column(&layout, self.focus).is_none() {
            self.focus = step(&layout, &self.folded, None, Move::Down);
            self.sync_panel();
        }
    }

    fn set_detail(&mut self, id: CardId, detail: Detail) {
        let Some(panel) = self.panel.as_mut().filter(|p| p.card == id) else {
            return;
        };
        // A question answered, and then another asked, puts the box in front again.
        if detail.open_question().is_none() {
            panel.asked = false;
        }
        let wants_answer = detail.open_question().is_some() && !panel.asked;
        panel.detail = Some(detail);
        if wants_answer && self.mode == Mode::Normal {
            panel.asked = true;
            self.mode = Mode::Typing(Target::Answer, Input::default());
        }
    }

    fn open_panel(&mut self, card: CardId) {
        self.panel = Some(Panel {
            card,
            detail: None,
            asked: false,
        });
        self.jobs.push(Job::Detail(card));
    }

    /// The panel follows focus while it is open.
    fn sync_panel(&mut self) {
        match (self.panel.as_ref().map(|p| p.card), self.focus) {
            (Some(open), Some(focus)) if open != focus => {
                if matches!(self.mode, Mode::Typing(Target::Answer, _)) {
                    self.mode = Mode::Normal;
                }
                self.open_panel(focus);
            }
            (Some(_), None) => self.panel = None,
            _ => {}
        }
    }

    // ---- keys ----

    pub fn key(&mut self, key: &Key) {
        let armed = self.armed.take();
        let chord = self.chord.take();
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Typing(target, input) => self.typing(target, input, key),
            Mode::Menu(menu) => self.menu(menu, key),
            Mode::Normal => self.normal(key, armed, chord),
        }
    }

    fn typing(&mut self, target: Target, mut input: Input, key: &Key) {
        if key.name == "escape" {
            match target {
                Target::Filter => self.filter.clear(),
                Target::Knowledge => {
                    self.knowledge.query.clear();
                    self.search();
                }
                _ => {}
            }
            self.message.clear();
            return;
        }
        if key.name == "enter" {
            self.enter(target, &input.0);
            return;
        }
        if input.edit(key) {
            match target {
                Target::Filter => {
                    self.filter.clone_from(&input.0);
                    self.mend_focus();
                }
                Target::Knowledge => {
                    self.knowledge.query.clone_from(&input.0);
                    self.search();
                }
                _ => {}
            }
        }
        self.mode = Mode::Typing(target, input);
    }

    fn enter(&mut self, target: Target, text: &str) {
        let text = text.trim();
        match target {
            Target::Answer => {
                let card = self.panel.as_ref().map(|p| p.card);
                let (Some(card), false) = (card, text.is_empty()) else {
                    self.mode = Mode::Typing(Target::Answer, Input(text.to_owned()));
                    return;
                };
                self.call(
                    "board.answer",
                    json!({ "card_id": card, "answer": text }),
                    "answered",
                );
            }
            Target::Filter | Target::Knowledge => {}
            Target::Preview => self.preview_entered(text),
            Target::RuleField(field) => self.rule_field_entered(field, text),
            Target::DeliverableField(field) => self.deliverable_field_entered(field, text),
            Target::ImportTitle => self.import_title_entered(text),
            Target::ImportSplit => self.import_split_entered(text),
            Target::Setting(field) => self.setting_entered(field, text),
            Target::ApiKey if text.is_empty() => {
                self.message = "no key typed: nothing changed".to_owned()
            }
            Target::ApiKey => self.jobs.push(Job::SetKey(text.to_owned())),
            Target::Port => self.call(
                "board.set_setting",
                json!({ "key": "http_port", "value": text }),
                format!("HTTP port set to {text}: restart `vyne mcp --http {text}` to use it"),
            ),
            Target::Model(agent) => {
                let done = if text.is_empty() {
                    format!("{agent} runs with its own default model")
                } else {
                    format!("{agent} runs with {text} unless a card names another")
                };
                self.call(
                    "board.set_setting",
                    json!({ "key": format!("model.{agent}"), "value": text }),
                    done,
                );
            }
            Target::Text(key) => {
                let done = match (key, text.is_empty()) {
                    ("agent_host", true) => "agents start on this machine".to_owned(),
                    ("agent_host", false) => format!("s starts agents on {text}"),
                    (_, true) => "projects go in the home folder there".to_owned(),
                    (_, false) => format!("projects go in {text} there"),
                };
                self.call(
                    "board.set_setting",
                    json!({ "key": key, "value": text }),
                    done,
                );
            }
            Target::MaxAgents => self.call(
                "board.set_setting",
                json!({ "key": "max_agents", "value": text }),
                format!("at most {text} agents hold cards at once"),
            ),
            Target::Remote => match parse_remote(text) {
                Ok(remote) => {
                    let done = format!("remote {} saved", remote.name);
                    self.call("board.set_remote", json!({ "remote": remote }), done);
                }
                Err(why) => {
                    self.message = why;
                    self.mode = Mode::Typing(Target::Remote, Input(text.to_owned()));
                }
            },
            Target::NewDraft(..) if text.is_empty() => {
                self.message = "no title typed: no draft made".to_owned()
            }
            Target::NewDraft(stage) => match self.draft_project() {
                Some(project) => self.call(
                    "board.add_card",
                    json!({ "project": project, "stage": stage, "title": text, "draft": true }),
                    format!("draft {text:?} made"),
                ),
                None => self.message = "choose a project first (C-x p p)".to_owned(),
            },
            Target::AttachText(_) | Target::AttachLink(_) => self.attach_typed(target, text),
            Target::Needs(card) => {
                let ids: Result<Vec<i64>, _> = text
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|w| !w.is_empty())
                    .map(|w| w.trim_start_matches('#').parse::<i64>())
                    .collect();
                match ids {
                    Ok(ids) => {
                        let done = if ids.is_empty() {
                            "needs nothing now"
                        } else {
                            "needs set"
                        };
                        self.call(
                            "board.set_needs",
                            json!({ "card_id": card, "needs": ids }),
                            done,
                        );
                    }
                    Err(_) => {
                        self.message = "card numbers only, like 12 15".to_owned();
                        self.mode = Mode::Typing(Target::Needs(card), Input(text.to_owned()));
                    }
                }
            }
            Target::Host(card) => {
                let host = text.trim();
                if !board_core::valid_host(host) {
                    self.message = "a host has no space and does not start with -".to_owned();
                    self.mode = Mode::Typing(Target::Host(card), Input(text.to_owned()));
                    return;
                }
                let done = match host {
                    "" => "its agent starts where its deliverable and Settings say",
                    "local" => "its agent starts on this machine",
                    _ => "its agent starts on that host",
                };
                self.call(
                    "board.set_host",
                    json!({ "card_id": card, "host": host }),
                    done,
                );
            }
            Target::AddProject => self.call(
                "board.add_project",
                json!({ "path": text }),
                format!("project {text} added"),
            ),
        }
    }

    fn menu(&mut self, mut menu: Menu, key: &Key) {
        let visible = menu.visible();
        match key.name.as_str() {
            "escape" => return,
            "enter" => {
                if let Some(item) = visible.get(menu.selected).map(|i| menu.items[*i].clone()) {
                    self.chosen(&menu.then, &item);
                }
                return;
            }
            "down" => menu.selected = (menu.selected + 1).min(visible.len().saturating_sub(1)),
            "up" => menu.selected = menu.selected.saturating_sub(1),
            "n" if key.ctrl => {
                menu.selected = (menu.selected + 1).min(visible.len().saturating_sub(1));
            }
            "p" if key.ctrl => menu.selected = menu.selected.saturating_sub(1),
            "backspace" => {
                menu.filter.pop();
                menu.selected = 0;
            }
            _ => {
                if let Some(text) = key.typed() {
                    menu.filter.push_str(text);
                    menu.selected = 0;
                }
            }
        }
        self.mode = Mode::Menu(menu);
    }

    /// The menu of where a card's agent can run: its default, this machine, each machine the
    /// host knows, and a host typed. The first word of an item is the host.
    fn host_menu(&mut self, card: CardId, machines: &[crate::Machine]) {
        let mut items = vec![
            format!("{HOST_DEFAULT}  its deliverable's host, else Agents run on"),
            format!("{HOST_LOCAL}  this machine"),
        ];
        items.extend(
            machines
                .iter()
                .map(|m| format!("{}  {} · {}", m.host, m.name, m.what)),
        );
        items.push(format!("{HOST_TYPED}  type your own"));
        let now = self.snapshot.card(card).and_then(|c| c.host.clone());
        let selected = now
            .and_then(|host| {
                items
                    .iter()
                    .position(|i| i.split("  ").next() == Some(&host))
            })
            .unwrap_or(0);
        self.mode = Mode::Menu(Menu {
            title: "Run this card's agent on".to_owned(),
            items,
            filter: String::new(),
            selected,
            then: Then::Host(card),
        });
    }

    /// Puts a card in a stage, as carrying it there would: a draft stays a draft.
    fn stage_chosen(&mut self, card: CardId, item: &str) {
        let Some(found) = self.snapshot.card(card) else {
            return;
        };
        let Some(lane) = LANES.iter().position(|s| s.as_str() == item) else {
            return;
        };
        if LANES[lane] == found.stage {
            self.message = format!("already in {item}");
            return;
        }
        let draft = found.status == Status::Draft;
        self.move_card(card, lane, draft, None);
    }

    fn host_chosen(&mut self, card: CardId, item: &str) {
        let host = item.split("  ").next().unwrap_or_default();
        match host {
            HOST_TYPED => {
                let now = self.snapshot.card(card).and_then(|c| c.host.clone());
                self.mode = Mode::Typing(Target::Host(card), Input(now.unwrap_or_default()));
            }
            HOST_DEFAULT => self.call(
                "board.set_host",
                json!({ "card_id": card, "host": "" }),
                "its agent starts where its deliverable and Settings say",
            ),
            _ => self.call(
                "board.set_host",
                json!({ "card_id": card, "host": host }),
                format!("its agent starts on {host}"),
            ),
        }
    }

    fn chosen(&mut self, then: &Then, item: &str) {
        match then {
            Then::Model(card) => {
                let (agent, model) = item.split_once(' ').unwrap_or((item, DEFAULT_MODEL));
                let model = (model != DEFAULT_MODEL).then_some(model);
                self.call(
                    "board.assign",
                    json!({ "card_id": card, "agent": agent, "model": model }),
                    format!(
                        "runs with {agent} {}",
                        model.unwrap_or("(its default model)")
                    ),
                );
            }
            Then::Reassign(card) => self.call(
                "board.assign",
                json!({ "card_id": card, "agent": item }),
                format!("assigned to {item}"),
            ),
            Then::Project => {
                let project = self.snapshot.projects.iter().find(|p| p.name == item);
                self.pick_project(project.map(|p| p.id.clone()));
            }
            Then::Attach(card) => self.attach_chosen(*card, item),
            Then::Host(card) => self.host_chosen(*card, item),
            Then::Stage(card) => self.stage_chosen(*card, item),
            Then::DeliverableAgent | Then::DeliverableModel | Then::DeliverableHost => {
                self.deliverable_chosen(then, item);
            }
            Then::Press(card, keys) => {
                if let Some((_, key)) = keys.iter().find(|(label, _)| label == item) {
                    let key = key.clone();
                    self.press_on(*card, &key);
                }
            }
        }
    }

    fn call(&mut self, tool: &'static str, args: Value, done: impl Into<String>) {
        self.jobs.push(Job::Call {
            tool,
            args,
            done: done.into(),
        });
    }

    /// A command about the project being worked in: `args` gains its `project`.
    fn project_call(&mut self, tool: &'static str, mut args: Value, done: impl Into<String>) {
        match self.working_project() {
            Some(project) => {
                args["project"] = json!(project);
                self.call(tool, args, done);
            }
            None => self.message = "choose a project first".to_owned(),
        }
    }

    /// The folder of the project being worked in.
    fn project_root(&self) -> Option<std::path::PathBuf> {
        let id = self.working_project()?;
        self.snapshot
            .projects
            .iter()
            .find(|p| p.id.0 == id)
            .map(|p| p.root.clone())
    }

    /// The tab a key moves to, in a screen with `count` tabs.
    fn tab_key(&self, key: &Key, count: usize, current: usize) -> Option<usize> {
        if key.is("]") || key.is("l") || key.name == "tab" || key.name == "right" {
            Some((current + 1) % count)
        } else if key.is("[") || key.is("h") || key.name == "left" {
            Some((current + count - 1) % count)
        } else {
            None
        }
    }

    fn search(&mut self) {
        if let Some(project) = self.working_project() {
            self.jobs.push(Job::Knowledge {
                project,
                query: self.knowledge.query.clone(),
            });
        }
    }

    fn goto(&mut self, screen: Section) {
        self.screen = screen;
        self.list = 0;
        self.message.clear();
        match screen {
            Section::Agents => self.jobs.push(Job::Detect),
            Section::Knowledge => self.search(),
            Section::Rules => self.fetch_rules(),
            Section::Deliverables => self.fetch_work(),
            Section::Settings => self.jobs.push(Job::KeyStatus),
            _ => {}
        }
    }

    fn normal(&mut self, key: &Key, armed: Option<Armed>, chord: Option<&'static str>) {
        // C-x p p: the editor's own way to switch project.
        match (chord, key) {
            (Some("C-x"), k) if k.is("p") => {
                self.chord = Some("C-x p");
                return;
            }
            (Some("C-x p"), k) if k.is("p") => return self.project_menu(),
            (Some(_), k) if k.name == "escape" => return,
            _ => {}
        }
        if key.ctrl && key.name == "x" {
            self.chord = Some("C-x");
            return;
        }
        // A form being filled keeps its keys: a digit or P in it must not leave the screen.
        let editing = self.rules.editor.is_some() || self.work.editor.is_some();
        if !editing
            && let Some(number) = key.typed().and_then(|t| t.parse::<usize>().ok())
            && (1..=Section::ALL.len()).contains(&number)
        {
            return self.goto(Section::ALL[number - 1]);
        }
        if !editing && key.is("P") {
            let value = if self.snapshot.paused {
                "false"
            } else {
                "true"
            };
            let done = if self.snapshot.paused {
                "sync resumed"
            } else {
                "sync paused"
            };
            return self.call(
                "board.set_setting",
                json!({ "key": "paused", "value": value }),
                done,
            );
        }
        match self.screen {
            Section::Workflow => self.workflow(key, armed),
            Section::Projects => self.projects(key, armed),
            Section::Agents => self.agents(key),
            Section::Knowledge => self.knowledge(key),
            Section::Settings => self.settings(key, armed),
            Section::Rules => self.rules_key(key, armed),
            Section::Deliverables => self.work_key(key, armed),
        }
    }

    fn project_menu(&mut self) {
        let mut items = vec!["All projects".to_owned()];
        items.extend(self.snapshot.projects.iter().map(|p| p.name.clone()));
        self.mode = Mode::Menu(Menu {
            title: "Project".to_owned(),
            items,
            filter: String::new(),
            selected: 0,
            then: Then::Project,
        });
    }

    /// Moves in a list screen; whether the key was a move.
    fn walk(&mut self, key: &Key) -> bool {
        let last = self.rows().saturating_sub(1);
        if key.is("j") || key.name == "down" || (key.ctrl && key.name == "n") {
            self.list = (self.list + 1).min(last);
        } else if key.is("k") || key.name == "up" || (key.ctrl && key.name == "p") {
            self.list = self.list.saturating_sub(1);
        } else {
            return false;
        }
        true
    }

    fn workflow(&mut self, key: &Key, armed: Option<Armed>) {
        let go = if key.is("h") || key.name == "left" {
            Some(Move::Left)
        } else if key.is("l") || key.name == "right" {
            Some(Move::Right)
        } else if key.is("k") || key.name == "up" || (key.ctrl && key.name == "p") {
            Some(Move::Up)
        } else if key.is("j") || key.name == "down" || (key.ctrl && key.name == "n") {
            Some(Move::Down)
        } else {
            None
        };
        if let Some(to) = go {
            self.focus = step(&self.layout(), &self.folded, self.focus, to);
            self.sync_panel();
            return;
        }
        let carry = match key.typed() {
            Some("H") => Some(Move::Left),
            Some("J") => Some(Move::Down),
            Some("K") => Some(Move::Up),
            Some("L") => Some(Move::Right),
            _ => None,
        };
        if let (Some(to), Some(card)) = (carry, self.focus) {
            return self.carry(card, to);
        }
        if key.is("n") {
            return self.new_draft();
        }
        if key.is("z") {
            if let Some((lane, _)) = focused_column(&self.layout(), self.focus) {
                self.folded[lane] = !self.folded[lane];
                self.mend_focus_after_fold();
            }
        } else if key.is("/") {
            self.mode = Mode::Typing(Target::Filter, Input(self.filter.clone()));
        } else if key.name == "enter" {
            if let Some(id) = self.focus {
                self.open_panel(id);
            }
        } else if key.is("q") || key.name == "escape" {
            self.panel = None;
        } else if let Some(panel) = &self.panel {
            let card = panel.card;
            self.panel_action(card, key, armed);
        }
    }

    fn mend_focus_after_fold(&mut self) {
        let layout = self.layout();
        let hidden = focused_column(&layout, self.focus).is_some_and(|(lane, _)| self.folded[lane]);
        if hidden {
            self.focus = step(&layout, &self.folded, None, Move::Down);
            self.sync_panel();
        }
    }

    fn panel_action(&mut self, card: CardId, key: &Key, armed: Option<Armed>) {
        let Some(status) = self.snapshot.card(card).map(|c| c.status) else {
            return;
        };
        if key.is("r") {
            if status == Status::Failed {
                self.call(
                    "board.retry",
                    json!({ "card_id": card }),
                    "back in the queue",
                );
            } else {
                self.message = "only a failed card can be retried".to_owned();
            }
        } else if key.is("A") {
            self.attach_menu(card);
        } else if key.is("a") {
            let items = self.agent_names();
            self.mode = Mode::Menu(Menu {
                title: "Give the card to".to_owned(),
                items,
                filter: String::new(),
                selected: 0,
                then: Then::Reassign(card),
            });
        } else if key.is("c") {
            if matches!(status, Status::Completed | Status::Failed) {
                self.message = "this card is already finished".to_owned();
            } else if armed == Some(Armed::CancelCard(card)) {
                self.call("board.cancel", json!({ "card_id": card }), "cancelled");
            } else {
                self.armed = Some(Armed::CancelCard(card));
                self.message = "press c again to cancel this card".to_owned();
            }
        } else if key.is("t") {
            let holder = self.holder_of(card).cloned();
            self.jump_to(holder);
        } else if key.is("m") {
            self.mode = Mode::Menu(Menu {
                title: "Run the card with".to_owned(),
                items: self.model_choices(),
                filter: String::new(),
                selected: 0,
                then: Then::Model(card),
            });
        } else if key.is("N") {
            let now = self
                .snapshot
                .card(card)
                .map(|c| c.needs.clone())
                .unwrap_or_default();
            let now: Vec<String> = now.iter().map(|id| id.0.to_string()).collect();
            self.mode = Mode::Typing(Target::Needs(card), Input(now.join(" ")));
        } else if key.is("p") {
            let now = self.snapshot.card(card).map(|c| c.stage);
            self.mode = Mode::Menu(Menu {
                title: "Put the card in".to_owned(),
                items: LANES.iter().map(|s| s.as_str().to_owned()).collect(),
                filter: String::new(),
                selected: LANES.iter().position(|s| Some(*s) == now).unwrap_or(0),
                then: Then::Stage(card),
            });
        } else if key.is("o") {
            self.message = "listing the machines…".to_owned();
            self.jobs.push(Job::Machines(Some(card)));
        } else if key.is("s") {
            self.start_agent(card);
        } else if key.is("u") {
            self.jobs.push(Job::RuleDraft(card));
        } else if key.is("y") {
            self.approve_proposal(card);
        } else if key.is("i") {
            let open = self
                .panel
                .as_ref()
                .and_then(|p| p.detail.as_ref())
                .is_some_and(|d| d.open_question().is_some());
            if open {
                self.mode = Mode::Typing(Target::Answer, Input::default());
            } else {
                self.message = "this card asks nothing".to_owned();
            }
        }
    }

    /// `y` on a card the rules proposed an agent for, and that waits for the user to approve.
    fn approve_proposal(&mut self, card: CardId) {
        let proposal = self
            .panel
            .as_ref()
            .and_then(|p| p.detail.as_ref())
            .and_then(|d| d.assignment.clone());
        match (self.snapshot.card(card).map(|c| c.status), proposal) {
            (Some(Status::NeedsYou), Some(found)) => self.call(
                "board.assign",
                json!({ "card_id": card, "agent": found.agent }),
                format!("approved: given to {}", found.agent),
            ),
            _ => self.message = "nothing waits for your approval on this card".to_owned(),
        }
    }

    fn projects(&mut self, key: &Key, armed: Option<Armed>) {
        if self.walk(key) {
            return;
        }
        let chosen = self
            .list
            .checked_sub(1)
            .and_then(|i| self.snapshot.projects.get(i))
            .cloned();
        if key.name == "enter" {
            self.project = chosen.map(|p| p.id);
            self.focus = None;
            self.mend_focus();
            self.goto(Section::Workflow);
        } else if key.is("a") {
            self.mode = Mode::Typing(Target::AddProject, Input::default());
        } else if key.is("x")
            && let Some(project) = chosen
        {
            if armed == Some(Armed::RemoveProject(project.id.0.clone())) {
                self.call(
                    "board.remove_project",
                    json!({ "project": project.id }),
                    format!("{} removed from Vyne's projects", project.name),
                );
            } else {
                self.message = format!(
                    "press x again to forget {} (nothing on disk is touched)",
                    project.name
                );
                self.armed = Some(Armed::RemoveProject(project.id.0));
            }
        }
    }

    fn agents(&mut self, key: &Key) {
        if let Some((slug, install, _)) = self.agents.diff.clone() {
            if key.name == "enter" || key.is("y") {
                self.agents.diff = None;
                self.jobs.push(Job::Apply { slug, install });
            } else if key.name == "escape" || key.is("n") || key.is("q") {
                self.agents.diff = None;
            }
            return;
        }
        if self.walk(key) {
            return;
        }
        if key.is("t") {
            let chosen = self
                .list
                .checked_sub(self.agents.rows.len())
                .and_then(|i| self.live_sessions().get(i).map(|s| (*s).clone()));
            return match chosen {
                Some(s) => self.jump_to(Some(s)),
                None => {
                    self.message =
                        "choose a live session below the tools to jump to its terminal".to_owned()
                }
            };
        }
        let Some(row) = self.agents.rows.get(self.list) else {
            return;
        };
        let slug = row.slug;
        if key.is("c") {
            self.jobs.push(Job::Diff {
                slug,
                install: true,
            });
        } else if key.is("d") {
            self.jobs.push(Job::Diff {
                slug,
                install: false,
            });
        } else if key.is("g") {
            self.jobs.push(Job::Detect);
        }
    }

    fn knowledge(&mut self, key: &Key) {
        if self.walk(key) {
            self.knowledge.expanded = false;
        } else if key.is("/") {
            self.mode = Mode::Typing(Target::Knowledge, Input(self.knowledge.query.clone()));
        } else if key.name == "enter" {
            self.knowledge.expanded = !self.knowledge.expanded;
        } else if key.is("e") || key.is("E") {
            match self.working_project() {
                Some(project) => self.jobs.push(Job::Export {
                    project,
                    format: if key.is("e") { "markdown" } else { "json" },
                }),
                None => self.message = "open a project first".to_owned(),
            }
        }
    }

    fn settings(&mut self, key: &Key, armed: Option<Armed>) {
        if self.walk(key) {
            return;
        }
        let rows = self.settings_rows();
        let Some(row) = rows.get(self.list).cloned() else {
            return;
        };
        let activate = key.name == "enter" || key.is(" ") || key.name == "space";
        if activate && self.setting_row(&row) {
            return;
        }
        match row {
            SettingRow::OrchKey if key.is("x") => self.jobs.push(Job::ClearKey),
            SettingRow::Remote(i) if key.is("x") => {
                let name = self.snapshot.remotes[i].name.clone();
                if armed == Some(Armed::RemoveRemote(name.clone())) {
                    self.call(
                        "board.remove_remote",
                        json!({ "name": name }),
                        format!("remote {name} removed"),
                    );
                } else {
                    self.message = format!("press x again to remove remote {name}");
                    self.armed = Some(Armed::RemoveRemote(name));
                }
            }
            _ if !activate => {}
            SettingRow::Flag(key, label) => {
                let on = self.snapshot.flag(key);
                self.call(
                    "board.set_setting",
                    json!({ "key": key, "value": if on { "false" } else { "true" } }),
                    format!("{label}: {}", if on { "off" } else { "on" }),
                );
            }
            SettingRow::OrchKey => self.mode = Mode::Typing(Target::ApiKey, Input::default()),
            SettingRow::Launchers => self.jobs.push(Job::Launchers),
            SettingRow::Port => {
                let port = self
                    .snapshot
                    .settings
                    .get("http_port")
                    .cloned()
                    .unwrap_or_default();
                self.mode = Mode::Typing(Target::Port, Input(port));
            }
            SettingRow::Rotate => {
                if armed == Some(Armed::RotateToken) {
                    self.jobs.push(Job::RotateToken);
                } else {
                    self.message = "press RET again to rotate: every client of the endpoint must then be given the new token".to_owned();
                    self.armed = Some(Armed::RotateToken);
                }
            }
            SettingRow::Remote(i) => {
                let text = format_remote(&self.snapshot.remotes[i]);
                self.mode = Mode::Typing(Target::Remote, Input(text));
            }
            SettingRow::AddRemote => self.mode = Mode::Typing(Target::Remote, Input::default()),
            SettingRow::MaxAgents => {
                let most = self.max_agents().to_string();
                self.mode = Mode::Typing(Target::MaxAgents, Input(most));
            }
            SettingRow::Model(agent) => {
                let now = self.default_model(agent).unwrap_or_default();
                self.mode = Mode::Typing(Target::Model(agent), Input(now));
            }
            SettingRow::Text(key) => {
                let now = self.snapshot.settings.get(key).cloned().unwrap_or_default();
                self.mode = Mode::Typing(Target::Text(key), Input(now));
            }
            _ => {}
        }
    }
}

/// `name host [user=U] [port=N] [key=PATH] [jump=J]`: one remote on one line.
pub fn parse_remote(text: &str) -> Result<Remote, String> {
    let mut words = text.split_whitespace();
    let (Some(name), Some(host)) = (words.next(), words.next()) else {
        return Err("a remote is `name host [user=U] [port=N] [key=PATH] [jump=J]`".to_owned());
    };
    let mut remote = Remote {
        name: name.to_owned(),
        host: host.to_owned(),
        port: None,
        user: None,
        auth: board_core::Auth::Default,
        jump: None,
    };
    for word in words {
        match word.split_once('=') {
            Some(("user", v)) => remote.user = Some(v.to_owned()),
            Some(("port", v)) => {
                remote.port = Some(v.parse().map_err(|_| format!("{v} is not a port"))?);
            }
            Some(("key", v)) => remote.auth = board_core::Auth::Key(v.to_owned()),
            Some(("jump", v)) => remote.jump = Some(v.to_owned()),
            _ => return Err(format!("{word}: say user=, port=, key= or jump=")),
        }
    }
    remote.check()?;
    Ok(remote)
}

pub fn format_remote(remote: &Remote) -> String {
    let mut text = format!("{} {}", remote.name, remote.host);
    if let Some(user) = &remote.user {
        text.push_str(&format!(" user={user}"));
    }
    if let Some(port) = remote.port {
        text.push_str(&format!(" port={port}"));
    }
    if let board_core::Auth::Key(path) = &remote.auth {
        text.push_str(&format!(" key={path}"));
    }
    if let Some(jump) = &remote.jump {
        text.push_str(&format!(" jump={jump}"));
    }
    text
}

/// Whether a card waits for an agent, so that one may be started on it.
pub fn startable(status: Status) -> bool {
    matches!(
        status,
        Status::Queued | Status::Assigned | Status::WaitingForAgent
    )
}

/// What an agent started on a card is told first.
pub fn start_prompt(card: &Card) -> String {
    format!(
        "Work on Vyne Board card #{id} \"{title}\". First call the board's claim tool for card \
         {id}, then do the work it describes, reporting your steps to the board.",
        id = card.id.0,
        title = card.title
    )
}

#[cfg(test)]
mod screens_tests;
#[cfg(test)]
mod tests;
