//! Agent runs (M51): the rows the engine writes before it starts a host, and what it learns
//! of each host afterwards.

use board_core::CardId;
use rusqlite::{OptionalExtension, Row, params};

use crate::{Reader, Result, Tx, stored};

/// Where a run is. Only `Starting` and `Running` are live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    /// The row and `run.json` are written; the host may not be up yet.
    Starting,
    Running,
    /// The agent ended and its exit is recorded.
    Exited,
    /// Neither host nor agent is left (a reboot, or the host was killed).
    Lost,
    /// Stopped on purpose, or its orphaned agent was killed.
    Killed,
    /// The host never started.
    Failed,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Lost => "lost",
            Self::Killed => "killed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Self {
        match text {
            "starting" => Self::Starting,
            "running" => Self::Running,
            "exited" => Self::Exited,
            "lost" => Self::Lost,
            "killed" => Self::Killed,
            _ => Self::Failed,
        }
    }

    pub fn is_live(self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }
}

/// What the engine knows when it starts a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRun {
    pub node: CardId,
    /// `master`, `worker` or `fixer`.
    pub role: String,
    pub agent: String,
    pub model: Option<String>,
    pub dir: String,
    pub worktree: String,
    pub started_ms: u64,
    /// `None`: this machine; else the host it runs on (M57).
    pub host: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    pub id: i64,
    pub node: CardId,
    pub role: String,
    pub cursor: Option<i64>,
    pub agent: String,
    pub model: Option<String>,
    /// `None`: this machine.
    pub host: Option<String>,
    pub dir: String,
    pub worktree: String,
    pub state: RunState,
    pub host_pid: Option<u32>,
    pub agent_pid: Option<u32>,
    pub agent_started: Option<String>,
    pub resume: Option<String>,
    pub exit_code: Option<i32>,
    pub exit_signal: Option<i32>,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    /// The agent's session, once its `vyne mcp` said `VYNE_BOARD_RUN`.
    pub session: Option<i64>,
    /// What it last said of itself (`report_status`), and when.
    pub report: Option<String>,
    pub report_ms: Option<u64>,
    /// Its tool's last hook event, and when.
    pub hook: Option<String>,
    pub hook_ms: Option<u64>,
    /// When it last printed anything, as its host said.
    pub output_ms: Option<u64>,
    /// When it was paused, while it is.
    pub paused_ms: Option<u64>,
    /// The file its agent writes its conversation to, as its hook said (with `resume`, the
    /// agent's own session id). Checked when it is read, not here.
    pub transcript: Option<String>,
    /// Claude Code's Remote Control, on a master: `asked` (started with it, or its command
    /// typed) or `on` (seen connected); None for off.
    pub remote: Option<String>,
}

const RUN: &str = "SELECT id, node, role, cursor, agent, model, host, dir, worktree, state, \
    host_pid, agent_pid, agent_started, resume, exit_code, exit_signal, started_ms, ended_ms, \
    session, report, report_ms, hook, hook_ms, output_ms, paused_ms, transcript, remote FROM agent_runs";

fn run_row(row: &Row<'_>) -> rusqlite::Result<RunRow> {
    let pid = |at| -> rusqlite::Result<Option<u32>> {
        Ok(row
            .get::<_, Option<i64>>(at)?
            .and_then(|pid| u32::try_from(pid).ok()))
    };
    let ms = |at| -> rusqlite::Result<Option<u64>> {
        Ok(row
            .get::<_, Option<i64>>(at)?
            .map(|ms| u64::try_from(ms).unwrap_or(0)))
    };
    Ok(RunRow {
        id: row.get(0)?,
        node: CardId(row.get(1)?),
        role: row.get(2)?,
        cursor: row.get(3)?,
        agent: row.get(4)?,
        model: row.get(5)?,
        host: row.get(6)?,
        dir: row.get(7)?,
        worktree: row.get(8)?,
        state: RunState::parse(&row.get::<_, String>(9)?),
        host_pid: pid(10)?,
        agent_pid: pid(11)?,
        agent_started: row.get(12)?,
        resume: row.get(13)?,
        exit_code: row.get(14)?,
        exit_signal: row.get(15)?,
        started_ms: u64::try_from(row.get::<_, i64>(16)?).unwrap_or(0),
        ended_ms: ms(17)?,
        session: row.get(18)?,
        report: row.get(19)?,
        report_ms: ms(20)?,
        hook: row.get(21)?,
        hook_ms: ms(22)?,
        output_ms: ms(23)?,
        paused_ms: ms(24)?,
        transcript: row.get(25)?,
        remote: row.get(26)?,
    })
}

impl Reader<'_> {
    pub fn run(&self, id: i64) -> Result<Option<RunRow>> {
        let sql = format!("{RUN} WHERE id = ?1");
        Ok(self.0.query_row(&sql, [id], run_row).optional()?)
    }

    /// Every run, the latest first.
    pub fn runs(&self) -> Result<Vec<RunRow>> {
        let sql = format!("{RUN} ORDER BY id DESC");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([], run_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The runs that are starting or running.
    pub fn live_runs(&self) -> Result<Vec<RunRow>> {
        let sql = format!("{RUN} WHERE state IN ('starting', 'running') ORDER BY id");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([], run_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The live run a session is bound to.
    pub fn run_of_session(&self, session: i64) -> Result<Option<RunRow>> {
        let sql = format!("{RUN} WHERE session = ?1 AND state IN ('starting', 'running')");
        Ok(self.0.query_row(&sql, [session], run_row).optional()?)
    }

    /// Whether a node has a run that is starting or running.
    pub fn has_live_run(&self, node: CardId) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS (SELECT 1 FROM agent_runs WHERE node = ?1 \
             AND state IN ('starting', 'running'))",
            [node.0],
            |row| row.get(0),
        )?)
    }
}

impl Tx<'_> {
    /// Adds a run, `starting`. The engine writes `run.json` and starts the host only after.
    pub fn new_run(&self, run: &NewRun) -> Result<i64> {
        self.0.execute(
            "INSERT INTO agent_runs (node, role, agent, model, dir, worktree, state, started_ms, \
             host) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'starting', ?7, ?8)",
            params![
                run.node.0,
                run.role,
                run.agent,
                run.model,
                run.dir,
                run.worktree,
                stored(run.started_ms),
                run.host
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Sets the directory, which holds the run's id and so is known only after `new_run`.
    /// Where a run's agent works: on another machine, known once it is started there.
    pub fn set_run_worktree(&self, id: i64, worktree: &str) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET worktree = ?2 WHERE id = ?1",
            params![id, worktree],
        )?;
        Ok(())
    }

    pub fn set_run_dir(&self, id: i64, dir: &str) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET dir = ?2 WHERE id = ?1",
            params![id, dir],
        )?;
        Ok(())
    }

    /// What the host wrote: its pid, and the agent's with its start time.
    pub fn set_run_pids(
        &self,
        id: i64,
        host_pid: Option<u32>,
        agent_pid: Option<u32>,
        agent_started: Option<&str>,
    ) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET host_pid = ?2, agent_pid = ?3, agent_started = ?4 WHERE id = ?1",
            params![id, host_pid, agent_pid, agent_started],
        )?;
        Ok(())
    }

    /// Binds a live run to `session`: its agent's newest session, as a relay that reconnects
    /// starts another. Returns whether it did.
    pub fn bind_run(&self, id: i64, session: i64) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE agent_runs SET session = ?2 WHERE id = ?1 \
             AND state IN ('starting', 'running')",
            params![id, session],
        )?;
        Ok(changed > 0)
    }

    /// What the agent said of itself.
    pub fn set_run_report(&self, id: i64, report: &str, now: u64) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET report = ?2, report_ms = ?3 WHERE id = ?1",
            params![id, report, stored(now)],
        )?;
        Ok(())
    }

    /// Its tool's last hook event.
    pub fn set_run_hook(&self, id: i64, hook: &str, now: u64) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET hook = ?2, hook_ms = ?3 WHERE id = ?1",
            params![id, hook, stored(now)],
        )?;
        Ok(())
    }

    /// Its agent's own session, which the engine chose at its start or a hook told, and the
    /// file it writes it to, if a hook told it; the latest wins.
    pub fn set_run_transcript(&self, id: i64, session: &str, path: Option<&str>) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET resume = ?2, transcript = ?3 \
             WHERE id = ?1 AND (resume IS NOT ?2 OR transcript IS NOT ?3)",
            params![id, session, path],
        )?;
        Ok(())
    }

    /// Its Remote Control: `asked`, `on`, or off.
    pub fn set_run_remote(&self, id: i64, remote: Option<&str>) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET remote = ?2 WHERE id = ?1",
            params![id, remote],
        )?;
        Ok(())
    }

    /// The last event the run (a master) has read.
    pub fn set_run_cursor(&self, id: i64, cursor: i64) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET cursor = MAX(COALESCE(cursor, 0), ?2) WHERE id = ?1",
            params![id, cursor],
        )?;
        Ok(())
    }

    /// Paused since `at`, or not paused.
    pub fn set_run_paused(&self, id: i64, at: Option<u64>) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET paused_ms = ?2 WHERE id = ?1",
            params![id, at.map(stored)],
        )?;
        Ok(())
    }

    /// When the agent last printed, as its host said.
    pub fn set_run_output(&self, id: i64, at_ms: u64) -> Result<()> {
        self.0.execute(
            "UPDATE agent_runs SET output_ms = ?2 WHERE id = ?1",
            params![id, stored(at_ms)],
        )?;
        Ok(())
    }

    /// Moves a live run to `state`. An end (any state not live) records when, and the exit if
    /// any. Returns whether it changed: a run that already ended stays as it is, so two
    /// reconcilers at once record an end only once.
    pub fn set_run_state(
        &self,
        id: i64,
        state: RunState,
        now: u64,
        exit: Option<(Option<i32>, Option<i32>)>,
    ) -> Result<bool> {
        let ended = (!state.is_live()).then(|| stored(now));
        let (code, signal) = exit.unwrap_or_default();
        let changed = self.0.execute(
            "UPDATE agent_runs SET state = ?2, ended_ms = COALESCE(ended_ms, ?3), \
             exit_code = COALESCE(?4, exit_code), exit_signal = COALESCE(?5, exit_signal) \
             WHERE id = ?1 AND state IN ('starting', 'running') AND state != ?2",
            params![id, state.as_str(), ended, code, signal],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;

    use super::*;

    #[test]
    fn a_run_is_live_until_it_ends_and_records_its_exit() {
        let mut store = Store::in_memory().unwrap();
        let run = store
            .transaction(|tx| {
                tx.0.execute(
                    "INSERT INTO cards (project, status, title, detail, attempt, \
                     created_ms, updated_ms) VALUES ('/p', 'queued', 'T', 'd', 0, 1, 1)",
                    [],
                )?;
                let id = tx.new_run(&NewRun {
                    node: CardId(1),
                    role: "worker".to_owned(),
                    agent: "fake".to_owned(),
                    model: None,
                    dir: String::new(),
                    worktree: "/w".to_owned(),
                    started_ms: 5,
                    host: None,
                })?;
                tx.set_run_dir(id, "/runs/1")?;
                tx.set_run_pids(id, Some(10), Some(11), Some("then"))?;
                assert!(tx.set_run_state(id, RunState::Running, 6, None)?);
                Ok::<_, crate::Error>(id)
            })
            .unwrap();
        let read = store.read();
        assert!(read.has_live_run(CardId(1)).unwrap());
        let row = read.run(run).unwrap().unwrap();
        assert_eq!((row.dir.as_str(), row.agent_pid), ("/runs/1", Some(11)));
        assert_eq!(row.ended_ms, None);
        store
            .transaction(|tx| tx.set_run_state(run, RunState::Exited, 9, Some((Some(3), None))))
            .unwrap();
        let again = store
            .transaction(|tx| tx.set_run_state(run, RunState::Lost, 10, None))
            .unwrap();
        assert!(!again, "an ended run is not ended twice");
        let read = store.read();
        assert!(!read.has_live_run(CardId(1)).unwrap());
        assert!(read.live_runs().unwrap().is_empty());
        let row = read.run(run).unwrap().unwrap();
        assert_eq!(
            (row.state, row.exit_code, row.ended_ms),
            (RunState::Exited, Some(3), Some(9))
        );
    }
}
