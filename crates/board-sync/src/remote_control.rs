//! Claude Code's Remote Control of a goal's master: the user drives its session from claude.ai or
//! the mobile app (docs/board/wiring.md, "Remote Control").
//!
//! Whether it is on is kept in the run's row, so that a master started again has it too. Its link
//! opens the session to whoever is signed in to the user's account, so it and the reason Claude
//! Code gives when it cannot be turned on are kept in memory alone: never in the store, an event
//! or what an agent reads.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use board_core::node::events;
use board_store::{RunRow, Tx};

use crate::master::{MASTER, is_claude, live_master, plan_node};
use crate::{Context, Engine, Error, Result};

/// The setting that starts every new goal's master with it: `true` or `false` (the default).
pub(crate) const REMOTE_CONTROL: &str = "remote_control";
const FLAG: &str = "--remote-control";
const COMMAND: &str = "/remote-control";
const LINK: &str = "https://claude.ai/code/";
/// How long after its start an agent may take to connect, before it is asked why it did not.
const CONNECT_MS: u64 = 20_000;
/// How long after the command is typed its answer is read: what an earlier one said may still
/// be on the screen until then.
const ANSWER_MS: u64 = 1_500;
/// The rows of its screen read for what it said of the command.
const ROWS: usize = 60;

/// `agent_runs.remote`: asked for (a flag or the command), and seen connected.
const ASKED: &str = "asked";
const ON: &str = "on";

/// What is known of one run, while this engine runs.
#[derive(Clone, Default)]
pub(crate) struct Seen {
    link: Option<String>,
    /// Why it could not be turned on, in Claude Code's words.
    why: Option<String>,
    /// When the command was typed, while what its agent says of it is still to be read.
    typed: Option<u64>,
    /// The user was shown the panel that turns it off.
    leaving: bool,
    /// A hook said that it is not connected, long enough after its start.
    apart: bool,
}

pub(crate) type SeenRuns = Mutex<HashMap<i64, Seen>>;

fn all(seen: &SeenRuns) -> MutexGuard<'_, HashMap<i64, Seen>> {
    seen.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `args` of `program` with Remote Control under `name`, or without it: what an earlier start gave
/// is taken off. Before the prompt, which `--mcp-config`'s list of words would else take in.
pub(crate) fn with_remote(program: &str, mut args: Vec<String>, name: Option<&str>) -> Vec<String> {
    if !is_claude(program) {
        return args;
    }
    while let Some(at) = args.iter().position(|arg| arg == FLAG) {
        // Its name is optional, so a flag may follow instead.
        let named = args.get(at + 1).is_some_and(|next| !next.starts_with('-'));
        args.drain(at..at + 1 + usize::from(named));
    }
    if let Some(name) = name {
        args.splice(0..0, [FLAG.to_owned(), name.to_owned()]);
    }
    args
}

/// Whether a run started with `args` was asked to have it.
pub(crate) fn asked(args: &[String]) -> Option<&'static str> {
    args.iter().any(|arg| arg == FLAG).then_some(ASKED)
}

/// The link of a session, from its id as Claude Code gives it: nothing else is made a link.
fn link_of(id: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    (id.starts_with("session_") && id.len() <= 128 && id.chars().all(plain))
        .then(|| format!("{LINK}{id}"))
}

/// What Claude Code's screen says after the command was last typed.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Link(String),
    Off,
    Why(String),
    /// It asks first whether to turn it on.
    Asks,
    Nothing,
}

fn said(screen: &str) -> Said {
    let rows: Vec<&str> = screen.lines().map(str::trim).collect();
    let typed = rows.iter().rposition(|row| {
        row.trim_start_matches(['❯', '>', ' ', '\u{a0}'])
            .starts_with(COMMAND)
            && row.starts_with(['❯', '>'])
    });
    let Some(after) = typed.map(|at| &rows[at + 1..]) else {
        let asks = |row: &&str| row.to_lowercase().contains("remote control?");
        return if rows.iter().any(asks) {
            Said::Asks
        } else {
            Said::Nothing
        };
    };
    if after
        .iter()
        .any(|row| row.contains("Remote Control disconnected"))
    {
        return Said::Off;
    }
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let widest = screen
        .lines()
        .map(|row| row.trim_end().chars().count())
        .max();
    let first = screen.lines().count() - after.len();
    let found = after.iter().enumerate().find_map(|(at, row)| {
        let id = &row[row.find(LINK)? + LINK.len()..];
        let end = id.find(|c: char| !part(c)).unwrap_or(id.len());
        let mut whole = id[..end].to_owned();
        // A link that reaches the screen's edge goes on in the next row.
        let width = screen.lines().nth(first + at)?.trim_end().chars().count();
        if end == id.len()
            && Some(width) == widest
            && let Some(rest) = after.get(at + 1).filter(|rest| rest.chars().all(part))
        {
            whole.push_str(rest);
        }
        link_of(&whole)
    });
    if let Some(link) = found {
        return Said::Link(link);
    }
    if after
        .iter()
        .any(|row| row.to_lowercase().contains("remote control?"))
    {
        return Said::Asks;
    }
    // Its answer is the text at the ⎿ and the rows it goes on over.
    let Some(at) = after.iter().position(|row| row.starts_with('⎿')) else {
        return Said::Nothing;
    };
    let why: Vec<&str> = after[at..]
        .iter()
        .take_while(|row| !row.is_empty() && !row.starts_with(['❯', '─', '╭', '●', '✻']))
        .map(|row| row.trim_start_matches(['⎿', ' ', '\u{a0}']))
        .collect();
    let why = crate::chat::clean(&why.join(" "));
    if why.is_empty() || why.to_lowercase().contains("connecting") {
        Said::Nothing
    } else {
        Said::Why(why.chars().take(400).collect())
    }
}

impl Context<'_> {
    /// What a hook says of the run's connection: `vyne hook` hands on
    /// `CLAUDE_CODE_BRIDGE_SESSION_ID`, which Claude Code sets in its hooks while it is connected
    /// and takes away when it no longer is. None is from a `vyne` that does not hand it on.
    pub(crate) fn heard_remote(&self, tx: &Tx<'_>, run: &RunRow, id: Option<&str>) -> Result<()> {
        let Some(id) = id.filter(|_| run.role == MASTER) else {
            return Ok(());
        };
        let mut seen = all(self.seen);
        if let Some(link) = link_of(id) {
            let one = seen.entry(run.id).or_default();
            // A panel it was turned off in may still be open.
            *one = Seen {
                link: Some(link),
                leaving: one.leaving,
                ..Seen::default()
            };
            if run.remote.as_deref() != Some(ON) {
                tx.set_run_remote(run.id, Some(ON))?;
            }
        } else if id.is_empty() {
            if run.remote.as_deref() == Some(ON) {
                seen.remove(&run.id);
                tx.set_run_remote(run.id, None)?;
            } else if run.remote.is_some() && self.now.saturating_sub(run.started_ms) >= CONNECT_MS
            {
                seen.entry(run.id).or_default().apart = true;
            }
        }
        Ok(())
    }
}

impl Engine {
    /// The name its session has at claude.ai: the goal's, which the master's plan node has.
    fn remote_name(&self, run: &RunRow) -> Result<Option<String>> {
        Ok(self
            .lock()
            .read()
            .card(run.node)?
            .and_then(|card| card.deliverable))
    }

    fn master_of(&self, project: &str, goal: &str) -> Result<Option<RunRow>> {
        let context = self.context_at((self.clock)());
        self.lock().transaction(|tx| {
            let project = context.project(project)?;
            context.goal_exists(tx, &project, goal)?;
            live_master(tx, plan_node(tx, &project, goal)?.as_ref())
        })
    }

    /// `board.remote_control`: turns it on or off in the goal's running master, by typing Claude
    /// Code's own command. Off has no command: its panel is opened for the user to choose it.
    pub(crate) fn remote_control(&self, project: &str, goal: &str, on: bool) -> Result<Value> {
        let Some(run) = self.master_of(project, goal)? else {
            return Err(Error::refused("no master runs: R starts one"));
        };
        if let Some(why) = cannot(&run) {
            return Err(Error::refused(why));
        }
        let dir = Path::new(&run.dir);
        if self.at_dialog(dir) {
            return Err(Error::refused(
                "the master waits at a dialog: answer it in its terminal (o) first",
            ));
        }
        let before = all(&self.remote_control)
            .get(&run.id)
            .cloned()
            .unwrap_or_default();
        let on_now = run.remote.as_deref() == Some(ON);
        let connecting = run.remote.is_some() && !on_now && !before.apart;
        let mut panel = false;
        if on {
            // Typed again while it is on, the command opens a panel in front of the master.
            if on_now || connecting {
                return Ok(json!({"on": true, "panel": false}));
            }
            let name = self.remote_name(&run)?.unwrap_or_else(|| goal.to_owned());
            self.type_in(dir, &format!("{COMMAND} {name}"))
                .map_err(|error| {
                    Error::refused(format!("the agent's host did not answer: {error}"))
                })?;
            all(&self.remote_control).insert(
                run.id,
                Seen {
                    typed: Some((self.clock)()),
                    ..Seen::default()
                },
            );
        } else if connecting {
            return Err(Error::refused(
                "Remote Control is still being turned on: its terminal (o) says how far it is",
            ));
        } else if on_now {
            self.type_in(dir, COMMAND).map_err(|error| {
                Error::refused(format!("the agent's host did not answer: {error}"))
            })?;
            all(&self.remote_control).entry(run.id).or_default().leaving = true;
            panel = true;
        } else {
            all(&self.remote_control).remove(&run.id);
        }
        let now = (self.clock)();
        self.lock().transaction(|tx| {
            if !panel {
                tx.set_run_remote(run.id, on.then_some(ASKED))?;
            }
            let action = if on {
                "remote control on"
            } else {
                "remote control off"
            };
            tx.log(
                now,
                events::USER_ACTION,
                None,
                Some(run.node),
                &json!({"goal": goal, "action": action}),
            )?;
            Ok::<_, Error>(())
        })?;
        Ok(json!({"on": on, "panel": panel, "dir": run.dir}))
    }

    /// What the goal's screen shows of it; null with no master running.
    pub(crate) fn remote_json(&self, project: &str, goal: &str) -> Result<Value> {
        let Some(run) = self.master_of(project, goal)? else {
            return Ok(Value::Null);
        };
        self.read_remote(&run)?;
        let remote = self.lock().read().run(run.id)?.and_then(|run| run.remote);
        let seen = all(&self.remote_control)
            .get(&run.id)
            .cloned()
            .unwrap_or_default();
        Ok(json!({
            "state": remote.as_deref().unwrap_or("off"),
            "link": seen.link, "why": seen.why, "leaving": seen.leaving, "cannot": cannot(&run),
        }))
    }

    /// Reads what its agent's screen says of the command typed, until it said something.
    fn read_remote(&self, run: &RunRow) -> Result<()> {
        let before = all(&self.remote_control)
            .get(&run.id)
            .cloned()
            .unwrap_or_default();
        let now = (self.clock)();
        let answered = before
            .typed
            .is_some_and(|at| now.saturating_sub(at) >= ANSWER_MS);
        if !(answered || before.leaving) {
            return Ok(());
        }
        let Some(rows) = self
            .peek
            .as_ref()
            .and_then(|peek| peek(Path::new(&run.dir), ROWS, None))
        else {
            return Ok(());
        };
        let mut after = before.clone();
        let remote = match said(&rows) {
            Said::Link(link) => {
                after = Seen {
                    link: Some(link),
                    leaving: before.leaving,
                    ..Seen::default()
                };
                Some(ON)
            }
            Said::Off => {
                after = Seen::default();
                None
            }
            Said::Why(why) if answered => {
                after = Seen {
                    why: Some(why),
                    ..Seen::default()
                };
                None
            }
            Said::Asks => {
                after.why = Some(
                    "Claude Code asks first whether to turn it on: answer in its terminal (o)"
                        .to_owned(),
                );
                run.remote.as_deref().map(|_| ASKED)
            }
            // Its panel was closed with nothing chosen.
            Said::Why(_) => {
                after.leaving = false;
                run.remote.as_deref()
            }
            Said::Nothing => return Ok(()),
        };
        all(&self.remote_control).insert(run.id, after);
        if remote != run.remote.as_deref() {
            self.lock()
                .transaction(|tx| tx.set_run_remote(run.id, remote))?;
        }
        Ok(())
    }

    /// On a beat: a master that was started with it and has not connected is asked why, once,
    /// since Claude Code's flag says nothing when it cannot.
    pub(crate) fn watch_remote_control(&self) -> Result<()> {
        let now = (self.clock)();
        let runs = self.lock().read().live_runs()?;
        all(&self.remote_control).retain(|id, _| runs.iter().any(|run| run.id == *id));
        for run in runs.iter().filter(|run| run.role == MASTER) {
            let seen = all(&self.remote_control)
                .get(&run.id)
                .cloned()
                .unwrap_or_default();
            let late = now.saturating_sub(run.started_ms) >= CONNECT_MS;
            if run.remote.as_deref() == Some(ASKED)
                && seen.apart
                && seen.typed.is_none()
                && late
                && let Some(name) = self.remote_name(run)?
                && !self.at_dialog(Path::new(&run.dir))
                && self
                    .type_in(Path::new(&run.dir), &format!("{COMMAND} {name}"))
                    .is_ok()
            {
                all(&self.remote_control).insert(
                    run.id,
                    Seen {
                        typed: Some(now),
                        ..Seen::default()
                    },
                );
            }
            self.read_remote(run)?;
        }
        Ok(())
    }
}

/// Why a master of this agent has no Remote Control, or None if it may have.
fn cannot(run: &RunRow) -> Option<String> {
    let program =
        board_host::read_json::<board_host::Run>(&Path::new(&run.dir).join(board_host::RUN))
            .map(|run| run.program);
    if run.agent == "codex" {
        return Some("Codex has no Remote Control: it is a feature of Claude Code".to_owned());
    }
    (!program.is_some_and(|program| is_claude(&program))).then(|| {
        format!(
            "{} has no Remote Control: it is a feature of Claude Code",
            run.agent
        )
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    use board_core::ProjectId;
    use board_core::node::{Actor, NodeAction, NodeKind};
    use board_store::{NewRun, RunState, Store};

    use super::*;
    use crate::Timing;

    const URL: &str = "https://claude.ai/code/session_01MadeUp";

    /// An engine with the goal `auth` and its master, whose host takes what is typed and whose
    /// screen the test sets.
    struct Master {
        engine: Engine,
        run: i64,
        typed: Arc<AtomicUsize>,
        screen: Arc<Mutex<String>>,
        clock: Arc<AtomicU64>,
        dir: PathBuf,
    }

    impl Drop for Master {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn master(agent: &str, program: &str) -> Master {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        // Short: a socket's path may not pass about 100 bytes.
        let dir = PathBuf::from(format!(
            "/tmp/vyne-rc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let host = json!({"program": program, "args": ["plan"], "cwd": "/p"});
        std::fs::write(dir.join(board_host::RUN), host.to_string()).unwrap();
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
        let screen = Arc::new(Mutex::new("❯ ".to_owned()));
        let shown = screen.clone();
        let clock = Arc::new(AtomicU64::new(1_000));
        let at = clock.clone();
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(move || at.load(Ordering::SeqCst)),
            Timing::default(),
        )
        .with_peek(Arc::new(move |_, _, _| Some(shown.lock().unwrap().clone())));
        engine
            .call(
                "board.set_deliverable",
                json!({"project": "/p", "deliverable": {"title": "Auth", "slug": "auth"}}),
            )
            .unwrap();
        let path = dir.to_str().unwrap().to_owned();
        let run = engine
            .lock()
            .transaction(|tx| {
                let mut plan = tx.new_card(&ProjectId("/p".into()), "Plan", "", 1)?;
                plan.deliverable = Some("auth".to_owned());
                plan.kind = NodeKind::Plan;
                plan.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                tx.save_card(&plan)?;
                let run = tx.new_run(&NewRun {
                    node: plan.id,
                    role: MASTER.to_owned(),
                    agent: agent.to_owned(),
                    model: None,
                    dir: path,
                    worktree: "/p".to_owned(),
                    started_ms: 1_000,
                    host: None,
                })?;
                tx.set_run_state(run, RunState::Running, 1_000, None)?;
                Ok::<_, Error>(run)
            })
            .unwrap();
        Master {
            engine,
            run,
            typed,
            screen,
            clock,
            dir,
        }
    }

    impl Master {
        fn turn(&self, on: bool) -> std::result::Result<Value, String> {
            self.engine.call(
                "board.remote_control",
                json!({"project": "/p", "goal": "auth", "on": on}),
            )
        }

        fn remote(&self) -> Value {
            self.engine.remote_json("/p", "auth").unwrap()
        }

        fn row(&self) -> Option<String> {
            self.engine
                .lock()
                .read()
                .run(self.run)
                .unwrap()
                .unwrap()
                .remote
        }

        /// What `vyne hook` hands on, `ms` after the master's start.
        fn hook(&self, event: &str, bridge: &str, ms: u64) {
            self.clock.store(1_000 + ms, Ordering::SeqCst);
            self.engine
                .call(
                    "board.hook",
                    json!({"event": event, "payload": {"session_id": "s1", "cwd": "/p",
                           "vyne_run": self.run.to_string(), "vyne_bridge": bridge}}),
                )
                .unwrap();
        }

        fn typed(&self) -> usize {
            self.typed.load(Ordering::SeqCst)
        }

        fn show(&self, rows: &str) {
            *self.screen.lock().unwrap() = rows.to_owned();
        }
    }

    #[test]
    fn the_command_line_has_it_only_when_asked() {
        let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let plain = words(&["plan", "--mcp-config", "{}"]);
        let with = with_remote("/bin/claude", plain.clone(), Some("auth"));
        assert_eq!(
            with,
            ["--remote-control", "auth", "plan", "--mcp-config", "{}"]
        );
        assert_eq!(asked(&with), Some(ASKED));
        assert_eq!(asked(&plain), None);
        // Started again: named once, or not at all.
        assert_eq!(with_remote("claude", with.clone(), Some("auth")), with);
        assert_eq!(with_remote("claude", with, None), plain);
        let bare = words(&["--remote-control", "--resume", "s1"]);
        assert_eq!(with_remote("claude", bare, None), ["--resume", "s1"]);
        assert_eq!(with_remote("codex", plain.clone(), Some("auth")), plain);
    }

    #[test]
    fn what_claude_code_says_of_the_command_is_read_from_its_screen() {
        let link = format!(
            "❯ /remote-control auth\n  ⎿  /remote-control is active · Continue here, on your phone, or at\n     {URL}\n\n❯ "
        );
        assert_eq!(said(&link), Said::Link(URL.to_owned()));
        assert_eq!(
            said(
                "❯ /remote-control auth\n  ⎿  Remote Control is disabled by your\n     organization's policy.\n\n❯ "
            ),
            Said::Why("Remote Control is disabled by your organization's policy.".to_owned())
        );
        assert_eq!(
            said(&format!(
                "{link}\n❯ /remote-control\n  ⎿  Remote Control disconnected.\n"
            )),
            Said::Off
        );
        assert_eq!(
            said("❯ /remote-control auth\n  ⎿  Remote Control connecting…\n"),
            Said::Nothing
        );
        assert_eq!(
            said(" Enable Remote Control?\n ❯ 1. Yes\n Esc to cancel"),
            Said::Asks
        );
        // Cut by the screen's edge, it goes on in the next row.
        let cut = "❯ /remote-control auth\n  ⎿  /remote-control is active at https://claude.ai/code/session_01Ma\ndeUp\n\n❯ ";
        assert_eq!(said(cut), Said::Link(URL.to_owned()));
        // A link in the work is not the session's.
        assert_eq!(said(&format!("● See {URL}\n❯ ")), Said::Nothing);
        assert_eq!(link_of("session_1/../../evil"), None);
        assert_eq!(link_of("other"), None);
    }

    /// The link shows on the goal's screen, and is nowhere an agent or a log reads.
    #[test]
    fn the_link_is_for_the_goal_screen_alone() {
        let it = master("claude-code", "claude");
        assert_eq!(it.remote()["state"], "off");
        assert_eq!(it.turn(true).unwrap()["on"], true);
        assert_eq!(it.typed(), 2, "the command, then Enter");
        assert_eq!(it.remote()["state"], "asked");
        // Pressed again while it connects, nothing is typed: that would open its panel.
        it.turn(true).unwrap();
        assert!(
            it.turn(false)
                .unwrap_err()
                .contains("still being turned on")
        );
        assert_eq!(it.typed(), 2);

        it.hook("PreToolUse", "session_01MadeUp", 5_000);
        let remote = it.remote();
        assert_eq!(
            (remote["state"].as_str(), remote["link"].as_str()),
            (Some("on"), Some(URL))
        );
        it.turn(true).unwrap();
        assert_eq!(it.typed(), 2, "on already");

        let start = json!({"agent": "claude-code", "cwd": "/p", "project": "/p", "run": it.run});
        let session = it.engine.call("sync_start", start).unwrap();
        for (method, params) in [
            ("swarm_state", json!({"session_id": session["session_id"]})),
            ("get_context", json!({"session_id": session["session_id"]})),
            ("board.goals", json!({})),
            ("board.goal", json!({"project": "/p", "goal": "auth"})),
        ] {
            let read = it.engine.call(method, params).unwrap();
            assert!(
                !format!("{read:?}").contains("MadeUp"),
                "{method}: {read:?}"
            );
        }
        {
            let store = it.engine.lock();
            let events = store.read().events(0, 1_000).unwrap();
            assert!(!format!("{events:?}").contains("MadeUp"), "{events:?}");
            let run = store.read().run(it.run).unwrap().unwrap();
            assert_eq!(run.remote.as_deref(), Some(ON));
            assert!(!format!("{run:?}").contains("MadeUp"), "{run:?}");
        }

        // Its end does not turn it off for the master that goes on with it; its going does.
        it.hook("SessionEnd", "", 6_000);
        assert_eq!(it.row().as_deref(), Some(ON));
        it.hook("PreToolUse", "", 7_000);
        assert_eq!((it.row(), it.remote()["link"].is_null()), (None, true));
    }

    #[test]
    fn turning_it_off_opens_the_panel_that_does() {
        let it = master("claude-code", "claude");
        it.hook("PreToolUse", "session_01MadeUp", 10);
        let off = it.turn(false).unwrap();
        assert_eq!(off["panel"], true);
        assert_eq!(it.typed(), 2);
        assert_eq!(it.remote()["leaving"], true);
        assert_eq!(it.row().as_deref(), Some(ON), "until it says so");
        it.show("❯ /remote-control\n  ⎿  Remote Control disconnected.\n\n❯ ");
        let remote = it.remote();
        assert_eq!(
            (remote["state"].as_str(), remote["leaving"].as_bool()),
            (Some("off"), Some(false))
        );
    }

    #[test]
    fn why_it_cannot_be_turned_on_is_claude_codes_reason() {
        let it = master("claude-code", "claude");
        it.show("❯ /remote-control auth\n  ⎿  An old reason.\n\n❯ ");
        it.turn(true).unwrap();
        assert!(it.remote()["why"].is_null(), "what an earlier one said");
        it.show("❯ /remote-control auth\n  ⎿  Remote Control needs a claude.ai login.\n\n❯ ");
        it.clock.store(3_000, Ordering::SeqCst);
        let remote = it.remote();
        assert_eq!(remote["why"], "Remote Control needs a claude.ai login.");
        assert_eq!(remote["state"], "off");
    }

    /// Enter at a dialog would answer it.
    #[test]
    fn it_is_not_typed_at_a_dialog_nor_to_codex() {
        let it = master("claude-code", "claude");
        it.show(" ❯ 1. Yes\n   2. No\n Enter to confirm · Esc to cancel");
        assert!(it.turn(true).unwrap_err().contains("at a dialog"));
        assert_eq!((it.typed(), it.row()), (0, None));

        let codex = master("codex", "codex");
        assert!(
            codex
                .turn(true)
                .unwrap_err()
                .contains("Codex has no Remote Control")
        );
        assert!(codex.remote()["cannot"].as_str().unwrap().contains("Codex"));
        assert_eq!(codex.typed(), 0);
    }

    /// The flag says nothing when it cannot connect: the command is typed once to learn why.
    #[test]
    fn a_master_started_with_it_that_does_not_connect_is_asked_why() {
        let it = master("claude-code", "claude");
        it.engine
            .lock()
            .transaction(|tx| tx.set_run_remote(it.run, Some(ASKED)))
            .unwrap();
        it.hook("SessionStart", "", 100);
        it.clock.store(60_000, Ordering::SeqCst);
        it.engine.watch_remote_control().unwrap();
        assert_eq!(it.typed(), 0, "it may have connected since");
        it.hook("PreToolUse", "", 30_000);
        it.engine.watch_remote_control().unwrap();
        it.engine.watch_remote_control().unwrap();
        assert_eq!(it.typed(), 2, "once");
    }
}
