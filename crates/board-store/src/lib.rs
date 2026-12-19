//! The board's store: SQLite with FTS5, migrations and the event log. The store is the
//! source of truth, and every state change goes into the log in the transaction that
//! makes it.
//!
//! Reading is through [`Reader`], from the store or from inside a transaction. Writing
//! is only inside [`Store::transaction`], through [`Tx`]; of the board's crates only
//! `board-sync` opens one. Time is always given, never read.
//!
//! Schema changes need a new entry at the end of [`MIGRATIONS`]. Never edit an applied one.

use std::path::Path;

use board_core::node::{NodeKind, NodeStatus};
use board_core::{
    Attachment, AttachmentId, AttachmentKind, Card, CardId, Claim, Knowledge, KnowledgeId,
    KnowledgeKind, KnowledgeStatus, Origin, ProjectId, Question, QuestionId, Session, SessionId,
    Status, Step, StepId, StepKind, StepStatus,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde_json::Value;

mod goals;
mod runs;
pub use goals::{ContextRow, MessageRow, NewMessage};
pub use runs::{NewRun, RunRow, RunState};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the store failed: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the store holds something it should not: {0}")]
    Corrupt(String),
    #[error("the store was made by a newer Vyne (schema {found}, this one knows {known})")]
    Newer { found: usize, known: usize },
}

pub type Result<T> = std::result::Result<T, Error>;

/// Each migration runs once, in order, in its own transaction. `PRAGMA user_version` says
/// how many have.
pub const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE sessions (
    id INTEGER PRIMARY KEY,
    agent TEXT NOT NULL,
    origin TEXT NOT NULL,
    model TEXT,
    cwd TEXT NOT NULL,
    project TEXT,
    started_ms INTEGER NOT NULL,
    heartbeat_ms INTEGER NOT NULL,
    ended_ms INTEGER
);
CREATE TABLE cards (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    stage TEXT NOT NULL,
    status TEXT NOT NULL,
    title TEXT NOT NULL,
    detail TEXT NOT NULL,
    assignee TEXT,
    claim_session INTEGER REFERENCES sessions(id),
    claim_until INTEGER,
    files TEXT NOT NULL DEFAULT '[]',
    attempt INTEGER NOT NULL DEFAULT 0,
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL
);
CREATE INDEX cards_by_project ON cards(project, stage, status);
CREATE TABLE steps (
    id INTEGER PRIMARY KEY,
    card INTEGER NOT NULL REFERENCES cards(id),
    session INTEGER NOT NULL REFERENCES sessions(id),
    title TEXT NOT NULL,
    detail TEXT NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    screenshot TEXT,
    at_ms INTEGER NOT NULL
);
CREATE INDEX steps_by_card ON steps(card, id);
CREATE TABLE questions (
    id INTEGER PRIMARY KEY,
    card INTEGER NOT NULL REFERENCES cards(id),
    session INTEGER NOT NULL REFERENCES sessions(id),
    text TEXT NOT NULL,
    answer TEXT,
    asked_ms INTEGER NOT NULL,
    answered_ms INTEGER
);
CREATE TABLE knowledge (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    card INTEGER REFERENCES cards(id),
    files TEXT NOT NULL DEFAULT '[]',
    at_ms INTEGER NOT NULL
);
CREATE VIRTUAL TABLE knowledge_fts USING fts5(
    title, body, content='knowledge', content_rowid='id'
);
CREATE TRIGGER knowledge_in AFTER INSERT ON knowledge BEGIN
    INSERT INTO knowledge_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
END;
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    at_ms INTEGER NOT NULL,
    kind TEXT NOT NULL,
    session INTEGER,
    card INTEGER,
    data TEXT NOT NULL
);
",
    "
ALTER TABLE knowledge ADD COLUMN status TEXT NOT NULL DEFAULT 'active';
CREATE TABLE knowledge_files (
    knowledge INTEGER NOT NULL REFERENCES knowledge(id),
    file TEXT NOT NULL,
    PRIMARY KEY (knowledge, file)
);
CREATE INDEX knowledge_by_file ON knowledge_files(file);
INSERT INTO knowledge_files (knowledge, file)
    SELECT DISTINCT k.id, j.value FROM knowledge k, json_each(k.files) j;
",
    "
CREATE TABLE import_candidates (
    project TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    state TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    data TEXT NOT NULL,
    manual INTEGER NOT NULL DEFAULT 0,
    card INTEGER REFERENCES cards(id),
    knowledge INTEGER REFERENCES knowledge(id),
    seen_ms INTEGER NOT NULL,
    PRIMARY KEY (project, fingerprint)
);
",
    "
CREATE TABLE plans (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    status TEXT NOT NULL,
    data TEXT NOT NULL,
    cards TEXT NOT NULL DEFAULT '[]',
    created_ms INTEGER NOT NULL,
    decided_ms INTEGER
);
CREATE TABLE assignments (
    card INTEGER PRIMARY KEY REFERENCES cards(id),
    data TEXT NOT NULL,
    at_ms INTEGER NOT NULL
);
CREATE TABLE rules (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    author TEXT NOT NULL,
    status TEXT NOT NULL,
    data TEXT NOT NULL,
    at_ms INTEGER NOT NULL
);
CREATE TABLE orchestrator_calls (
    id INTEGER PRIMARY KEY,
    at_ms INTEGER NOT NULL,
    project TEXT,
    purpose TEXT NOT NULL,
    backend TEXT NOT NULL,
    agent TEXT,
    model TEXT,
    ok INTEGER NOT NULL,
    cost_micros INTEGER NOT NULL,
    input_chars INTEGER NOT NULL,
    output_chars INTEGER NOT NULL,
    note TEXT NOT NULL DEFAULT ''
);
",
    "ALTER TABLE cards ADD COLUMN deliverable TEXT;",
    // Rules have an order (M43), and deliverables are kept (M39). A rule's `project` is `*`
    // for the user's global rules.
    "
ALTER TABLE rules ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE rules SET position = id;
CREATE TABLE deliverables (
    project TEXT NOT NULL,
    slug TEXT NOT NULL,
    data TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL,
    PRIMARY KEY (project, slug)
);
",
    // The Vyne terminal tab an agent session runs in (M46).
    "ALTER TABLE sessions ADD COLUMN tab TEXT;",
    // Cards have an order within their stage, which the user sets by moving them.
    "
ALTER TABLE cards ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE cards SET position = id;
",
    // What the user attaches to a card or a draft: kept with its project, so that no other
    // project's agents are given it.
    "
CREATE TABLE attachments (
    id INTEGER PRIMARY KEY,
    card INTEGER NOT NULL REFERENCES cards(id),
    project TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    at_ms INTEGER NOT NULL
);
CREATE INDEX attachments_card ON attachments(card);
",
    // The cards a card needs completed before an agent may take it.
    "
CREATE TABLE card_needs (
    card INTEGER NOT NULL REFERENCES cards(id),
    needs INTEGER NOT NULL REFERENCES cards(id),
    PRIMARY KEY (card, needs)
);
CREATE INDEX card_needs_needs ON card_needs(needs);
",
    // The machine a card's agent runs on, over its deliverable's and the setting's.
    "ALTER TABLE cards ADD COLUMN host TEXT;",
    // Agent runs (M51): one start of one agent on one node, under a host that outlives Vyne.
    // `agent_started` is the agent's start time as `ps` gives it, so a pid used again is not
    // taken for the agent.
    "
CREATE TABLE agent_runs (
    id INTEGER PRIMARY KEY,
    node INTEGER NOT NULL REFERENCES cards(id),
    role TEXT NOT NULL,
    cursor INTEGER,
    agent TEXT NOT NULL,
    model TEXT,
    host TEXT,
    dir TEXT NOT NULL,
    worktree TEXT NOT NULL,
    state TEXT NOT NULL,
    host_pid INTEGER,
    agent_pid INTEGER,
    agent_started TEXT,
    session INTEGER REFERENCES sessions(id),
    resume TEXT,
    exit_code INTEGER,
    exit_signal INTEGER,
    started_ms INTEGER NOT NULL,
    ended_ms INTEGER
);
CREATE INDEX agent_runs_live ON agent_runs(state);
CREATE INDEX agent_runs_node ON agent_runs(node);
",
    // The goal graph (M52). A card's node status beside its old one, mapped from it; what a
    // node is, its review note and handoff; a goal's context and when it was completed; what
    // a run last said of itself; and the messages between the user, the master and workers.
    // A goal is a deliverable, named by its project and slug.
    "
ALTER TABLE cards ADD COLUMN node_status TEXT NOT NULL DEFAULT 'open';
UPDATE cards SET node_status = CASE status
    WHEN 'claimed' THEN 'running'
    WHEN 'needs_you' THEN 'blocked'
    WHEN 'completed' THEN 'done'
    WHEN 'failed' THEN 'failed'
    ELSE 'open' END;
ALTER TABLE cards ADD COLUMN kind TEXT NOT NULL DEFAULT 'work';
ALTER TABLE cards ADD COLUMN review TEXT;
ALTER TABLE cards ADD COLUMN handoff TEXT;
ALTER TABLE deliverables ADD COLUMN completed_ms INTEGER;
CREATE TABLE task_context (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    task TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    at_ms INTEGER NOT NULL
);
CREATE INDEX task_context_task ON task_context(project, task);
ALTER TABLE agent_runs ADD COLUMN report TEXT;
ALTER TABLE agent_runs ADD COLUMN report_ms INTEGER;
ALTER TABLE agent_runs ADD COLUMN hook TEXT;
ALTER TABLE agent_runs ADD COLUMN hook_ms INTEGER;
ALTER TABLE agent_runs ADD COLUMN output_ms INTEGER;
CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    task TEXT NOT NULL,
    from_run INTEGER REFERENCES agent_runs(id),
    to_run INTEGER REFERENCES agent_runs(id),
    body TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    delivered_ms INTEGER
);
CREATE INDEX messages_task ON messages(project, task);
",
    // The master (M53): when a run was paused, and when the user held a goal's master.
    "
ALTER TABLE agent_runs ADD COLUMN paused_ms INTEGER;
ALTER TABLE deliverables ADD COLUMN held_ms INTEGER;
",
    // Cards have no stage (M58): every goal gets a master. The column and the index that held
    // it go, and so does every card of no goal, at the owner's word (2026-12-17): its events
    // stay in the log, knowledge and import candidates keep their rows without the link, and
    // the rows that only belong to the card go with it.
    "
CREATE TEMP TABLE loose AS SELECT id FROM cards WHERE deliverable IS NULL;
UPDATE messages SET from_run = NULL WHERE from_run IN
    (SELECT id FROM agent_runs WHERE node IN (SELECT id FROM loose));
UPDATE messages SET to_run = NULL WHERE to_run IN
    (SELECT id FROM agent_runs WHERE node IN (SELECT id FROM loose));
DELETE FROM agent_runs WHERE node IN (SELECT id FROM loose);
DELETE FROM card_needs WHERE card IN (SELECT id FROM loose) OR needs IN (SELECT id FROM loose);
DELETE FROM attachments WHERE card IN (SELECT id FROM loose);
DELETE FROM assignments WHERE card IN (SELECT id FROM loose);
DELETE FROM questions WHERE card IN (SELECT id FROM loose);
DELETE FROM steps WHERE card IN (SELECT id FROM loose);
UPDATE knowledge SET card = NULL WHERE card IN (SELECT id FROM loose);
UPDATE import_candidates SET card = NULL WHERE card IN (SELECT id FROM loose);
DELETE FROM cards WHERE id IN (SELECT id FROM loose);
DROP TABLE loose;
DROP INDEX cards_by_project;
ALTER TABLE cards DROP COLUMN stage;
CREATE INDEX cards_by_project ON cards(project, status);
",
    // A node the master removed is `removed`, not `failed` (it was failed with this review
    // note before): it holds nothing up and the goal does not count it.
    "
UPDATE cards SET node_status = 'removed'
    WHERE node_status = 'failed' AND review LIKE 'removed by the master: %';
",
    // The file the run's agent writes its conversation to, as its hook said. Its words are
    // never stored: only where they are.
    "ALTER TABLE agent_runs ADD COLUMN transcript TEXT;",
    // Nodes the user reviews; the master accepts the others. Goals made before the mark were
    // approved knowing every node stopped for the user, so they go on so: their unfinished nodes
    // are marked, and those to come (`review_all:`), unless the user had let the master accept.
    "
ALTER TABLE cards ADD COLUMN user_review INTEGER NOT NULL DEFAULT 0;
UPDATE cards SET user_review = 1
    WHERE deliverable IS NOT NULL AND kind != 'plan'
    AND node_status NOT IN ('done', 'removed')
    AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'who_accepts'
                    AND value IN ('master', 'master_except'));
INSERT OR REPLACE INTO settings (key, value)
    SELECT 'review_all:' || project || ':' || slug, '1' FROM deliverables
    WHERE completed_ms IS NULL
    AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'who_accepts'
                    AND value IN ('master', 'master_except'));
",
    // Whether a master has Claude Code's Remote Control: `asked` or `on` (its link is not kept).
    "ALTER TABLE agent_runs ADD COLUMN remote TEXT;",
];

/// A plan the orchestrator submitted. `data` is the validated `PlanOutput` as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRow {
    pub id: i64,
    pub project: ProjectId,
    /// `proposed`, `approved` or `rejected`.
    pub status: String,
    pub data: String,
    /// The Build cards an approval made.
    pub cards: Vec<CardId>,
    pub created_ms: u64,
    pub decided_ms: Option<u64>,
}

/// A routing rule. `data` is JSON the store does not look inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleRow {
    pub id: i64,
    pub project: ProjectId,
    pub author: String,
    pub status: String,
    pub data: String,
    pub at_ms: u64,
    /// The user's order, within a project and a status.
    pub position: i64,
}

/// A deliverable. `data` is the `board_core::Deliverable` as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliverableRow {
    pub project: ProjectId,
    pub slug: String,
    pub data: String,
    pub created_ms: u64,
    pub updated_ms: u64,
}

/// One call to the orchestrator's backend, with what it cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallRow {
    pub id: i64,
    pub at_ms: u64,
    pub project: Option<String>,
    pub purpose: String,
    pub backend: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub ok: bool,
    pub cost_micros: u64,
    pub input_chars: u64,
    pub output_chars: u64,
    pub note: String,
}

/// The board's store.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens the store in `path`, making it and migrating it as needed.
    pub fn open(path: &Path) -> Result<Self> {
        Self::migrated(Connection::open(path)?)
    }

    /// A store that lives as long as this value does.
    pub fn in_memory() -> Result<Self> {
        Self::migrated(Connection::open_in_memory()?)
    }

    fn migrated(mut conn: Connection) -> Result<Self> {
        // A second process (a tool reading the file) waits instead of failing.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let found: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let found = usize::try_from(found).unwrap_or(0);
        if found > MIGRATIONS.len() {
            return Err(Error::Newer {
                found,
                known: MIGRATIONS.len(),
            });
        }
        for (number, sql) in MIGRATIONS.iter().enumerate().skip(found) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(
                None,
                "user_version",
                i64::try_from(number + 1).unwrap_or(i64::MAX),
            )?;
            tx.commit()?;
        }
        Ok(Self { conn })
    }

    pub fn read(&self) -> Reader<'_> {
        Reader(&self.conn)
    }

    /// Runs `change` and commits what it wrote, or writes nothing if it fails, with
    /// whatever error it fails with.
    pub fn transaction<T, E: From<Error>>(
        &mut self,
        change: impl FnOnce(&Tx<'_>) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let begun = self
            .conn
            .transaction()
            .map_err(|e| E::from(Error::from(e)))?;
        let tx = Tx(begun);
        let value = change(&tx)?;
        tx.0.commit().map_err(|e| E::from(Error::from(e)))?;
        Ok(value)
    }
}

fn corrupt(what: &str, text: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        format!("{what}: {text}").into(),
    )
}

fn files(text: &str) -> rusqlite::Result<Vec<String>> {
    serde_json::from_str(text).map_err(|error| corrupt("files", &error.to_string()))
}

fn number(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn stored(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

const CARD: &str = "SELECT id, project, status, title, detail, assignee, claim_session, \
    claim_until, files, attempt, created_ms, updated_ms, deliverable, \
    (SELECT group_concat(needs) FROM card_needs WHERE card_needs.card = cards.id), host, \
    node_status, kind, review, handoff, user_review FROM cards";

fn card_row(row: &Row<'_>) -> rusqlite::Result<Card> {
    let status: String = row.get(2)?;
    let claim = match (row.get::<_, Option<i64>>(6)?, row.get::<_, Option<i64>>(7)?) {
        (Some(session), Some(until)) => Some(Claim {
            session: SessionId(session),
            until_ms: number(until),
        }),
        _ => None,
    };
    Ok(Card {
        id: CardId(row.get(0)?),
        project: ProjectId(row.get(1)?),
        status: Status::parse(&status).ok_or_else(|| corrupt("status", &status))?,
        title: row.get(3)?,
        detail: row.get(4)?,
        assignee: row.get(5)?,
        claim,
        files: files(&row.get::<_, String>(8)?)?,
        attempt: row.get(9)?,
        created_ms: number(row.get(10)?),
        updated_ms: number(row.get(11)?),
        deliverable: row.get(12)?,
        needs: needs(row.get::<_, Option<String>>(13)?.as_deref())?,
        host: row.get(14)?,
        node: {
            let node: String = row.get(15)?;
            NodeStatus::parse(&node).ok_or_else(|| corrupt("node status", &node))?
        },
        kind: {
            let kind: String = row.get(16)?;
            NodeKind::parse(&kind).ok_or_else(|| corrupt("kind", &kind))?
        },
        review: row.get(17)?,
        handoff: row.get(18)?,
        user_review: row.get(19)?,
    })
}

/// The ids `group_concat` joined with commas, in order.
fn needs(text: Option<&str>) -> rusqlite::Result<Vec<CardId>> {
    let mut ids = Vec::new();
    for part in text
        .unwrap_or_default()
        .split(',')
        .filter(|p| !p.is_empty())
    {
        let id = part.parse().map_err(|_| corrupt("needs", part))?;
        ids.push(CardId(id));
    }
    ids.sort_by_key(|id| id.0);
    Ok(ids)
}

const ATTACHMENT: &str = "SELECT id, card, project, kind, title, body, at_ms FROM attachments";

fn attachment_row(row: &Row<'_>) -> rusqlite::Result<Attachment> {
    let kind: String = row.get(3)?;
    Ok(Attachment {
        id: AttachmentId(row.get(0)?),
        card: CardId(row.get(1)?),
        project: ProjectId(row.get(2)?),
        kind: AttachmentKind::parse(&kind).ok_or_else(|| corrupt("attachment kind", &kind))?,
        title: row.get(4)?,
        body: row.get(5)?,
        at_ms: number(row.get(6)?),
    })
}

const SESSION: &str = "SELECT id, agent, origin, model, cwd, project, started_ms, heartbeat_ms, \
    ended_ms, tab FROM sessions";

fn session_row(row: &Row<'_>) -> rusqlite::Result<Session> {
    let origin: String = row.get(2)?;
    Ok(Session {
        id: SessionId(row.get(0)?),
        agent: row.get(1)?,
        origin: Origin::parse(&origin).ok_or_else(|| corrupt("origin", &origin))?,
        model: row.get(3)?,
        cwd: row.get(4)?,
        project: row.get::<_, Option<String>>(5)?.map(ProjectId),
        started_ms: number(row.get(6)?),
        heartbeat_ms: number(row.get(7)?),
        ended_ms: row.get::<_, Option<i64>>(8)?.map(number),
        tab: row.get(9)?,
    })
}

fn step_kind(text: &str) -> rusqlite::Result<StepKind> {
    serde_json::from_value(Value::from(text)).map_err(|_| corrupt("step kind", text))
}

fn step_status(text: &str) -> rusqlite::Result<StepStatus> {
    serde_json::from_value(Value::from(text)).map_err(|_| corrupt("step status", text))
}

fn knowledge_kind(text: &str) -> rusqlite::Result<KnowledgeKind> {
    serde_json::from_value(Value::from(text)).map_err(|_| corrupt("knowledge kind", text))
}

/// The name a unit enum has in JSON, which is how it is stored.
fn name<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

fn knowledge_row(row: &Row<'_>) -> rusqlite::Result<Knowledge> {
    Ok(Knowledge {
        id: KnowledgeId(row.get(0)?),
        project: ProjectId(row.get(1)?),
        kind: knowledge_kind(&row.get::<_, String>(2)?)?,
        status: {
            let text: String = row.get(8)?;
            KnowledgeStatus::parse(&text).ok_or_else(|| corrupt("knowledge status", &text))?
        },
        title: row.get(3)?,
        body: row.get(4)?,
        card: row.get::<_, Option<i64>>(5)?.map(CardId),
        files: files(&row.get::<_, String>(6)?)?,
        at_ms: number(row.get(7)?),
    })
}

const KNOWLEDGE: &str =
    "SELECT id, project, kind, title, body, card, files, at_ms, status FROM knowledge";

/// A search text made safe for FTS5: each word is quoted and matches by prefix, and all
/// must match.
fn match_expression(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| word.replace('"', ""))
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// A candidate of the initial sync, as the store keeps it. The engine reads `data`; the
/// store does not look inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRow {
    pub fingerprint: String,
    pub state: String,
    /// The hash of the scanned source text, which an edit does not change.
    pub content_hash: String,
    pub data: String,
    /// Made by the user (a split), so that no scan can find it and call it vanished.
    pub manual: bool,
    pub card: Option<CardId>,
    pub knowledge: Option<KnowledgeId>,
    pub seen_ms: u64,
}

const IMPORT: &str = "SELECT fingerprint, state, content_hash, data, manual, card, knowledge, \
    seen_ms FROM import_candidates";

fn import_row(row: &Row<'_>) -> rusqlite::Result<ImportRow> {
    Ok(ImportRow {
        fingerprint: row.get(0)?,
        state: row.get(1)?,
        content_hash: row.get(2)?,
        data: row.get(3)?,
        manual: row.get::<_, i64>(4)? != 0,
        card: row.get::<_, Option<i64>>(5)?.map(CardId),
        knowledge: row.get::<_, Option<i64>>(6)?.map(KnowledgeId),
        seen_ms: u64::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
    })
}

const PLAN: &str = "SELECT id, project, status, data, cards, created_ms, decided_ms FROM plans";

fn plan_row(row: &Row<'_>) -> rusqlite::Result<PlanRow> {
    let cards: String = row.get(4)?;
    let cards: Vec<i64> =
        serde_json::from_str(&cards).map_err(|e| corrupt("plan cards", &e.to_string()))?;
    Ok(PlanRow {
        id: row.get(0)?,
        project: ProjectId(row.get(1)?),
        status: row.get(2)?,
        data: row.get(3)?,
        cards: cards.into_iter().map(CardId).collect(),
        created_ms: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
        decided_ms: row
            .get::<_, Option<i64>>(6)?
            .map(|ms| u64::try_from(ms).unwrap_or(0)),
    })
}

/// What can be read, from the store or from inside a transaction.
pub struct Reader<'a>(&'a Connection);

impl Reader<'_> {
    pub fn card(&self, id: CardId) -> Result<Option<Card>> {
        let sql = format!("{CARD} WHERE id = ?1");
        Ok(self.0.query_row(&sql, [id.0], card_row).optional()?)
    }

    /// The cards of a project, or of all, in the order the user gave them (oldest first).
    pub fn cards(&self, project: Option<&ProjectId>) -> Result<Vec<Card>> {
        let sql = format!("{CARD} WHERE (?1 IS NULL OR project = ?1) ORDER BY position, id");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([project.map(|project| &project.0)], card_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The cards that a session holds.
    pub fn claimed_cards(&self) -> Result<Vec<Card>> {
        let sql = format!("{CARD} WHERE claim_session IS NOT NULL ORDER BY id");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([], card_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn session(&self, id: SessionId) -> Result<Option<Session>> {
        let sql = format!("{SESSION} WHERE id = ?1");
        Ok(self.0.query_row(&sql, [id.0], session_row).optional()?)
    }

    /// The sessions that have not ended, oldest first.
    pub fn open_sessions(&self) -> Result<Vec<Session>> {
        let sql = format!("{SESSION} WHERE ended_ms IS NULL ORDER BY id");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([], session_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn steps(&self, card: CardId) -> Result<Vec<Step>> {
        let mut statement = self.0.prepare(
            "SELECT id, card, session, title, detail, kind, status, screenshot, at_ms \
             FROM steps WHERE card = ?1 ORDER BY id",
        )?;
        let found = statement.query_map([card.0], |row| {
            Ok(Step {
                id: StepId(row.get(0)?),
                card: CardId(row.get(1)?),
                session: SessionId(row.get(2)?),
                title: row.get(3)?,
                detail: row.get(4)?,
                kind: step_kind(&row.get::<_, String>(5)?)?,
                status: step_status(&row.get::<_, String>(6)?)?,
                screenshot: row.get(7)?,
                at_ms: number(row.get(8)?),
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// A card's attachments, oldest first. Only those of the card's own project.
    pub fn attachments(&self, card: &Card) -> Result<Vec<Attachment>> {
        let sql = format!("{ATTACHMENT} WHERE card = ?1 AND project = ?2 ORDER BY id");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map(params![card.id.0, card.project.0], attachment_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn attachment(&self, id: AttachmentId) -> Result<Option<Attachment>> {
        let sql = format!("{ATTACHMENT} WHERE id = ?1");
        Ok(self.0.query_row(&sql, [id.0], attachment_row).optional()?)
    }

    fn questions_where(&self, filter: &str, argument: i64) -> Result<Vec<Question>> {
        let sql = format!(
            "SELECT id, card, session, text, answer, asked_ms, answered_ms FROM questions \
             WHERE {filter} ORDER BY id"
        );
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([argument], |row| {
            Ok(Question {
                id: QuestionId(row.get(0)?),
                card: CardId(row.get(1)?),
                session: SessionId(row.get(2)?),
                text: row.get(3)?,
                answer: row.get(4)?,
                asked_ms: number(row.get(5)?),
                answered_ms: row.get::<_, Option<i64>>(6)?.map(number),
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The questions of a card, answered or not.
    pub fn questions(&self, card: CardId) -> Result<Vec<Question>> {
        self.questions_where("card = ?1", card.0)
    }

    /// The questions a session asked that have been answered since `after`.
    pub fn answers_for(&self, session: SessionId, after: QuestionId) -> Result<Vec<Question>> {
        let found = self.questions_where("session = ?1 AND answer IS NOT NULL", session.0)?;
        Ok(found.into_iter().filter(|q| q.id > after).collect())
    }

    pub fn knowledge(&self, id: KnowledgeId) -> Result<Option<Knowledge>> {
        let sql = format!("{KNOWLEDGE} WHERE id = ?1");
        Ok(self.0.query_row(&sql, [id.0], knowledge_row).optional()?)
    }

    /// The latest active entries of a project, newest first.
    pub fn recent_knowledge(&self, project: &ProjectId, limit: usize) -> Result<Vec<Knowledge>> {
        let sql = format!(
            "{KNOWLEDGE} WHERE project = ?1 AND status = 'active' ORDER BY id DESC LIMIT ?2"
        );
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map(params![project.0, limit as i64], knowledge_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The active entries of a project that are linked to one of `cards` or to one of
    /// `files`, newest first.
    pub fn knowledge_linked(
        &self,
        project: &ProjectId,
        cards: &[CardId],
        files: &[String],
        limit: usize,
    ) -> Result<Vec<Knowledge>> {
        let cards = serde_json::to_string(&cards.iter().map(|c| c.0).collect::<Vec<_>>())
            .unwrap_or_else(|_| "[]".to_owned());
        let files = serde_json::to_string(files).unwrap_or_else(|_| "[]".to_owned());
        let sql = format!(
            "{KNOWLEDGE} WHERE project = ?1 AND status = 'active' AND (\
             card IN (SELECT value FROM json_each(?2)) OR id IN (SELECT knowledge \
             FROM knowledge_files WHERE file IN (SELECT value FROM json_each(?3)))) \
             ORDER BY id DESC LIMIT ?4"
        );
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map(
            params![project.0, cards, files, limit as i64],
            knowledge_row,
        )?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The active entries of one kind, newest first.
    pub fn knowledge_of_kind(
        &self,
        project: &ProjectId,
        kind: KnowledgeKind,
        limit: usize,
    ) -> Result<Vec<Knowledge>> {
        let sql = format!(
            "{KNOWLEDGE} WHERE project = ?1 AND kind = ?2 AND status = 'active' \
             ORDER BY id DESC LIMIT ?3"
        );
        let mut statement = self.0.prepare(&sql)?;
        let found =
            statement.query_map(params![project.0, name(&kind), limit as i64], knowledge_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The active entries of a project that match `text`, the best first.
    pub fn search_knowledge(
        &self,
        project: &ProjectId,
        text: &str,
        limit: usize,
    ) -> Result<Vec<Knowledge>> {
        let Some(expression) = match_expression(text) else {
            return Ok(Vec::new());
        };
        let mut statement = self.0.prepare(
            "SELECT k.id, k.project, k.kind, k.title, k.body, k.card, k.files, k.at_ms, k.status \
             FROM knowledge_fts f JOIN knowledge k ON k.id = f.rowid \
             WHERE knowledge_fts MATCH ?1 AND k.project = ?2 AND k.status = 'active' \
             ORDER BY f.rank LIMIT ?3",
        )?;
        let found =
            statement.query_map(params![expression, project.0, limit as i64], knowledge_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The import candidates of a project, in the order they were first found.
    pub fn import_rows(&self, project: &ProjectId) -> Result<Vec<ImportRow>> {
        let sql = format!("{IMPORT} WHERE project = ?1 ORDER BY rowid");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([&project.0], import_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn import_row(&self, project: &ProjectId, fingerprint: &str) -> Result<Option<ImportRow>> {
        let sql = format!("{IMPORT} WHERE project = ?1 AND fingerprint = ?2");
        Ok(self
            .0
            .query_row(&sql, params![project.0, fingerprint], import_row)
            .optional()?)
    }

    pub fn plan(&self, id: i64) -> Result<Option<PlanRow>> {
        let sql = format!("{PLAN} WHERE id = ?1");
        Ok(self.0.query_row(&sql, [id], plan_row).optional()?)
    }

    /// A project's plans, the latest first.
    pub fn plans(&self, project: &ProjectId) -> Result<Vec<PlanRow>> {
        let sql = format!("{PLAN} WHERE project = ?1 ORDER BY id DESC");
        let mut statement = self.0.prepare(&sql)?;
        let found = statement.query_map([&project.0], plan_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// Why a card has its agent: the assignment's JSON.
    pub fn assignment(&self, card: CardId) -> Result<Option<String>> {
        let sql = "SELECT data FROM assignments WHERE card = ?1";
        Ok(self
            .0
            .query_row(sql, [card.0], |row| row.get(0))
            .optional()?)
    }

    /// A project's rules of one status (all if `None`), the latest first.
    pub fn rules(&self, project: &ProjectId, status: Option<&str>) -> Result<Vec<RuleRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, project, author, status, data, at_ms, position FROM rules \
             WHERE project = ?1 AND (?2 IS NULL OR status = ?2) ORDER BY position, id",
        )?;
        let found = statement.query_map(params![project.0, status], |row| {
            Ok(RuleRow {
                id: row.get(0)?,
                project: ProjectId(row.get(1)?),
                author: row.get(2)?,
                status: row.get(3)?,
                data: row.get(4)?,
                at_ms: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
                position: row.get(6)?,
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rule(&self, id: i64) -> Result<Option<RuleRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, project, author, status, data, at_ms, position FROM rules WHERE id = ?1",
        )?;
        Ok(statement
            .query_row([id], |row| {
                Ok(RuleRow {
                    id: row.get(0)?,
                    project: ProjectId(row.get(1)?),
                    author: row.get(2)?,
                    status: row.get(3)?,
                    data: row.get(4)?,
                    at_ms: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
                    position: row.get(6)?,
                })
            })
            .optional()?)
    }

    /// A project's deliverables, the latest first.
    /// Every project's deliverables (goals), the newest first.
    pub fn all_deliverables(&self) -> Result<Vec<DeliverableRow>> {
        let mut statement = self.0.prepare(
            "SELECT project, slug, data, created_ms, updated_ms FROM deliverables \
             ORDER BY created_ms DESC, slug",
        )?;
        let found = statement.query_map([], |row| {
            Ok(DeliverableRow {
                project: ProjectId(row.get(0)?),
                slug: row.get(1)?,
                data: row.get(2)?,
                created_ms: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                updated_ms: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn deliverables(&self, project: &ProjectId) -> Result<Vec<DeliverableRow>> {
        let mut statement = self.0.prepare(
            "SELECT project, slug, data, created_ms, updated_ms FROM deliverables \
             WHERE project = ?1 ORDER BY created_ms DESC, slug",
        )?;
        let found = statement.query_map([&project.0], |row| {
            Ok(DeliverableRow {
                project: ProjectId(row.get(0)?),
                slug: row.get(1)?,
                data: row.get(2)?,
                created_ms: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                updated_ms: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The calls since `since_ms`, the latest first, at most `limit`.
    pub fn calls(&self, since_ms: u64, limit: usize) -> Result<Vec<CallRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, at_ms, project, purpose, backend, agent, model, ok, cost_micros, \
             input_chars, output_chars, note FROM orchestrator_calls WHERE at_ms >= ?1 \
             ORDER BY id DESC LIMIT ?2",
        )?;
        let unsigned = |row: &Row<'_>, at| -> rusqlite::Result<u64> {
            Ok(u64::try_from(row.get::<_, i64>(at)?).unwrap_or(0))
        };
        let found = statement.query_map(
            params![stored(since_ms), i64::try_from(limit).unwrap_or(i64::MAX)],
            |row| {
                Ok(CallRow {
                    id: row.get(0)?,
                    at_ms: unsigned(row, 1)?,
                    project: row.get(2)?,
                    purpose: row.get(3)?,
                    backend: row.get(4)?,
                    agent: row.get(5)?,
                    model: row.get(6)?,
                    ok: row.get::<_, i64>(7)? != 0,
                    cost_micros: unsigned(row, 8)?,
                    input_chars: unsigned(row, 9)?,
                    output_chars: unsigned(row, 10)?,
                    note: row.get(11)?,
                })
            },
        )?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let sql = "SELECT value FROM settings WHERE key = ?1";
        Ok(self.0.query_row(sql, [key], |row| row.get(0)).optional()?)
    }

    /// How many events of `kind` a session logged.
    pub fn session_events(&self, session: SessionId, kind: &str) -> Result<u64> {
        let sql = "SELECT COUNT(*) FROM events WHERE session = ?1 AND kind = ?2";
        let count: i64 = self
            .0
            .query_row(sql, params![session.0, kind], |row| row.get(0))?;
        Ok(number(count))
    }

    /// The kind and time of the latest event of one of `kinds` that a session logged.
    pub fn last_session_event(
        &self,
        session: SessionId,
        kinds: &[&str],
    ) -> Result<Option<(String, u64)>> {
        let mut latest: Option<(String, u64, i64)> = None;
        for kind in kinds {
            let sql = "SELECT id, at_ms FROM events WHERE session = ?1 AND kind = ?2 \
                       ORDER BY id DESC LIMIT 1";
            let found: Option<(i64, i64)> = self
                .0
                .query_row(sql, params![session.0, kind], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .optional()?;
            if let Some((id, at)) = found
                && latest.as_ref().is_none_or(|(_, _, newest)| id > *newest)
            {
                latest = Some(((*kind).to_owned(), number(at), id));
            }
        }
        Ok(latest.map(|(kind, at, _)| (kind, at)))
    }

    /// When an event of `kind` about a card was last logged.
    pub fn last_card_event(&self, card: CardId, kind: &str) -> Result<Option<u64>> {
        let sql = "SELECT MAX(at_ms) FROM events WHERE card = ?1 AND kind = ?2";
        let at: Option<i64> = self
            .0
            .query_row(sql, params![card.0, kind], |row| row.get(0))?;
        Ok(at.map(number))
    }

    /// The event log after `after`, oldest first, with the card each event is of.
    pub fn events_of_cards(&self, after: i64, limit: usize) -> Result<Vec<EventRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, at_ms, kind, card, data FROM events WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let found = statement.query_map(params![after, limit as i64], |row| {
            let data: String = row.get(4)?;
            Ok(EventRow {
                id: row.get(0)?,
                at_ms: number(row.get(1)?),
                kind: row.get(2)?,
                card: row.get::<_, Option<i64>>(3)?.map(CardId),
                data: serde_json::from_str(&data).map_err(|e| corrupt("event", &e.to_string()))?,
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// The newest event's id, or 0.
    /// The events before `before` (`i64::MAX` for the latest), the newest first.
    pub fn events_back(&self, before: i64, limit: usize) -> Result<Vec<EventRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, at_ms, kind, card, data FROM events WHERE id < ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let found = statement.query_map(params![before, limit as i64], |row| {
            let data: String = row.get(4)?;
            Ok(EventRow {
                id: row.get(0)?,
                at_ms: number(row.get(1)?),
                kind: row.get(2)?,
                card: row.get::<_, Option<i64>>(3)?.map(CardId),
                data: serde_json::from_str(&data).map_err(|e| corrupt("event", &e.to_string()))?,
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn last_event(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT COALESCE(MAX(id), 0) FROM events", [], |row| {
                row.get(0)
            })?)
    }

    /// The event log after `after` (0 for all), oldest first: `(id, at_ms, kind, data)`.
    pub fn events(&self, after: i64, limit: usize) -> Result<Vec<(i64, u64, String, Value)>> {
        let mut statement = self.0.prepare(
            "SELECT id, at_ms, kind, data FROM events WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let found = statement.query_map(params![after, limit as i64], |row| {
            let data: String = row.get(3)?;
            Ok((
                row.get(0)?,
                number(row.get(1)?),
                row.get(2)?,
                serde_json::from_str(&data).map_err(|e| corrupt("event", &e.to_string()))?,
            ))
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }
}

/// One event of the log, with the card it is of.
#[derive(Clone, Debug, PartialEq)]
pub struct EventRow {
    pub id: i64,
    pub at_ms: u64,
    pub kind: String,
    pub card: Option<CardId>,
    pub data: Value,
}

/// A transaction, in which the board's state changes.
pub struct Tx<'a>(Transaction<'a>);

impl Tx<'_> {
    pub fn read(&self) -> Reader<'_> {
        Reader(&self.0)
    }

    /// Appends to the event log. Every change of state does.
    pub fn log(
        &self,
        now: u64,
        kind: &str,
        session: Option<SessionId>,
        card: Option<CardId>,
        data: &Value,
    ) -> Result<()> {
        self.0.execute(
            "INSERT INTO events (at_ms, kind, session, card, data) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                stored(now),
                kind,
                session.map(|s| s.0),
                card.map(|c| c.0),
                data.to_string()
            ],
        )?;
        Ok(())
    }

    /// Sets the cards a card needs completed first, in place of those it needed.
    pub fn set_needs(&self, card: CardId, needs: &[CardId]) -> Result<()> {
        self.0
            .execute("DELETE FROM card_needs WHERE card = ?1", [card.0])?;
        for need in needs {
            self.0.execute(
                "INSERT OR IGNORE INTO card_needs (card, needs) VALUES (?1, ?2)",
                params![card.0, need.0],
            )?;
        }
        Ok(())
    }

    /// Makes a card, queued, and numbers it.
    pub fn new_card(
        &self,
        project: &ProjectId,
        title: &str,
        detail: &str,
        now: u64,
    ) -> Result<Card> {
        self.0.execute(
            "INSERT INTO cards (project, status, title, detail, created_ms, updated_ms, position) \
             VALUES (?1, 'queued', ?2, ?3, ?4, ?4, \
             (SELECT COALESCE(MAX(position), 0) + 1 FROM cards))",
            params![project.0, title, detail, stored(now)],
        )?;
        let id = CardId(self.0.last_insert_rowid());
        self.read()
            .card(id)?
            .ok_or_else(|| Error::Corrupt("a card just made is gone".to_owned()))
    }

    /// Writes a card as it now is.
    pub fn save_card(&self, card: &Card) -> Result<()> {
        let files = serde_json::to_string(&card.files).unwrap_or_else(|_| "[]".to_owned());
        self.0.execute(
            "UPDATE cards SET status = ?2, title = ?3, detail = ?4, assignee = ?5, \
             claim_session = ?6, claim_until = ?7, files = ?8, attempt = ?9, updated_ms = ?10, deliverable = ?11, host = ?12, \
             node_status = ?13, kind = ?14, review = ?15, handoff = ?16, \
             user_review = ?17 WHERE id = ?1",
            params![
                card.id.0,
                card.status.as_str(),
                card.title,
                card.detail,
                card.assignee,
                card.claim.map(|c| c.session.0),
                card.claim.map(|c| stored(c.until_ms)),
                files,
                card.attempt,
                stored(card.updated_ms),
                card.deliverable,
                card.host,
                card.node.as_str(),
                card.kind.as_str(),
                card.review,
                card.handoff,
                card.user_review,
            ],
        )?;
        Ok(())
    }

    pub fn new_session(
        &self,
        agent: &str,
        origin: Origin,
        model: Option<&str>,
        cwd: &str,
        project: Option<&ProjectId>,
        now: u64,
    ) -> Result<Session> {
        self.0.execute(
            "INSERT INTO sessions (agent, origin, model, cwd, project, started_ms, heartbeat_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![
                agent,
                origin.as_str(),
                model,
                cwd,
                project.map(|p| &p.0),
                stored(now)
            ],
        )?;
        let id = SessionId(self.0.last_insert_rowid());
        self.read()
            .session(id)?
            .ok_or_else(|| Error::Corrupt("a session just made is gone".to_owned()))
    }

    /// Records the terminal tab a session runs in.
    pub fn set_session_tab(&self, session: SessionId, tab: &str) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET tab = ?2 WHERE id = ?1",
            params![session.0, tab],
        )?;
        Ok(())
    }

    pub fn heard_from(&self, session: SessionId, now: u64) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET heartbeat_ms = ?2 WHERE id = ?1 AND ended_ms IS NULL",
            params![session.0, stored(now)],
        )?;
        Ok(())
    }

    /// A session that began before its project was added belongs to it once it is.
    pub fn set_session_project(&self, session: SessionId, project: &ProjectId) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET project = ?2 WHERE id = ?1 AND project IS NULL",
            params![session.0, project.0],
        )?;
        Ok(())
    }

    pub fn end_session(&self, session: SessionId, now: u64) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET ended_ms = ?2 WHERE id = ?1 AND ended_ms IS NULL",
            params![session.0, stored(now)],
        )?;
        Ok(())
    }

    /// Attaches something to `card`, in the card's own project.
    pub fn add_attachment(
        &self,
        card: &Card,
        kind: AttachmentKind,
        title: &str,
        body: &str,
        now: u64,
    ) -> Result<Attachment> {
        self.0.execute(
            "INSERT INTO attachments (card, project, kind, title, body, at_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                card.id.0,
                card.project.0,
                kind.as_str(),
                title,
                body,
                stored(now)
            ],
        )?;
        let id = AttachmentId(self.0.last_insert_rowid());
        self.read()
            .attachment(id)?
            .ok_or_else(|| Error::Corrupt("an attachment just made is gone".to_owned()))
    }

    pub fn remove_attachment(&self, id: AttachmentId) -> Result<()> {
        self.0
            .execute("DELETE FROM attachments WHERE id = ?1", [id.0])?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_step(
        &self,
        card: CardId,
        session: SessionId,
        title: &str,
        detail: &str,
        kind: StepKind,
        status: StepStatus,
        screenshot: Option<&str>,
        now: u64,
    ) -> Result<StepId> {
        self.0.execute(
            "INSERT INTO steps (card, session, title, detail, kind, status, screenshot, at_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                card.0,
                session.0,
                title,
                detail,
                name(&kind),
                name(&status),
                screenshot,
                stored(now)
            ],
        )?;
        Ok(StepId(self.0.last_insert_rowid()))
    }

    pub fn add_question(
        &self,
        card: CardId,
        session: SessionId,
        text: &str,
        now: u64,
    ) -> Result<QuestionId> {
        self.0.execute(
            "INSERT INTO questions (card, session, text, asked_ms) VALUES (?1, ?2, ?3, ?4)",
            params![card.0, session.0, text, stored(now)],
        )?;
        Ok(QuestionId(self.0.last_insert_rowid()))
    }

    /// Answers the open question of a card. Returns whether there was one.
    pub fn answer_question(&self, card: CardId, answer: &str, now: u64) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE questions SET answer = ?2, answered_ms = ?3 \
             WHERE card = ?1 AND answer IS NULL",
            params![card.0, answer, stored(now)],
        )?;
        Ok(changed > 0)
    }

    /// Drops the open questions of a card, as when its holder is gone.
    pub fn withdraw_questions(&self, card: CardId) -> Result<()> {
        self.0.execute(
            "DELETE FROM questions WHERE card = ?1 AND answer IS NULL",
            [card.0],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_knowledge(
        &self,
        project: &ProjectId,
        kind: KnowledgeKind,
        title: &str,
        body: &str,
        card: Option<CardId>,
        file_names: &[String],
        now: u64,
    ) -> Result<KnowledgeId> {
        let json = serde_json::to_string(file_names).unwrap_or_else(|_| "[]".to_owned());
        self.0.execute(
            "INSERT INTO knowledge (project, kind, title, body, card, files, at_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                project.0,
                name(&kind),
                title,
                body,
                card.map(|c| c.0),
                json,
                stored(now)
            ],
        )?;
        let id = self.0.last_insert_rowid();
        let mut link = self
            .0
            .prepare("INSERT OR IGNORE INTO knowledge_files (knowledge, file) VALUES (?1, ?2)")?;
        for file in file_names {
            link.execute(params![id, file])?;
        }
        Ok(KnowledgeId(id))
    }

    /// Takes an entry out of search and injection. False if there is none, or it is
    /// closed already.
    pub fn close_knowledge(&self, id: KnowledgeId, status: KnowledgeStatus) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE knowledge SET status = ?2 WHERE id = ?1 AND status = 'active'",
            params![id.0, name(&status)],
        )?;
        Ok(changed > 0)
    }

    /// Writes a candidate, replacing the one of its fingerprint.
    pub fn put_import(&self, project: &ProjectId, row: &ImportRow) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_candidates (project, fingerprint, state, content_hash, data, \
             manual, card, knowledge, seen_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT(project, fingerprint) DO UPDATE SET state = excluded.state, \
             content_hash = excluded.content_hash, data = excluded.data, \
             manual = excluded.manual, card = excluded.card, knowledge = excluded.knowledge, \
             seen_ms = excluded.seen_ms",
            params![
                project.0,
                row.fingerprint,
                row.state,
                row.content_hash,
                row.data,
                i64::from(row.manual),
                row.card.map(|c| c.0),
                row.knowledge.map(|k| k.0),
                stored(row.seen_ms)
            ],
        )?;
        Ok(())
    }

    pub fn add_plan(&self, project: &ProjectId, data: &str, now: u64) -> Result<i64> {
        self.0.execute(
            "INSERT INTO plans (project, status, data, created_ms) VALUES (?1, 'proposed', ?2, ?3)",
            params![project.0, data, stored(now)],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Settles a plan, with the cards its approval made.
    pub fn decide_plan(&self, id: i64, status: &str, cards: &[CardId], now: u64) -> Result<()> {
        let cards: Vec<i64> = cards.iter().map(|card| card.0).collect();
        self.0.execute(
            "UPDATE plans SET status = ?2, cards = ?3, decided_ms = ?4 WHERE id = ?1",
            params![
                id,
                status,
                serde_json::to_string(&cards).unwrap_or_default(),
                stored(now)
            ],
        )?;
        Ok(())
    }

    pub fn put_assignment(&self, card: CardId, data: &str, now: u64) -> Result<()> {
        self.0.execute(
            "INSERT INTO assignments (card, data, at_ms) VALUES (?1, ?2, ?3) \
             ON CONFLICT(card) DO UPDATE SET data = excluded.data, at_ms = excluded.at_ms",
            params![card.0, data, stored(now)],
        )?;
        Ok(())
    }

    pub fn add_rule(
        &self,
        project: &ProjectId,
        author: &str,
        status: &str,
        data: &str,
        now: u64,
    ) -> Result<i64> {
        self.0.execute(
            "INSERT INTO rules (project, author, status, data, at_ms, position) VALUES \
             (?1, ?2, ?3, ?4, ?5, (SELECT COALESCE(MAX(position), 0) + 1 FROM rules))",
            params![project.0, author, status, data, stored(now)],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Changes a rule's status, and its data if given.
    pub fn update_rule(&self, id: i64, status: &str, data: Option<&str>) -> Result<()> {
        self.0.execute(
            "UPDATE rules SET status = ?2, data = COALESCE(?3, data) WHERE id = ?1",
            params![id, status, data],
        )?;
        Ok(())
    }

    pub fn delete_rule(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM rules WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Swaps the places of two rules.
    pub fn swap_rules(&self, a: i64, b: i64) -> Result<()> {
        let place = |id: i64| -> Result<i64> {
            Ok(self
                .0
                .query_row("SELECT position FROM rules WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?)
        };
        let (first, second) = (place(a)?, place(b)?);
        self.0.execute(
            "UPDATE rules SET position = ?2 WHERE id = ?1",
            params![a, second],
        )?;
        self.0.execute(
            "UPDATE rules SET position = ?2 WHERE id = ?1",
            params![b, first],
        )?;
        Ok(())
    }

    /// Makes or replaces a deliverable; returns whether it was new.
    pub fn put_deliverable(
        &self,
        project: &ProjectId,
        slug: &str,
        data: &str,
        now: u64,
    ) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE deliverables SET data = ?3, updated_ms = ?4 WHERE project = ?1 AND slug = ?2",
            params![project.0, slug, data, stored(now)],
        )?;
        if changed > 0 {
            return Ok(false);
        }
        self.0.execute(
            "INSERT INTO deliverables (project, slug, data, created_ms, updated_ms) \
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![project.0, slug, data, stored(now)],
        )?;
        Ok(true)
    }

    pub fn delete_deliverable(&self, project: &ProjectId, slug: &str) -> Result<bool> {
        let gone = self.0.execute(
            "DELETE FROM deliverables WHERE project = ?1 AND slug = ?2",
            params![project.0, slug],
        )?;
        Ok(gone > 0)
    }

    pub fn add_call(&self, call: &CallRow) -> Result<i64> {
        self.0.execute(
            "INSERT INTO orchestrator_calls (at_ms, project, purpose, backend, agent, model, ok, \
             cost_micros, input_chars, output_chars, note) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                stored(call.at_ms),
                call.project,
                call.purpose,
                call.backend,
                call.agent,
                call.model,
                i64::from(call.ok),
                stored(call.cost_micros),
                stored(call.input_chars),
                stored(call.output_chars),
                call.note
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> ProjectId {
        ProjectId("/p".to_owned())
    }

    #[test]
    fn migrating_twice_changes_nothing_and_a_newer_store_is_refused() {
        let directory = std::env::temp_dir().join(format!("board-store-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("b.db");
        drop(Store::open(&path).unwrap());
        let mut store = Store::open(&path).unwrap();
        store
            .transaction(|tx| tx.new_card(&project(), "t", "d", 1).map(drop))
            .unwrap();
        drop(store);
        let again = Store::open(&path).unwrap();
        assert_eq!(again.read().cards(None).unwrap().len(), 1);
        drop(again);

        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as i64 + 1)
            .unwrap();
        drop(conn);
        assert!(matches!(Store::open(&path), Err(Error::Newer { .. })));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_card_and_its_claim_round_trip() {
        let mut store = Store::in_memory().unwrap();
        let card = store
            .transaction(|tx| {
                let session = tx.new_session("claude", Origin::External, None, "/p", None, 1)?;
                let mut card = tx.new_card(&project(), "t", "d", 1)?;
                card.assign("claude", 2).unwrap();
                card.claim(session.id, "claude", vec!["a.rs".into()], 3, 100)
                    .unwrap();
                tx.save_card(&card)?;
                Ok::<_, Error>(card)
            })
            .unwrap();
        assert_eq!(store.read().card(card.id).unwrap(), Some(card));
        assert_eq!(store.read().claimed_cards().unwrap().len(), 1);
    }

    #[test]
    fn cards_are_listed_in_the_order_they_are_made() {
        let mut store = Store::in_memory().unwrap();
        store
            .transaction(|tx| {
                for title in ["a", "b", "c"] {
                    tx.new_card(&project(), title, "", 1)?;
                }
                tx.new_card(&ProjectId("/q".to_owned()), "elsewhere", "", 1)?;
                Ok::<_, Error>(())
            })
            .unwrap();
        let cards = store.read().cards(Some(&project())).unwrap();
        let titles: Vec<String> = cards.into_iter().map(|c| c.title).collect();
        assert_eq!(titles, ["a", "b", "c"]);
    }

    #[test]
    fn a_failed_transaction_writes_nothing() {
        let mut store = Store::in_memory().unwrap();
        let failed = store.transaction(|tx| {
            tx.new_card(&project(), "t", "d", 1)?;
            Err::<(), _>(Error::Corrupt("no".to_owned()))
        });
        assert!(failed.is_err());
        assert!(store.read().cards(None).unwrap().is_empty());
    }

    #[test]
    fn knowledge_is_searched_by_words_and_prefixes_inside_one_project() {
        let mut store = Store::in_memory().unwrap();
        store
            .transaction(|tx| {
                let add = |p: &ProjectId, title: &str, body: &str| {
                    tx.add_knowledge(p, KnowledgeKind::Decision, title, body, None, &[], 1)
                };
                add(
                    &project(),
                    "Use SQLite",
                    "The store is one file with full text search",
                )?;
                add(&project(), "Tabs", "Indent with tabs")?;
                add(&ProjectId("/other".into()), "SQLite elsewhere", "not ours")?;
                Ok::<_, Error>(())
            })
            .unwrap();
        let read = store.read();
        for (query, expected) in [
            ("sqlite", 1),
            ("full tex", 1),
            ("tabs", 1),
            ("sqlite tabs", 0),
            // Punctuation that FTS5 would read as syntax is only text here.
            ("\"sqlite\" OR (", 0),
            ("", 0),
        ] {
            let found = read.search_knowledge(&project(), query, 10).unwrap();
            assert_eq!(found.len(), expected, "{query:?}");
        }
    }

    #[test]
    fn entries_are_found_by_card_and_file_and_closed_ones_leave_search() {
        let mut store = Store::in_memory().unwrap();
        let (a, b, c) = store
            .transaction(|tx| {
                let card = tx.new_card(&project(), "t", "d", 1)?;
                let files = ["src/a.rs".to_owned(), "src/b.rs".to_owned()];
                let a = tx.add_knowledge(
                    &project(),
                    KnowledgeKind::Decision,
                    "A",
                    "alpha",
                    None,
                    &files,
                    1,
                )?;
                let b = tx.add_knowledge(
                    &project(),
                    KnowledgeKind::KnownIssue,
                    "B",
                    "beta",
                    Some(card.id),
                    &[],
                    2,
                )?;
                let c = tx.add_knowledge(
                    &project(),
                    KnowledgeKind::Convention,
                    "C",
                    "gamma",
                    None,
                    &[],
                    3,
                )?;
                Ok::<_, Error>((a, b, c))
            })
            .unwrap();
        let ids = |found: Vec<Knowledge>| found.iter().map(|k| k.id).collect::<Vec<_>>();
        let read = store.read();
        let by_file = read
            .knowledge_linked(&project(), &[], &["src/b.rs".to_owned()], 10)
            .unwrap();
        assert_eq!(ids(by_file), [a]);
        let by_card = read
            .knowledge_linked(&project(), &[CardId(1)], &[], 10)
            .unwrap();
        assert_eq!(ids(by_card), [b]);
        assert!(
            read.knowledge_linked(&project(), &[], &[], 10)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            ids(read
                .knowledge_of_kind(&project(), KnowledgeKind::Convention, 10)
                .unwrap()),
            [c]
        );
        store
            .transaction(|tx| {
                assert!(tx.close_knowledge(a, KnowledgeStatus::Superseded)?);
                assert!(!tx.close_knowledge(a, KnowledgeStatus::Resolved)?);
                Ok::<_, Error>(())
            })
            .unwrap();
        let read = store.read();
        assert!(
            read.search_knowledge(&project(), "alpha", 10)
                .unwrap()
                .is_empty()
        );
        assert_eq!(ids(read.recent_knowledge(&project(), 10).unwrap()), [c, b]);
        assert_eq!(
            read.knowledge(a).unwrap().unwrap().status,
            KnowledgeStatus::Superseded
        );
    }

    #[test]
    fn the_second_migration_keeps_entries_and_links_their_files() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute_batch(
            "INSERT INTO knowledge (project, kind, title, body, files, at_ms) \
             VALUES ('/p', 'decision', 'T', 'b', '[\"x.rs\"]', 1);",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        let store = Store::migrated(conn).unwrap();
        let found = store
            .read()
            .knowledge_linked(&project(), &[], &["x.rs".to_owned()], 5)
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].status, KnowledgeStatus::Active);
    }

    #[test]
    fn a_version_4_database_migrates_to_5_and_keeps_its_cards() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..4] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO cards (project, stage, status, title, detail, attempt, created_ms, updated_ms) \
             VALUES ('/p', 'build', 'queued', 'T', 'd', 0, 1, 1);",
        )
        .unwrap();
        // Up to the migration before cards of no goal are dropped (M58).
        for sql in &MIGRATIONS[4..14] {
            conn.execute_batch(sql).unwrap();
        }
        let deliverable: Option<String> = conn
            .query_row("SELECT deliverable FROM cards WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(deliverable, None);
        assert_eq!(MIGRATIONS.len(), 19);
    }

    #[test]
    fn the_goal_graph_migration_maps_old_card_statuses_onto_node_statuses() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..12] {
            conn.execute_batch(sql).unwrap();
        }
        for status in [
            "draft",
            "assigned",
            "claimed",
            "needs_you",
            "completed",
            "failed",
        ] {
            conn.execute(
                "INSERT INTO cards (project, stage, status, title, detail, attempt, created_ms, \
                 updated_ms) VALUES ('/p', 'build', ?1, 'T', 'd', 0, 1, 1)",
                [status],
            )
            .unwrap();
        }
        // Up to the migration before cards of no goal are dropped (M58).
        for sql in &MIGRATIONS[12..14] {
            conn.execute_batch(sql).unwrap();
        }
        let nodes: Vec<String> = conn
            .prepare("SELECT node_status FROM cards ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            nodes,
            ["open", "open", "running", "blocked", "done", "failed"]
        );
    }

    #[test]
    fn removing_stage_drops_the_cards_of_no_goal_and_keeps_their_events() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..14] {
            conn.execute_batch(sql).unwrap();
        }
        // The owner's store: two completed plans, a build draft and a failed plan, of no goal;
        // and here a card of a goal, which needs one of them.
        for (stage, status, title, goal) in [
            ("plan", "completed", "Add a new locale", None),
            (
                "plan",
                "completed",
                "Document how to create a new admin user...",
                None,
            ),
            ("build", "draft", "List the environment variables...", None),
            ("plan", "failed", "Overpayement of a loan...", None),
            ("build", "queued", "Schema", Some("auth")),
        ] {
            conn.execute(
                "INSERT INTO cards (project, stage, status, title, detail, attempt, created_ms, \
                 updated_ms, node_status, deliverable) \
                 VALUES ('/p', ?1, ?2, ?3, 'the detail', 1, 5, 7, 'open', ?4)",
                rusqlite::params![stage, status, title, goal],
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO deliverables (project, slug, data, created_ms, updated_ms) \
                 VALUES ('/p', 'auth', '{}', 1, 1);
             INSERT INTO card_needs (card, needs) VALUES (5, 1);
             INSERT INTO events (at_ms, kind, card, data) VALUES (5, 'card.created', 1, '{}');",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 14).unwrap();
        let mut store = Store::migrated(conn).unwrap();
        let read = store.read();
        let cards = read.cards(None).unwrap();
        let titles: Vec<&str> = cards.iter().map(|card| card.title.as_str()).collect();
        assert_eq!(titles, ["Schema"], "only the card of a goal is kept");
        assert_eq!(cards[0].detail, "the detail");
        let events: i64 = read
            .0
            .query_row("SELECT COUNT(*) FROM events WHERE card = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(events, 1, "a dropped card's events stay in the log");
        let needs: i64 = read
            .0
            .query_row("SELECT COUNT(*) FROM card_needs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(needs, 0);
        assert!(read.runs().unwrap().is_empty(), "no master was started");
        // The column is gone, and a card made now has no stage to give.
        store
            .transaction(|tx| {
                tx.new_card(&ProjectId("/p".to_owned()), "n", "d", 9)
                    .map(drop)
            })
            .unwrap();
    }

    #[test]
    fn nodes_made_before_the_review_mark_go_on_waiting_for_the_user() {
        for (who, marked) in [(None, 1), (Some("user"), 1), (Some("master"), 0)] {
            let conn = Connection::open_in_memory().unwrap();
            for sql in &MIGRATIONS[..17] {
                conn.execute_batch(sql).unwrap();
            }
            for (status, kind) in [
                ("needs_review", "work"),
                ("open", "work"),
                ("done", "work"),
                ("done", "plan"),
            ] {
                conn.execute(
                    "INSERT INTO cards (project, status, title, detail, attempt, created_ms, \
                     updated_ms, node_status, kind, deliverable) \
                     VALUES ('/p', 'queued', 'T', 'd', 0, 1, 1, ?1, ?2, 'g')",
                    params![status, kind],
                )
                .unwrap();
            }
            conn.execute_batch(
                "INSERT INTO deliverables (project, slug, data, created_ms, updated_ms, completed_ms) \
                     VALUES ('/p', 'g', '{}', 1, 1, NULL), ('/p', 'old', '{}', 1, 1, 2);",
            )
            .unwrap();
            if let Some(who) = who {
                conn.execute("INSERT INTO settings VALUES ('who_accepts', ?1)", [who])
                    .unwrap();
            }
            conn.pragma_update(None, "user_version", 17).unwrap();
            let store = Store::migrated(conn).unwrap();
            let read = store.read();
            let marks: Vec<bool> = read
                .cards(None)
                .unwrap()
                .iter()
                .map(|card| card.user_review)
                .collect();
            assert_eq!(marks, [marked == 1, marked == 1, false, false], "{who:?}");
            assert_eq!(
                read.setting("review_all:/p:g").unwrap().is_some(),
                marked == 1
            );
            assert!(read.setting("review_all:/p:old").unwrap().is_none());
        }
    }

    #[test]
    fn nodes_the_master_removed_become_removed_and_keep_their_events() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..15] {
            conn.execute_batch(sql).unwrap();
        }
        // The owner's goal: nodes 3 and 5 replaced by the master, a node that really failed,
        // and one still queued.
        for (status, review) in [
            ("failed", Some("removed by the master: replacing 3 and 5")),
            ("failed", None),
            ("failed", Some("removed by the master: replacing 3 and 5")),
            ("open", None),
        ] {
            conn.execute(
                "INSERT INTO cards (project, status, title, detail, attempt, created_ms, \
                 updated_ms, node_status, deliverable, review) \
                 VALUES ('/p', 'failed', 'T', 'd', 0, 1, 1, ?1, 'g', ?2)",
                rusqlite::params![status, review],
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO events (at_ms, kind, card, data) VALUES (5, 'node.added', 1, '{}');",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 15).unwrap();
        let store = Store::migrated(conn).unwrap();
        let read = store.read();
        let nodes: Vec<&str> = read
            .cards(None)
            .unwrap()
            .iter()
            .map(|card| card.node.as_str())
            .collect();
        assert_eq!(nodes, ["removed", "failed", "removed", "open"]);
        let events: i64 = read
            .0
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(events, 1, "the log is kept");
    }

    #[test]
    fn rules_keep_an_order_that_swaps_and_deliverables_are_replaced_by_slug() {
        let mut store = Store::in_memory().unwrap();
        store
            .transaction(|tx| {
                let p = project();
                let a = tx.add_rule(&p, "user", "active", "{}", 1)?;
                let b = tx.add_rule(&p, "user", "active", "{}", 2)?;
                let ids = |tx: &Tx<'_>| {
                    tx.read()
                        .rules(&p, Some("active"))
                        .map(|rows| rows.iter().map(|r| r.id).collect::<Vec<_>>())
                };
                assert_eq!(ids(tx)?, [a, b]);
                tx.swap_rules(a, b)?;
                assert_eq!(ids(tx)?, [b, a]);
                tx.update_rule(a, "rejected", Some("{\"name\":\"x\"}"))?;
                assert_eq!(tx.read().rule(a)?.unwrap().status, "rejected");
                tx.delete_rule(a)?;
                assert!(tx.read().rule(a)?.is_none());
                assert!(tx.put_deliverable(&p, "d", "{}", 1)?);
                assert!(!tx.put_deliverable(&p, "d", "{\"x\":1}", 2)?);
                assert_eq!(tx.read().deliverables(&p)?.len(), 1);
                assert!(tx.delete_deliverable(&p, "d")?);
                Ok::<_, Error>(())
            })
            .unwrap();
    }

    #[test]
    fn questions_are_answered_once_and_the_answer_is_found_by_the_asker() {
        let mut store = Store::in_memory().unwrap();
        let (session, question) = store
            .transaction(|tx| {
                let session = tx.new_session("claude", Origin::External, None, "/p", None, 1)?;
                let card = tx.new_card(&project(), "t", "d", 1)?;
                let question = tx.add_question(card.id, session.id, "which?", 2)?;
                assert!(tx.answer_question(card.id, "this one", 3)?);
                assert!(!tx.answer_question(card.id, "again", 4)?);
                Ok::<_, Error>((session.id, question))
            })
            .unwrap();
        let read = store.read();
        let answers = read.answers_for(session, QuestionId(0)).unwrap();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].answer.as_deref(), Some("this one"));
        assert!(read.answers_for(session, question).unwrap().is_empty());
    }

    #[test]
    fn the_event_log_keeps_what_it_is_given_in_order() {
        let mut store = Store::in_memory().unwrap();
        store
            .transaction(|tx| {
                tx.log(1, "a", None, None, &serde_json::json!({"x": 1}))?;
                tx.log(2, "b", None, None, &serde_json::json!({}))
            })
            .unwrap();
        let events = store.read().events(0, 10).unwrap();
        assert_eq!(events[0].2, "a");
        assert_eq!(events[0].3["x"], 1);
        assert_eq!(store.read().events(events[0].0, 10).unwrap().len(), 1);
    }
}
