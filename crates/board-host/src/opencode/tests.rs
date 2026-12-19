use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

fn events(hooks: &[Hook]) -> Vec<&'static str> {
    hooks.iter().map(|(event, _)| *event).collect()
}

/// `ses_sub` is a subagent's of `ses_top`.
fn parent(id: &str) -> Option<String> {
    (id == "ses_sub").then(|| "ses_top".to_owned())
}

fn status(session: &str, kind: &str) -> Value {
    json!({"type": "session.status", "properties": {"sessionID": session, "status": {"type": kind}}})
}

fn asked(kind: &str, id: &str, session: &str) -> Value {
    json!({"type": format!("{kind}.asked"), "properties": {"id": id, "sessionID": session}})
}

fn answered(kind: &str, id: &str) -> Value {
    json!({"type": kind, "properties": {"sessionID": "ses_top", "requestID": id}})
}

#[test]
fn a_turn_its_questions_and_its_subagents_are_told_as_claude_codes_hooks_are() {
    let mut watch = Watch::default();
    let mut on = |event: Value| events(&watch.event(&event, &parent));
    assert_eq!(on(status("ses_top", "busy")), ["UserPromptSubmit"]);
    assert_eq!(
        on(status("ses_top", "retry")),
        [""; 0],
        "still the same turn"
    );
    assert_eq!(on(status("ses_sub", "busy")), [""; 0]);
    // A subagent's permission is asked on the same screen; two wait at once.
    assert_eq!(
        on(asked("permission", "per_1", "ses_sub")),
        ["PermissionRequest"]
    );
    assert_eq!(
        on(asked("question", "que_1", "ses_top")),
        ["PermissionRequest"]
    );
    assert_eq!(on(answered("permission.replied", "per_1")), [""; 0]);
    assert_eq!(on(answered("question.rejected", "que_1")), ["PreToolUse"]);
    assert_eq!(on(status("ses_sub", "idle")), [""; 0]);
    assert_eq!(on(status("ses_top", "idle")), ["Stop"]);
    let again = json!({"type": "session.idle", "properties": {"sessionID": "ses_top"}});
    assert_eq!(on(again), [""; 0]);
    // Stopped by the user at a permission: nobody answers that any more.
    on(status("ses_top", "busy"));
    on(asked("permission", "per_2", "ses_sub"));
    assert_eq!(on(status("ses_top", "idle")), ["Stop"]);
    // What is not known, or not its own kind of id, says nothing.
    assert_eq!(on(json!({"type": "new.kind"})), [""; 0]);
    assert_eq!(on(json!([1])), [""; 0]);
    assert_eq!(on(asked("permission", "per_3", "../../x")), [""; 0]);
}

#[test]
fn a_tool_is_told_once_by_its_name_and_what_it_was_for_and_not_what_it_printed() {
    let mut watch = Watch::default();
    let part = |call: &str, tool: &str, state: &str, input: Value| {
        json!({"type": "message.part.updated", "properties": {"part": {
            "type": "tool", "tool": tool, "callID": call, "sessionID": "ses_sub",
            "state": {"status": state, "input": input, "output": "sk-secret"}}}})
    };
    let bash = |state| {
        part(
            "c1",
            "bash",
            state,
            json!({"command": "cargo test", "x": "y"}),
        )
    };
    assert!(watch.event(&bash("running"), &parent).is_empty());
    let told = watch.event(&bash("completed"), &parent);
    assert_eq!(
        told,
        [(
            "PostToolUse",
            json!({"session_id": "ses_top", "tool_name": "Bash",
                   "tool_input": {"command": "cargo test"}})
        )]
    );
    assert!(watch.event(&bash("completed"), &parent).is_empty());
    // One that still waits has the last word.
    watch.event(&asked("permission", "per_1", "ses_top"), &parent);
    let edit = part(
        "c2",
        "edit",
        "error",
        json!({"filePath": "/p/a.rs", "newString": "secret"}),
    );
    let told = watch.event(&edit, &parent);
    assert_eq!(events(&told), ["PostToolUse", "PermissionRequest"]);
    assert_eq!(told[0].1["tool_input"], json!({"file_path": "/p/a.rs"}));
}

#[test]
fn what_waits_when_the_stream_begins_is_told() {
    let mut watch = Watch::default();
    let none = json!([]);
    let mut begin =
        |asks: Value, busy: Value| events(&watch.begin(&[asks, none.clone()], &busy, &parent));
    assert_eq!(
        begin(json!([]), json!({})),
        [""; 0],
        "it has no session yet"
    );
    assert_eq!(
        begin(
            json!([{"id": "per_1", "sessionID": "ses_top"}]),
            json!({"ses_top": {"type": "busy"}})
        ),
        ["PermissionRequest"]
    );
    assert_eq!(
        begin(json!([]), json!({"ses_top": {"type": "busy"}})),
        ["PreToolUse"]
    );
    // It ended its turn while the stream was lost.
    assert_eq!(begin(json!([]), json!({})), ["Stop"]);
    assert_eq!(begin(json!("?"), json!("?")), ["Stop"]);
}

#[test]
fn a_long_line_is_passed_over() {
    let text = format!("one\r\n{}\ntwo", "x".repeat(LINE + 10));
    let mut from = BufReader::new(text.as_bytes());
    let mut bytes = Vec::new();
    let mut found = Vec::new();
    while line(&mut from, &mut bytes).unwrap() {
        found.push(String::from_utf8(bytes.clone()).unwrap());
    }
    assert_eq!(found, ["one", "", "two"]);
}

#[test]
fn the_board_closed_for_a_while_is_told_how_the_agent_is_once_it_is_back() {
    let (hooks, waiting) = mpsc::channel();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let up = Arc::new(AtomicBool::new(false));
    let (theirs, there) = (heard.clone(), up.clone());
    for event in ["UserPromptSubmit", "PostToolUse", "Stop"] {
        hooks.send((event, json!({}))).unwrap();
    }
    let teller = thread::spawn(move || {
        tell(&waiting, Duration::from_millis(10), &|(event, _)| {
            let up = there.load(Ordering::SeqCst);
            if up {
                theirs.lock().unwrap().push(*event);
            }
            up
        });
    });
    thread::sleep(Duration::from_millis(100));
    up.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(5);
    while heard.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    drop(hooks);
    teller.join().unwrap();
    assert_eq!(*heard.lock().unwrap(), ["Stop"]);
}

/// A folder of this test's own with an `opencode` in it that says it is `version`.
fn stand_in(name: &str, version: &str) -> (PathBuf, Run) {
    let dir = std::env::temp_dir().join(format!("vyne-oc-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = dir.join("opencode");
    fs::write(&program, format!("#!/bin/sh\necho {version}\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let words = [
        "--session",
        "ses_1",
        "--model",
        "a/b/c",
        "--prompt",
        "go on",
    ];
    let run = Run {
        program: program.to_string_lossy().into_owned(),
        args: words.map(str::to_owned).to_vec(),
        cwd: dir.clone(),
        env: [(CONFIG.to_owned(), tools(&["/v"]).to_string())].into(),
        cols: 80,
        rows: 24,
        hook: vec!["--injected".to_owned()],
    };
    (dir, run)
}

#[test]
fn the_users_own_configuration_is_kept_and_only_the_boards_put_in() {
    let (dir, mut run) = stand_in("config", "1.19.6");
    let users = r#"{"model": "a/b", "provider": {"a": {"options": {"apiKey": "sk-1"}}},
                    "mcp": {"mine": {"type": "local"}, "vyne-board": {"old": true, "timeout": 5}}}"#;
    let before = run.env.clone();
    let ready = prepare(&mut run, Some(users));
    let given: BTreeMap<_, _> = ready.env.into_iter().collect();
    let config: Value = serde_json::from_str(&given[CONFIG]).unwrap();
    assert_eq!(config["provider"]["a"]["options"]["apiKey"], "sk-1");
    assert_eq!(config["mcp"]["mine"]["type"], "local");
    assert_eq!(config["mcp"]["vyne-board"]["command"], json!(["/v"]));
    assert_eq!(config["mcp"]["vyne-board"]["timeout"], 120_000);
    assert_eq!(run.env, before, "a key of the user's is not for run.json");
    // Not understood: the board's alone, and said so.
    let ready = prepare(&mut run, Some("{ // mine\n}"));
    assert!(ready.note.unwrap().contains("not plain JSON"));
    assert!(ready.env.iter().all(|(name, _)| name != CONFIG));
    // Any other agent is left alone.
    run.program = "claude".to_owned();
    assert!(prepare(&mut run, Some(users)).env.is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_server_is_asked_for_where_the_version_has_one_and_its_password_is_in_no_argument() {
    let (dir, mut run) = stand_in("new", "1.19.6");
    let ready = prepare(&mut run, None);
    let server = ready.server.unwrap();
    assert!(ready.note.is_none());
    assert_eq!(
        run.args[..4],
        [
            "--port",
            &server.address.port().to_string(),
            "--hostname",
            "127.0.0.1"
        ]
    );
    // Its prompt would be dropped with a session, so it is sent.
    assert_eq!(run.args[4..], ["--session", "ses_1", "--model", "a/b/c"]);
    let (session, body) = server.prompt.unwrap();
    assert_eq!(session, "ses_1");
    assert_eq!(body["parts"][0]["text"], "go on");
    assert_eq!(body["model"], json!({"providerID": "a", "modelID": "b/c"}));
    let given: BTreeMap<_, _> = ready.env.into_iter().collect();
    let password = &given["OPENCODE_SERVER_PASSWORD"];
    assert_eq!(password.len(), 32);
    assert!(!serde_json::to_string(&run).unwrap().contains(password));
    fs::remove_dir_all(dir).unwrap();

    // One with no such server starts as it would without Vyne, a new session with its prompt.
    for (name, version, why) in [
        ("old", "1.18.9", "1.18.9 is not a version"),
        ("two", "2.6.5", "2.6.5 is not a version"),
        ("odd", "'$(rm -rf /)'", "did not say its version"),
    ] {
        let (dir, mut run) = stand_in(name, version);
        let ready = prepare(&mut run, None);
        assert!(ready.server.is_none() && ready.env.is_empty());
        assert!(
            ready.note.as_deref().unwrap().contains(why),
            "{:?}",
            ready.note
        );
        assert_eq!(run.args, ["--model", "a/b/c", "--prompt", "go on"]);
        fs::remove_dir_all(dir).unwrap();
    }
}

/// A stand-in server: it answers each request with what `answer` gives for its first line, and
/// keeps the connection of `/event` open until the test ends.
fn serving(
    answer: impl Fn(&str) -> Option<String> + Send + 'static,
) -> (Server, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    thread::spawn(move || {
        let mut open = Vec::new();
        for mut stream in listener.incoming().flatten() {
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut length) = (String::new(), 0);
            from.read_line(&mut first).unwrap();
            loop {
                let mut head = String::new();
                from.read_line(&mut head).unwrap();
                if let Some(count) = head.strip_prefix("Content-Length: ") {
                    length = count.trim().parse().unwrap();
                }
                if head.trim().is_empty() {
                    break;
                }
                assert!(!head.starts_with("Authorization") || head.contains("Basic key"));
            }
            let mut body = vec![0; length];
            from.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            seen.lock().unwrap().push(format!("{}{body}", first.trim()));
            if let Some(answer) = answer(&first) {
                let _ = stream.write_all(answer.as_bytes());
            }
            if first.contains("/event") || answer(&first).is_none() {
                open.push(stream);
            }
        }
    });
    let server = Server {
        address,
        authorization: "Basic key".to_owned(),
        silence: Duration::from_millis(500),
        prompt: Some(("ses_top".to_owned(), json!({"parts": []}))),
    };
    (server, asked)
}

/// Follows `server` until `enough`, and gives what the board was told.
fn followed(
    name: &str,
    server: Server,
    enough: impl Fn(&Path, usize) -> bool,
) -> (PathBuf, Vec<Hook>) {
    let (dir, run) = stand_in(name, "1.19.6");
    let told = Arc::new(Mutex::new(Vec::new()));
    let theirs = told.clone();
    let deadline = Instant::now() + Duration::from_secs(20);
    let counted = told.clone();
    let there = dir.clone();
    // The stream blocks while nothing comes, so what ends the wait is looked at beside it.
    let follower = thread::spawn(move || {
        let gone = || Instant::now() > deadline;
        follow_with(
            server,
            &run,
            &there,
            &gone,
            Duration::from_millis(300),
            move |hook| {
                theirs.lock().unwrap().push(hook.clone());
                true
            },
        );
    });
    while !enough(&dir, counted.lock().unwrap().len()) {
        assert!(
            Instant::now() < deadline,
            "not enough: {:?}",
            told.lock().unwrap()
        );
        thread::sleep(Duration::from_millis(10));
    }
    drop(follower);
    let found = told.lock().unwrap().clone();
    (dir, found)
}

#[test]
fn its_server_is_followed_and_given_the_prompt_of_a_session_gone_on_with() {
    let (server, asked) = serving(|first| {
        let ok = "HTTP/1.1 200 OK\r\nX: y\r\n\r\n";
        Some(match first.split(' ').nth(1).unwrap() {
            "/event" => format!(
                "{ok}data: {}\n\ndata: {{bad\n\ndata: {}\n\n",
                json!({"type": "server.connected", "properties": {}}),
                super::tests::asked("permission", "per_1", "ses_top")
            ),
            "/session/status" => format!("{ok}{}", json!({"ses_top": {"type": "busy"}})),
            path if path.contains("prompt_async") => "HTTP/1.1 204 No Content\r\n\r\n".to_owned(),
            path if path.starts_with("/session/") => format!("{ok}{{}}"),
            _ => format!("{ok}[]"),
        })
    });
    let (dir, told) = followed("follow", server, |_, count| count >= 2);
    assert_eq!(events(&told), ["PreToolUse", "PermissionRequest"]);
    assert_eq!(told[1].1["session_id"], "ses_top");
    assert_eq!(told[1].1["cwd"], json!(dir.to_string_lossy()));
    let asked = asked.lock().unwrap();
    assert!(
        asked[0].contains("GET /event"),
        "the stream first: {asked:?}"
    );
    let sent = asked
        .iter()
        .filter(|line| line.contains("POST /session/ses_top/prompt_async"));
    assert_eq!(sent.count(), 1);
    assert!(!dir.join(NOTE).exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_server_that_is_missing_hangs_or_refuses_is_said_and_holds_up_nothing() {
    // Nobody listens there; one that never answers; one that takes no password; one that is
    // not HTTP.
    let gone = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let missing = Server {
        address: gone,
        authorization: String::new(),
        silence: SILENCE,
        prompt: None,
    };
    let (hung, _) = serving(|_| None);
    let (refusing, _) = serving(|_| Some("HTTP/1.1 401 Unauthorized\r\n\r\n".to_owned()));
    let (odd, _) = serving(|_| Some("hello\n\n".to_owned()));
    for (name, server) in [
        ("missing", missing),
        ("hung", hung),
        ("refusing", refusing),
        ("odd", odd),
    ] {
        let (dir, told) = followed(name, server, |dir, _| dir.join(NOTE).exists());
        assert!(told.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
