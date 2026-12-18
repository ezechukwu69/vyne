//! A goal's context, its completion and its messages (M52). A goal is a deliverable, named by
//! its project and slug.

use board_core::{AttachmentKind, ProjectId};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Reader, Result, Tx, corrupt, number, stored};

/// One item of a goal's context: a file, a note, a link or a selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextRow {
    pub id: i64,
    pub project: ProjectId,
    pub task: String,
    pub kind: AttachmentKind,
    pub title: String,
    pub body: String,
    pub at_ms: u64,
}

/// What is said to an agent or by one. A run of `None` is the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMessage {
    pub project: ProjectId,
    pub task: String,
    pub from_run: Option<i64>,
    pub to_run: Option<i64>,
    pub body: String,
    pub at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageRow {
    pub id: i64,
    pub project: ProjectId,
    pub task: String,
    pub from_run: Option<i64>,
    pub to_run: Option<i64>,
    pub body: String,
    pub at_ms: u64,
    pub delivered_ms: Option<u64>,
}

fn context_row(row: &Row<'_>) -> rusqlite::Result<ContextRow> {
    let kind: String = row.get(3)?;
    Ok(ContextRow {
        id: row.get(0)?,
        project: ProjectId(row.get(1)?),
        task: row.get(2)?,
        kind: AttachmentKind::parse(&kind).ok_or_else(|| corrupt("context kind", &kind))?,
        title: row.get(4)?,
        body: row.get(5)?,
        at_ms: number(row.get(6)?),
    })
}

fn message_row(row: &Row<'_>) -> rusqlite::Result<MessageRow> {
    Ok(MessageRow {
        id: row.get(0)?,
        project: ProjectId(row.get(1)?),
        task: row.get(2)?,
        from_run: row.get(3)?,
        to_run: row.get(4)?,
        body: row.get(5)?,
        at_ms: number(row.get(6)?),
        delivered_ms: row.get::<_, Option<i64>>(7)?.map(number),
    })
}

impl Reader<'_> {
    /// A goal's context, oldest first.
    pub fn context(&self, project: &ProjectId, task: &str) -> Result<Vec<ContextRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, project, task, kind, title, body, at_ms FROM task_context \
             WHERE project = ?1 AND task = ?2 ORDER BY id",
        )?;
        let found = statement.query_map(params![project.0, task], context_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// A goal's messages, oldest first.
    /// Since when the user holds the goal's master, if they do.
    pub fn held(&self, project: &ProjectId, task: &str) -> Result<Option<u64>> {
        let at: Option<Option<i64>> = self
            .0
            .query_row(
                "SELECT held_ms FROM deliverables WHERE project = ?1 AND slug = ?2",
                params![project.0, task],
                |row| row.get(0),
            )
            .optional()?;
        Ok(at.flatten().map(number))
    }

    /// Messages to a live run that are not typed in yet, oldest first.
    pub fn undelivered(&self) -> Result<Vec<MessageRow>> {
        let mut statement = self.0.prepare(
            "SELECT m.id, m.project, m.task, m.from_run, m.to_run, m.body, m.at_ms, \
             m.delivered_ms FROM messages m JOIN agent_runs r ON r.id = m.to_run \
             WHERE m.delivered_ms IS NULL AND r.state IN ('starting', 'running') ORDER BY m.id",
        )?;
        let found = statement.query_map([], message_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// A message by its id.
    pub fn message(&self, id: i64) -> Result<Option<MessageRow>> {
        Ok(self
            .0
            .query_row(
                "SELECT id, project, task, from_run, to_run, body, at_ms, delivered_ms \
                 FROM messages WHERE id = ?1",
                [id],
                message_row,
            )
            .optional()?)
    }

    pub fn messages(&self, project: &ProjectId, task: &str) -> Result<Vec<MessageRow>> {
        let mut statement = self.0.prepare(
            "SELECT id, project, task, from_run, to_run, body, at_ms, delivered_ms FROM messages \
             WHERE project = ?1 AND task = ?2 ORDER BY id",
        )?;
        let found = statement.query_map(params![project.0, task], message_row)?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// When the master called the goal complete, if it did.
    pub fn goal_completed(&self, project: &ProjectId, task: &str) -> Result<Option<u64>> {
        Ok(self
            .0
            .query_row(
                "SELECT completed_ms FROM deliverables WHERE project = ?1 AND slug = ?2",
                params![project.0, task],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten()
            .map(number))
    }
}

impl Tx<'_> {
    pub fn add_context(
        &self,
        project: &ProjectId,
        task: &str,
        kind: AttachmentKind,
        title: &str,
        body: &str,
        now: u64,
    ) -> Result<i64> {
        self.0.execute(
            "INSERT INTO task_context (project, task, kind, title, body, at_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![project.0, task, kind.as_str(), title, body, stored(now)],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Takes an item out of a goal's context. Returns whether it was there.
    pub fn remove_context(&self, id: i64) -> Result<bool> {
        let gone = self
            .0
            .execute("DELETE FROM task_context WHERE id = ?1", [id])?;
        Ok(gone > 0)
    }

    /// Forgets a dropped goal's context and messages.
    pub fn forget_goal(&self, project: &ProjectId, task: &str) -> Result<()> {
        for table in ["task_context", "messages"] {
            self.0.execute(
                &format!("DELETE FROM {table} WHERE project = ?1 AND task = ?2"),
                params![project.0, task],
            )?;
        }
        Ok(())
    }

    pub fn add_message(&self, message: &NewMessage) -> Result<i64> {
        self.0.execute(
            "INSERT INTO messages (project, task, from_run, to_run, body, at_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                message.project.0,
                message.task,
                message.from_run,
                message.to_run,
                message.body,
                stored(message.at_ms)
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Marks a message delivered, once.
    pub fn delivered(&self, id: i64, now: u64) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE messages SET delivered_ms = ?2 WHERE id = ?1 AND delivered_ms IS NULL",
            params![id, stored(now)],
        )?;
        Ok(changed > 0)
    }

    /// Holds the goal's master (`H`) since `at`, or lets it go. Returns whether the goal exists.
    pub fn set_held(&self, project: &ProjectId, task: &str, at: Option<u64>) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE deliverables SET held_ms = ?3 WHERE project = ?1 AND slug = ?2",
            params![project.0, task, at.map(stored)],
        )?;
        Ok(changed > 0)
    }

    /// The master calls the goal complete. Returns whether the goal exists.
    pub fn complete_goal(&self, project: &ProjectId, task: &str, now: u64) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE deliverables SET completed_ms = COALESCE(completed_ms, ?3) \
             WHERE project = ?1 AND slug = ?2",
            params![project.0, task, stored(now)],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;

    use super::*;

    #[test]
    fn a_goal_keeps_its_context_messages_and_completion() {
        let mut store = Store::in_memory().unwrap();
        let p = ProjectId("/p".to_owned());
        store
            .transaction(|tx| {
                tx.put_deliverable(&p, "auth", "{}", 1)?;
                tx.add_context(&p, "auth", AttachmentKind::Text, "Note", "use JWT", 2)?;
                tx.add_context(&p, "other", AttachmentKind::Link, "L", "https://x", 2)?;
                let id = tx.add_message(&NewMessage {
                    project: p.clone(),
                    task: "auth".to_owned(),
                    from_run: None,
                    to_run: None,
                    body: "go".to_owned(),
                    at_ms: 3,
                })?;
                assert!(tx.delivered(id, 4)?);
                assert!(!tx.delivered(id, 5)?, "delivered once");
                assert!(tx.complete_goal(&p, "auth", 6)?);
                assert!(!tx.complete_goal(&p, "nope", 6)?);
                Ok::<_, crate::Error>(())
            })
            .unwrap();
        let read = store.read();
        let context = read.context(&p, "auth").unwrap();
        assert_eq!(context.len(), 1);
        assert_eq!(context[0].body, "use JWT");
        let messages = read.messages(&p, "auth").unwrap();
        assert_eq!(messages[0].delivered_ms, Some(4));
        assert_eq!(read.goal_completed(&p, "auth").unwrap(), Some(6));
    }
}
