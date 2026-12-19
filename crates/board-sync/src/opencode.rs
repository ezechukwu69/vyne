//! The words of an OpenCode master, from the database it keeps its sessions in
//! (`opencode.db`, SQLite): the same chat as [`crate::chat`] reads from the transcripts of
//! Claude Code and Codex.
//!
//! A `session` has a `directory`, `message`s with a role, and each message `part`s: `text`,
//! `reasoning`, `tool` (its name, and a state with its input and output) and so on, as JSON in a
//! `data` column (OpenCode 1.19.6). The database is OpenCode's, so it is opened to read only,
//! and nothing in it is trusted: the session must be the run's own, begun in its worktree, and
//! of a part only its text, or its tool's name, is asked for. Thinking and what tools were given
//! and printed never leave the database, and nothing of it is stored.
//!
//! Read here and not asked of its server, as the words stay after the agent ended, and the
//! server gives a message only with everything its tools printed.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use board_store::RunRow;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::chat::{Page, clean};

/// The most parts read at once.
const PARTS: i64 = 200;
/// The most bytes of one part that is read: a longer one is passed over.
const PART: i64 = 4 << 20;

const NOT_YET: &str = "it has not begun its session yet";
const NOT_ITS: &str = "its session is not where this run's would be";
const UNKNOWN: &str = "this version of OpenCode keeps its sessions in another way";

/// Where OpenCode keeps its sessions: under `home`, or where its own variables say when `home`
/// is not given.
fn database(home: Option<&Path>) -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let data = match home {
        Some(home) => home.join(".local/share"),
        None => match set("XDG_DATA_HOME") {
            Some(data) => PathBuf::from(data),
            None => PathBuf::from(set("HOME")?).join(".local/share"),
        },
    }
    .join("opencode");
    let own = set("OPENCODE_DB").filter(|_| home.is_none());
    Some(data.join(own.unwrap_or_else(|| "opencode.db".into())))
}

/// The run's session and the database it is in, or why there is none, in words for the user.
pub(crate) fn open(
    run: &RunRow,
    home: Option<&Path>,
) -> Result<(Connection, String), &'static str> {
    if run.host.is_some() {
        return Err("it runs on another machine");
    }
    let path = database(home)
        .and_then(|path| path.canonicalize().ok())
        .filter(|path| path.is_file())
        .ok_or(NOT_YET)?;
    let connection = connect(&path).map_err(|_| "its sessions could not be read")?;
    let worktree = fs::canonicalize(&run.worktree).map_err(|_| NOT_ITS)?;
    let session = match run.resume.as_deref() {
        Some(own) => {
            let begun: Option<String> = connection
                .query_row(
                    "SELECT directory FROM session WHERE id = ?1",
                    [own],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|_| UNKNOWN)?;
            let begun = begun.ok_or(NOT_YET)?;
            if !fs::canonicalize(begun).is_ok_and(|begun| begun.starts_with(&worktree)) {
                return Err(NOT_ITS);
            }
            own.to_owned()
        }
        // Not told by its server: the last one begun there since it started.
        None => connection
            .query_row(
                "SELECT id FROM session WHERE directory = ?1 AND parent_id IS NULL \
                 AND time_created >= ?2 ORDER BY time_created DESC LIMIT 1",
                params![worktree.to_string_lossy(), run.started_ms as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| UNKNOWN)?
            .ok_or(NOT_YET)?,
    };
    Ok((connection, session))
}

fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let escaped = path
        .to_string_lossy()
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    // With no log beside it nobody has it open, and to read it would make one.
    let still = if Path::new(&wal).exists() {
        ""
    } else {
        "&immutable=1"
    };
    let connection = Connection::open_with_flags(
        format!("file:{escaped}?mode=ro{still}"),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_millis(500))?;
    connection.pragma_update(None, "trusted_schema", false)?;
    Ok(connection)
}

/// The parts that can be read, of which nothing else is looked at.
const READABLE: &str = "p.session_id = ?1 AND octet_length(p.data) <= ?2 AND json_valid(p.data) \
                        AND json_valid(m.data)";

/// Reads the session on from the part after `from`, or its end when `from` is not given or that
/// part is gone.
pub(crate) fn read(
    connection: &Connection,
    session: &str,
    from: Option<u64>,
) -> rusqlite::Result<Page> {
    let known = |at: i64| {
        connection
            .query_row(
                "SELECT 1 FROM part WHERE rowid = ?1 AND session_id = ?2",
                params![at, session],
                |_| Ok(()),
            )
            .optional()
    };
    let on = match from.and_then(|from| i64::try_from(from).ok()) {
        Some(0) => Some(0),
        Some(at) => known(at)?.map(|()| at),
        None => None,
    };
    let after = match on {
        Some(at) => at,
        None => connection.query_row(
            &format!(
                "SELECT coalesce(min(at), 1) - 1 FROM (SELECT p.rowid AS at \
                 FROM part p JOIN message m ON m.id = p.message_id WHERE {READABLE} \
                 AND json_extract(p.data, '$.type') = 'text' ORDER BY p.rowid DESC LIMIT ?3)"
            ),
            params![session, PART, PARTS],
            |row| row.get(0),
        )?,
    };
    let mut page = Page {
        from: after as u64,
        to: after as u64,
        fresh: on.is_none(),
        ..Page::default()
    };
    // A text still written is read once it is whole; one cut off by the agent's end is as whole
    // as it will be once the agent says something else.
    let mut query = connection.prepare(&format!(
        "SELECT p.rowid, json_extract(m.data, '$.role'), json_extract(p.data, '$.type'), \
           CASE json_extract(p.data, '$.type') \
             WHEN 'text' THEN substr(json_extract(p.data, '$.text'), 1, 20000) \
             WHEN 'tool' THEN substr(json_extract(p.data, '$.tool'), 1, 200) END, \
           coalesce(json_extract(p.data, '$.time.end'), m.time_created), \
           json_extract(p.data, '$.time.end') IS NOT NULL \
             OR json_extract(m.data, '$.time.completed') IS NOT NULL \
             OR EXISTS (SELECT 1 FROM message n WHERE n.session_id = ?1 AND n.rowid > m.rowid \
               AND CASE WHEN json_valid(n.data) \
                   THEN json_extract(n.data, '$.role') = 'assistant' END), \
           coalesce(json_extract(p.data, '$.synthetic') = 1, 0) \
             OR coalesce(json_extract(p.data, '$.ignored') = 1, 0) \
             OR coalesce(json_extract(m.data, '$.summary') = 1, 0) \
         FROM part p JOIN message m ON m.id = p.message_id \
         WHERE {READABLE} AND p.rowid > ?3 ORDER BY p.rowid LIMIT ?4"
    ))?;
    let mut rows = query.query(params![session, PART, after, PARTS])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let role: Option<String> = row.get(1)?;
        let kind: Option<String> = row.get(2)?;
        let (role, kind) = (role.unwrap_or_default(), kind.unwrap_or_default());
        if kind == "text" && role == "assistant" && !row.get::<_, bool>(5)? {
            return Ok(page);
        }
        page.entries.extend(entry(row, &role, &kind)?);
        page.to = row.get::<_, i64>(0)? as u64;
        count += 1;
    }
    page.more = count == PARTS;
    Ok(page)
}

/// What a part says: `said` by the agent, a `tool` it used, or a message it was `told`.
fn entry(row: &Row<'_>, role: &str, kind: &str) -> rusqlite::Result<Option<Value>> {
    let how = match (kind, role) {
        ("text", "assistant") => "said",
        ("text", "user") => "told",
        ("tool", _) => "tool",
        _ => return Ok(None),
    };
    if row.get::<_, bool>(6)? {
        return Ok(None);
    }
    let text = row.get::<_, Option<String>>(3)?.unwrap_or_default();
    let text = clean(text.strip_prefix("vyne-board_").unwrap_or(&text));
    let at = row.get::<_, Option<f64>>(4)?.unwrap_or(0.0).max(0.0) as u64;
    Ok((!text.is_empty()).then(|| json!({"kind": how, "at_ms": at, "text": text})))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A database as OpenCode 1.19.6 makes it, as far as it is read.
    pub(crate) fn made(home: &Path) -> Connection {
        let folder = home.join(".local/share/opencode");
        fs::create_dir_all(&folder).unwrap();
        let made = Connection::open(folder.join("opencode.db")).unwrap();
        made.pragma_update(None, "journal_mode", "wal").unwrap();
        made.execute_batch(
            "CREATE TABLE IF NOT EXISTS session (id text PRIMARY KEY, parent_id text, \
               directory text NOT NULL, time_created integer NOT NULL);
             CREATE TABLE IF NOT EXISTS message (id text PRIMARY KEY, session_id text NOT NULL, \
               time_created integer NOT NULL, data text NOT NULL);
             CREATE TABLE IF NOT EXISTS part (id text PRIMARY KEY, message_id text NOT NULL, \
               session_id text NOT NULL, data text NOT NULL);",
        )
        .unwrap();
        made
    }

    pub(crate) fn begin(db: &Connection, session: &str, parent: Option<&str>, at: &Path, ms: i64) {
        db.execute(
            "INSERT INTO session VALUES (?1, ?2, ?3, ?4)",
            params![session, parent, at.to_string_lossy(), ms],
        )
        .unwrap();
    }

    /// Adds a message with its parts to a session.
    pub(crate) fn say(db: &Connection, session: &str, message: Value, parts: &[Value]) {
        let next = |table: &str| -> i64 {
            let count = format!("SELECT count(*) FROM {table}");
            db.query_row(&count, [], |row| row.get(0)).unwrap()
        };
        let id = format!("msg_{}", next("message"));
        db.execute(
            "INSERT INTO message VALUES (?1, ?2, 1000, ?3)",
            params![id, session, message.to_string()],
        )
        .unwrap();
        for part in parts {
            db.execute(
                "INSERT INTO part VALUES (?1, ?2, ?3, ?4)",
                params![
                    format!("prt_{}", next("part")),
                    id,
                    session,
                    part.to_string()
                ],
            )
            .unwrap();
        }
    }

    fn found(page: &Page) -> Vec<(&str, &str)> {
        page.entries
            .iter()
            .map(|e| (e["kind"].as_str().unwrap(), e["text"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn the_words_are_read_as_they_are_finished_and_nothing_secret_with_them() {
        let home = tempfile::tempdir().unwrap();
        let db = made(home.path());
        begin(&db, "ses_1", None, home.path(), 5);
        let text = |text: &str, end: Option<u64>| json!({"type": "text", "text": text, "time": {"start": 1, "end": end}});
        say(
            &db,
            "ses_1",
            json!({"role": "user"}),
            &[
                json!({"type": "text", "text": "keep it small"}),
                json!({"type": "text", "text": "a file's content", "synthetic": true}),
            ],
        );
        say(
            &db,
            "ses_1",
            json!({"role": "assistant"}),
            &[
                json!({"type": "step-start"}),
                json!({"type": "reasoning", "text": "secret thought"}),
                text("I look \u{1b}[31mfirst", Some(2000)),
                json!({"type": "tool", "tool": "bash", "state": {"status": "completed",
                       "input": {"command": "echo $KEY"}, "output": "sk-secret"}}),
                json!({"type": "tool", "tool": "vyne-board_wait_events", "state": {}}),
                text("half a", None),
            ],
        );
        say(
            &db,
            "ses_2",
            json!({"role": "user"}),
            &[json!({"type": "text", "text": "another's"})],
        );
        let reader = connect(&home.path().join(".local/share/opencode/opencode.db")).unwrap();
        let page = read(&reader, "ses_1", None).unwrap();
        assert_eq!(
            found(&page),
            [
                ("told", "keep it small"),
                ("said", "I look [31mfirst"),
                ("tool", "bash"),
                ("tool", "wait_events")
            ]
        );
        assert!(page.fresh && !page.more);
        assert_eq!(page.entries[1]["at_ms"], 2000);
        // Nothing new; then the text whole; then one its end cut off, once it speaks again.
        let again = read(&reader, "ses_1", Some(page.to)).unwrap();
        assert_eq!((found(&again), again.to), (vec![], page.to));
        let put = |id: &str, data: Value| {
            db.execute(
                "UPDATE part SET data = ?2 WHERE id = ?1",
                params![id, data.to_string()],
            )
            .unwrap();
        };
        put("prt_7", text("half and whole", Some(3000)));
        let page = read(&reader, "ses_1", Some(page.to)).unwrap();
        assert_eq!(found(&page), [("said", "half and whole")]);
        say(
            &db,
            "ses_1",
            json!({"role": "assistant"}),
            &[text("cut o", None)],
        );
        let cut = read(&reader, "ses_1", Some(page.to)).unwrap();
        assert_eq!(found(&cut), []);
        say(
            &db,
            "ses_1",
            json!({"role": "assistant"}),
            &[text("back", Some(9))],
        );
        let page = read(&reader, "ses_1", Some(cut.to)).unwrap();
        assert_eq!(found(&page), [("said", "cut o"), ("said", "back")]);
        // A place that is gone, or another session's, is read afresh.
        assert!(read(&reader, "ses_1", Some(9999)).unwrap().fresh);
        assert!(read(&reader, "ses_2", Some(page.to)).unwrap().fresh);
    }

    #[test]
    fn a_long_session_is_read_in_parts_and_damaged_or_huge_ones_passed_over() {
        let home = tempfile::tempdir().unwrap();
        let db = made(home.path());
        for at in 0..500 {
            let one = json!({"type": "text", "text": format!("m{at}"), "time": {"end": 1}});
            say(&db, "ses_1", json!({"role": "assistant"}), &[one]);
        }
        db.execute("UPDATE part SET data = 'not json' WHERE id = 'prt_450'", [])
            .unwrap();
        let huge = json!({"type": "text", "text": "x".repeat(5 << 20), "time": {"end": 1}});
        db.execute(
            "UPDATE part SET data = ?1 WHERE id = 'prt_451'",
            [huge.to_string()],
        )
        .unwrap();
        let first = read(&db, "ses_1", None).unwrap();
        assert_eq!(found(&first).len(), 200);
        assert_eq!(found(&first)[0].1, "m298");
        assert_eq!(found(&first)[199].1, "m499");
        // From its beginning, as after a long absence.
        let part = read(&db, "ses_1", Some(0)).unwrap();
        assert_eq!((found(&part).len(), part.more), (200, true));
    }

    #[test]
    fn a_run_reads_its_own_session_alone() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().canonicalize().unwrap().join("tree");
        fs::create_dir_all(&tree).unwrap();
        let mut run = crate::chat::tests::run_in(&tree);
        run.agent = "opencode".into();
        run.resume = None;
        run.started_ms = 100;
        let of = |run: &RunRow| open(run, Some(home.path())).map(|(_, session)| session);
        assert_eq!(of(&run), Err(NOT_YET), "no database");
        let db = made(home.path());
        begin(&db, "ses_old", None, &tree, 50);
        assert_eq!(of(&run), Err(NOT_YET), "only one from before it");
        begin(&db, "ses_own", None, &tree, 150);
        begin(&db, "ses_sub", Some("ses_own"), &tree, 160);
        begin(&db, "ses_far", None, home.path(), 170);
        assert_eq!(of(&run).as_deref(), Ok("ses_own"));
        run.resume = Some("ses_old".into());
        assert_eq!(of(&run).as_deref(), Ok("ses_old"));
        run.resume = Some("ses_far".into());
        assert_eq!(of(&run), Err(NOT_ITS));
        run.resume = Some("ses_gone".into());
        assert_eq!(of(&run), Err(NOT_YET));
        // Read once nobody has it open, it leaves nothing beside it.
        drop(db);
        run.resume = Some("ses_own".into());
        assert!(of(&run).is_ok());
        let files = fs::read_dir(home.path().join(".local/share/opencode")).unwrap();
        assert_eq!(files.count(), 1);
        // Another shape of it is said to be one.
        let db = made(home.path());
        db.execute_batch("ALTER TABLE session RENAME TO sessions")
            .unwrap();
        assert_eq!(of(&run), Err(UNKNOWN));
    }
}
