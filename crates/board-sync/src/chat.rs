//! The chat with a goal's master: what the master says, read from the file its agent writes
//! its conversation to, the messages between it and the user, and the goal's major actions.
//!
//! Claude Code and Codex append one line of JSON to that file for each whole block or message,
//! when it is finished: never word by word. Claude Code's lines carry the session and a
//! `message` whose `content` is blocks (`text`, `thinking`, `tool_use`, `tool_result`); Codex's
//! carry a `payload` (`message`, `reasoning`, `function_call` and so on) after a first line
//! that names the session. (Read from files on the owner's machine, 2026-12-19.)
//!
//! The file is the agent's, so nothing in it is trusted: it must be the run's own (under the
//! agent's own folder, named by the session the engine chose or a hook gave, begun in the run's
//! worktree), it is read in parts of at most [`PART`], and of all it holds only what the agent said and the
//! names of its tools leave here. Thinking, tools' input and output are never read out, and
//! nothing of it is stored.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use board_store::RunRow;
use serde_json::{Value, json};

/// The most bytes read at once, and so the longest line that is read.
const PART: u64 = 1 << 20;
/// How many parts back a first read looks for something said.
const PARTS_BACK: usize = 4;
/// The most characters of one thing said.
const SAID: usize = 16 * 1024;

/// A part of a transcript: its entries, from the line that begins at `from` to the end of the
/// last whole line, `to`, where the next read goes on.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Page {
    pub from: u64,
    pub to: u64,
    /// Whether there is more after `to` already.
    pub more: bool,
    /// Whether it is the end read afresh, and not what came after the last read.
    pub fresh: bool,
    pub entries: Vec<Value>,
}

/// Where an agent keeps its transcripts: its folder under `home`, or where its own variable
/// says when `home` is not given.
fn folder(agent: &str, home: Option<&Path>) -> Option<PathBuf> {
    let (variable, own, inside) = match agent {
        "claude-code" => ("CLAUDE_CONFIG_DIR", ".claude", "projects"),
        "codex" => ("CODEX_HOME", ".codex", "sessions"),
        _ => return None,
    };
    let root = match home {
        Some(home) => home.join(own),
        None => match std::env::var_os(variable) {
            Some(set) => PathBuf::from(set),
            None => PathBuf::from(std::env::var_os("HOME")?).join(own),
        },
    };
    Some(root.join(inside))
}

/// The run's transcript, opened, or why there is none to read, in words for the user.
pub(crate) fn open(run: &RunRow, home: Option<&Path>) -> Result<File, &'static str> {
    const NOT_ITS: &str = "its transcript is not where this run's would be";
    if run.host.is_some() {
        return Err("it runs on another machine");
    }
    let folder = folder(&run.agent, home).ok_or("this kind of agent has no transcript to read")?;
    let path = match (&run.transcript, &run.resume) {
        (Some(path), _) => PathBuf::from(path),
        (None, Some(session)) if run.agent == "claude-code" => {
            named(&folder, session).ok_or("it has not begun its transcript yet")?
        }
        // Codex names its session itself, and only a hook says which it is.
        _ if run.agent == "codex" => {
            return Err("Codex's words need Vyne's hooks");
        }
        _ => return Err("its session is not known"),
    };
    let session = run.resume.as_deref().unwrap_or_default();
    let folder = folder.canonicalize().map_err(|_| NOT_ITS)?;
    let path = path.canonicalize().map_err(|_| NOT_ITS)?;
    let stem = path.file_stem().and_then(|name| name.to_str());
    let named = !session.is_empty()
        && stem.is_some_and(|stem| stem == session || stem.ends_with(&format!("-{session}")));
    if !path.starts_with(&folder)
        || !named
        || path.extension().is_none_or(|kind| kind != "jsonl")
        || !fs::metadata(&path).is_ok_and(|about| about.is_file())
    {
        return Err(NOT_ITS);
    }
    let mut file = File::open(&path).map_err(|_| NOT_ITS)?;
    if !begun_in(&mut file, session, Path::new(&run.worktree)) {
        return Err(NOT_ITS);
    }
    Ok(file)
}

/// Claude Code's transcript of a session: a file of its name in the folder of the project, which
/// is looked for, not worked out (the folder's name is Claude Code's to choose).
fn named(folder: &Path, session: &str) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|project| project.path().join(format!("{session}.jsonl")))
        .find(|path| path.is_file())
}

/// Whether the first line that names a folder names one in `worktree`, in this session.
fn begun_in(file: &mut File, session: &str, worktree: &Path) -> bool {
    let Ok(worktree) = worktree.canonicalize() else {
        return false;
    };
    for line in BufReader::new(file.take(PART)).split(b'\n').flatten() {
        let Ok(line) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        let about = if line["payload"]["cwd"].is_string() {
            &line["payload"]
        } else {
            &line
        };
        if let Some(cwd) = about["cwd"].as_str() {
            let own = about["sessionId"].as_str().or(about["id"].as_str());
            return own == Some(session)
                && Path::new(cwd)
                    .canonicalize()
                    .is_ok_and(|cwd| cwd.starts_with(&worktree));
        }
    }
    false
}

/// Reads the transcript on from `from`, or its end when `from` is not given or is past it.
pub(crate) fn read(
    file: &mut (impl Read + Seek),
    session: &str,
    from: Option<u64>,
) -> std::io::Result<Page> {
    let length = file.seek(SeekFrom::End(0))?;
    if let Some(from) = from.filter(|from| *from <= length) {
        return part(file, session, from, (from + PART).min(length), length);
    }
    let mut page = part(file, session, length.saturating_sub(PART), length, length)?;
    for _ in 1..PARTS_BACK {
        if page.from == 0 || page.entries.iter().any(|entry| entry["kind"] == "said") {
            break;
        }
        page = before(file, session, page)?;
    }
    page.fresh = true;
    Ok(page)
}

/// `page` with the part before it put before it.
fn before(file: &mut (impl Read + Seek), session: &str, page: Page) -> std::io::Result<Page> {
    let mut earlier = part(
        file,
        session,
        page.from.saturating_sub(PART),
        page.from,
        page.from,
    )?;
    earlier.entries.extend(page.entries);
    Ok(Page {
        to: page.to,
        more: page.more,
        ..earlier
    })
}

/// The entries of the whole lines between two places of the file.
fn part(
    file: &mut (impl Read + Seek),
    session: &str,
    from: u64,
    end: u64,
    length: u64,
) -> std::io::Result<Page> {
    // The byte before says whether `from` is where a line begins.
    file.seek(SeekFrom::Start(from.saturating_sub(1)))?;
    let mut bytes = Vec::new();
    file.take(end - from.saturating_sub(1))
        .read_to_end(&mut bytes)?;
    let mut begins = from;
    let mut rest = bytes.as_slice();
    if from > 0 {
        let (one, after) = rest.split_at(rest.len().min(1));
        rest = after;
        if one != b"\n" {
            // Inside a line: it is left out.
            match rest.iter().position(|byte| *byte == b'\n') {
                Some(at) => {
                    begins += at as u64 + 1;
                    rest = &rest[at + 1..];
                }
                // Nothing but a part of one long line: past it, unless it is still written.
                None => {
                    let to = if end - from >= PART { end } else { from };
                    return Ok(Page {
                        from,
                        to,
                        more: to < length && to > from,
                        ..Page::default()
                    });
                }
            }
        }
    }
    let Some(last) = rest.iter().rposition(|byte| *byte == b'\n') else {
        // A line not finished yet, which the next read takes whole, or one too long to take.
        let long = rest.len() as u64 >= PART;
        return Ok(Page {
            // Nothing but the end of a long line: what is before it is read from here.
            from: if rest.is_empty() { from } else { begins },
            to: if long { end } else { begins },
            more: long && end < length,
            ..Page::default()
        });
    };
    let mut entries = Vec::new();
    for line in rest[..last].split(|byte| *byte == b'\n') {
        if let Ok(line) = serde_json::from_slice::<Value>(line) {
            entry(&line, session, &mut entries);
        }
    }
    let to = begins + last as u64 + 1;
    Ok(Page {
        from: begins,
        to,
        more: to < length && end < length,
        entries,
        fresh: false,
    })
}

/// What a line says, if it is one that says something: `said` by the agent, a `tool` it used
/// (its name alone), or a message it was `told`. Any other kind of line is nothing.
fn entry(line: &Value, session: &str, into: &mut Vec<Value>) {
    let at = line["timestamp"].as_str().and_then(at_ms).unwrap_or(0);
    let mut put = |kind: &str, text: &str| {
        let text = clean(text);
        if !text.is_empty() {
            into.push(json!({"kind": kind, "at_ms": at, "text": text}));
        }
    };
    // What the agent's own program puts in as the user's is in tags.
    let typed = |text: &str| !text.trim_start().starts_with('<');
    if line["type"] == "response_item" {
        let item = &line["payload"];
        match item["type"].as_str() {
            Some("message") => {
                for text in texts(&item["content"]) {
                    match item["role"].as_str() {
                        Some("assistant") => put("said", text),
                        Some("user") if typed(text) => put("told", text),
                        _ => {}
                    }
                }
            }
            Some("function_call" | "custom_tool_call") => {
                put("tool", item["name"].as_str().unwrap_or_default());
            }
            _ => {}
        }
        return;
    }
    if line["sessionId"] != session || line["isSidechain"] == true || line["isMeta"] == true {
        return;
    }
    match line["type"].as_str() {
        Some("assistant") => {
            for block in line["message"]["content"].as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("text") => put("said", block["text"].as_str().unwrap_or_default()),
                    Some("tool_use") => put("tool", block["name"].as_str().unwrap_or_default()),
                    _ => {}
                }
            }
        }
        Some("user") if line["isCompactSummary"] != true => {
            for text in texts(&line["message"]["content"]) {
                if typed(text) {
                    put("told", text);
                }
            }
        }
        // Typed while it worked: it is told at its next step.
        Some("attachment")
            if line["attachment"]["type"] == "queued_command"
                && line["attachment"]["commandMode"] == "prompt" =>
        {
            for text in texts(&line["attachment"]["prompt"]) {
                if typed(text) {
                    put("told", text);
                }
            }
        }
        _ => {}
    }
}

/// The texts of a message's content, which is a text or a list of blocks.
fn texts(content: &Value) -> Vec<&str> {
    match content {
        Value::String(text) => vec![text],
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| {
                matches!(
                    block["type"].as_str(),
                    Some("text" | "input_text" | "output_text")
                )
            })
            .filter_map(|block| block["text"].as_str())
            .collect(),
        _ => Vec::new(),
    }
}

/// Text that is only text: no control characters, none that turn the line's direction, tabs as
/// spaces, and no longer than [`SAID`].
pub(crate) fn clean(text: &str) -> String {
    let mut out = String::new();
    for (at, c) in text.trim().chars().enumerate() {
        if at >= SAID {
            out.push_str("… (the rest is in its terminal: o)");
            break;
        }
        match c {
            '\t' => out.push_str("    "),
            '\n' => out.push(c),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// `2026-12-19T08:30:01.250Z` in ms since 1970.
fn at_ms(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<u64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if year < 1970 || !(1..=12).contains(&month) {
        return None;
    }
    // Days from the civil date, the year begun in March so that a leap day ends it.
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days =
        (365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day).checked_sub(719_469)?;
    let ms = number(20..23).unwrap_or(0);
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + ms)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use board_core::CardId;
    use board_store::RunState;

    use super::*;

    /// A live master's run in `tree`.
    pub(crate) fn run_in(tree: &Path) -> RunRow {
        RunRow {
            id: 1,
            node: CardId(1),
            role: "master".into(),
            cursor: None,
            agent: "claude-code".into(),
            model: None,
            host: None,
            dir: String::new(),
            worktree: tree.to_string_lossy().into_owned(),
            state: RunState::Running,
            host_pid: None,
            agent_pid: None,
            agent_started: None,
            resume: Some("s1".into()),
            exit_code: None,
            exit_signal: None,
            started_ms: 1,
            ended_ms: None,
            session: None,
            report: None,
            report_ms: None,
            hook: None,
            hook_ms: None,
            output_ms: None,
            paused_ms: None,
            transcript: None,
            remote: None,
        }
    }

    fn said(text: &str) -> String {
        json!({"type": "assistant", "sessionId": "s1", "timestamp": "2026-12-19T08:30:01.250Z",
               "message": {"content": [{"type": "text", "text": text}]}})
        .to_string()
            + "\n"
    }

    fn texts_of(page: &Page) -> Vec<&str> {
        page.entries
            .iter()
            .map(|entry| entry["text"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn a_time_is_read_as_the_transcripts_write_it() {
        assert_eq!(at_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(at_ms("2024-02-29T12:00:00.500Z"), Some(1_709_208_000_500));
        assert_eq!(at_ms("2026-12-19T00:00:00Z"), Some(1_797_638_400_000));
        assert_eq!(at_ms("soon"), None);
    }

    #[test]
    fn only_new_whole_lines_are_read_and_a_partial_last_line_waits() {
        let first = said("one");
        let second = said("two");
        let (half, rest) = second.split_at(40);
        let mut file = Cursor::new(format!("{first}{half}").into_bytes());
        let page = read(&mut file, "s1", None).unwrap();
        assert_eq!(texts_of(&page), ["one"]);
        assert_eq!(page.to, first.len() as u64);
        assert!(!page.more, "a line still written is not more to read");
        // Nothing new, then the line whole.
        let again = read(&mut file, "s1", Some(page.to)).unwrap();
        assert_eq!((again.to, again.entries.len()), (page.to, 0));
        file.get_mut().extend_from_slice(rest.as_bytes());
        let page = read(&mut file, "s1", Some(page.to)).unwrap();
        assert_eq!(texts_of(&page), ["two"]);
        // A file shorter than where the last read ended is read afresh.
        let mut file = Cursor::new(first.into_bytes());
        assert_eq!(
            texts_of(&read(&mut file, "s1", Some(9999)).unwrap()),
            ["one"]
        );
    }

    #[test]
    fn unknown_lines_thinking_tools_output_and_other_sessions_are_left_out() {
        let lines = [
            "not json".to_owned(),
            json!({"type": "brand-new", "sessionId": "s1", "text": "x"}).to_string(),
            json!({"type": "assistant", "sessionId": "s1", "message": {"content": [
                {"type": "thinking", "thinking": "secret thought"},
                {"type": "tool_use", "id": "t", "name": "Bash", "input": {"command": "echo $KEY"}}]}})
            .to_string(),
            json!({"type": "user", "sessionId": "s1", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t", "content": "sk-secret"}]}})
            .to_string(),
            json!({"type": "user", "sessionId": "s1", "message": {"content": "<system-reminder>x"}})
                .to_string(),
            json!({"type": "user", "sessionId": "s1", "message": {"content": "keep it small"}})
                .to_string(),
            json!({"type": "assistant", "sessionId": "s2", "message": {"content": [
                {"type": "text", "text": "another session"}]}})
            .to_string(),
            json!({"type": "assistant", "sessionId": "s1", "isSidechain": true, "message": {"content": [
                {"type": "text", "text": "a subagent"}]}})
            .to_string(),
            said("red\u{1b}[31m\u{202e}").trim_end().to_owned(),
        ];
        let mut file = Cursor::new((lines.join("\n") + "\n").into_bytes());
        let page = read(&mut file, "s1", None).unwrap();
        let found: Vec<(&str, &str)> = page
            .entries
            .iter()
            .map(|e| (e["kind"].as_str().unwrap(), e["text"].as_str().unwrap()))
            .collect();
        assert_eq!(
            found,
            [
                ("tool", "Bash"),
                ("told", "keep it small"),
                ("said", "red[31m")
            ]
        );
    }

    #[test]
    fn a_codex_transcript_reads_the_same() {
        let item =
            |payload: Value| json!({"type": "response_item", "payload": payload}).to_string();
        let lines = [
            item(json!({"type": "reasoning", "encrypted_content": "x"})),
            item(json!({"type": "message", "role": "user",
                        "content": [{"type": "input_text", "text": "go"}]})),
            item(json!({"type": "function_call", "name": "shell", "arguments": "{}"})),
            item(json!({"type": "function_call_output", "output": "secret"})),
            item(json!({"type": "message", "role": "assistant",
                        "content": [{"type": "output_text", "text": "done"}]})),
        ];
        let mut file = Cursor::new((lines.join("\n") + "\n").into_bytes());
        let page = read(&mut file, "c1", None).unwrap();
        assert_eq!(texts_of(&page), ["go", "shell", "done"]);
    }

    #[test]
    fn a_huge_line_is_passed_over_in_bounded_reads() {
        let start = said("before");
        let huge = said(&"x".repeat(3 * PART as usize));
        let mut file = Cursor::new(format!("{start}{huge}{}", said("after")).into_bytes());
        let mut at = start.len() as u64;
        let mut found = Vec::new();
        for _ in 0..10 {
            let page = read(&mut file, "s1", Some(at)).unwrap();
            assert!(page.to - at <= PART, "a read is bounded");
            found.extend(page.entries);
            at = page.to;
            if !page.more {
                break;
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["text"], "after");
        // Read afresh, the end is found too, and a huge line at the end does not hide what
        // was said before it.
        let page = read(&mut file, "s1", None).unwrap();
        assert_eq!(texts_of(&page), ["after"]);
        let two = json!({"type": "blob", "sessionId": "s1", "x": "y".repeat(2 * PART as usize)});
        let mut file = Cursor::new(format!("{start}{two}\n").into_bytes());
        assert_eq!(texts_of(&read(&mut file, "s1", None).unwrap()), ["before"]);
    }

    #[test]
    fn only_the_runs_own_transcript_is_opened() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().join("tree");
        let projects = home.path().join(".claude/projects/p");
        fs::create_dir_all(&tree).unwrap();
        fs::create_dir_all(&projects).unwrap();
        let begin = |cwd: &Path, session: &str| {
            json!({"type": "user", "sessionId": session, "cwd": cwd}).to_string() + "\n"
        };
        let mut run = run_in(&tree);
        let mut try_path = |path: &Path| {
            run.transcript = Some(path.to_string_lossy().into_owned());
            open(&run, Some(home.path())).is_ok()
        };
        let own = projects.join("s1.jsonl");
        fs::write(&own, begin(&tree, "s1")).unwrap();
        assert!(try_path(&own));
        // Another session's file, one outside the agent's folder, one a link or `..` leads
        // out to, one that says it is another's, and one begun in another folder.
        fs::write(projects.join("s2.jsonl"), begin(&tree, "s2")).unwrap();
        assert!(!try_path(&projects.join("s2.jsonl")));
        let outside = home.path().join("s1.jsonl");
        fs::write(&outside, begin(&tree, "s1")).unwrap();
        assert!(!try_path(&outside));
        assert!(!try_path(&projects.join("../../../s1.jsonl")));
        fs::remove_file(&own).unwrap();
        std::os::unix::fs::symlink(&outside, &own).unwrap();
        assert!(!try_path(&own));
        fs::remove_file(&own).unwrap();
        fs::write(&own, begin(&tree, "s2")).unwrap();
        assert!(!try_path(&own));
        fs::write(&own, begin(home.path(), "s1")).unwrap();
        assert!(!try_path(&own));
    }
}
