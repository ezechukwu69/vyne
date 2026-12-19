//! Table-driven tests of claims, leases and the guardrails, over an in-memory store with
//! a clock the test moves.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

struct Rig {
    engine: Engine,
    time: Arc<AtomicU64>,
}

impl Rig {
    fn new() -> Self {
        Self::with(None)
    }

    fn with(registry: Option<Arc<dyn ProjectRegistry>>) -> Self {
        let time = Arc::new(AtomicU64::new(1_000));
        let clock = Arc::clone(&time);
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            registry,
            Arc::new(move || clock.load(Ordering::SeqCst)),
            Timing {
                lease_ms: 1_000,
                session_ms: 1_000,
            },
        );
        Self { engine, time }
    }

    fn advance(&self, ms: u64) {
        self.time.fetch_add(ms, Ordering::SeqCst);
    }

    fn call(&self, tool: &str, args: Value) -> std::result::Result<Value, String> {
        self.engine.call(tool, args)
    }

    fn ok(&self, tool: &str, args: Value) -> Value {
        self.call(tool, args)
            .unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    fn session(&self, agent: &str) -> i64 {
        let started = self.ok(
            "sync_start",
            json!({ "agent": agent, "cwd": "/p", "project": "/p" }),
        );
        started["session_id"].as_i64().unwrap()
    }

    fn card(&self, assignee: Option<&str>) -> i64 {
        let made = self.ok(
            "board.add_card",
            json!({"deliverable": "g",  "project": "/p", "title": "t", "assignee": assignee }),
        );
        made["card"]["id"].as_i64().unwrap()
    }

    fn status(&self, card: i64) -> String {
        let said = self.ok("board.card", json!({ "card_id": card }));
        said["card"]["status"].as_str().unwrap().to_owned()
    }
}

#[test]
fn every_card_is_of_a_goal_which_is_made_when_it_is_not_there() {
    let rig = Rig::new();
    let why = rig
        .call("board.add_card", json!({"project": "/p", "title": "loose"}))
        .unwrap_err();
    assert!(why.contains("name its goal"), "{why}");
    rig.ok(
        "board.add_card",
        json!({"project": "/p", "title": "t", "deliverable": "export"}),
    );
    rig.ok(
        "board.add_card",
        json!({"project": "/p", "title": "u", "deliverable": "export"}),
    );
    let goals = rig.ok("board.deliverables", json!({"project": "/p"}));
    let slugs: Vec<&str> = goals["deliverables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|goal| goal["slug"].as_str().unwrap())
        .collect();
    assert_eq!(slugs, ["export"], "{goals}");
}

#[test]
fn claude_codes_hooks_start_a_session_and_report_the_holders_tool_uses_as_steps() {
    let rig = Rig::new();
    let hook = |event: &str, extra: Value| {
        let mut payload = json!({ "session_id": "abc", "cwd": "/p", "hook_event_name": event });
        payload
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        rig.ok("board.hook", json!({ "event": event, "payload": payload }));
    };
    let count = || {
        rig.ok("board.sessions", json!({}))["sessions"]
            .as_array()
            .unwrap()
            .len()
    };
    hook("SessionStart", json!({}));
    assert_eq!(count(), 1);
    // A second hook of the same directory is the same session.
    hook("Stop", json!({}));
    assert_eq!(count(), 1);

    // The agent's MCP session of that directory is the holder; the hook finds it.
    let started = rig.ok(
        "sync_start",
        json!({ "agent": "claude-code", "cwd": "/p", "project": "/p" }),
    );
    let session = started["session_id"].as_i64().unwrap();
    let card = rig.card(Some("claude-code"));
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    hook(
        "PostToolUse",
        json!({ "tool_name": "Read", "tool_input": {} }),
    );
    hook(
        "PostToolUse",
        json!({ "tool_name": "Edit", "tool_input": { "file_path": "src/a.rs" } }),
    );
    let detail = rig.ok("board.card", json!({ "card_id": card }));
    let steps = detail["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "{detail}");
    assert_eq!(steps[0]["title"], "Edit src/a.rs");
}

#[test]
fn an_agent_claims_works_and_completes_a_card() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    assert_eq!(rig.status(card), "assigned");

    let offered = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(offered["cards"][0]["id"], card);

    rig.ok(
        "claim",
        json!({ "session_id": session, "card_id": card, "files": ["src/a.rs"] }),
    );
    assert_eq!(rig.status(card), "claimed");
    rig.ok(
        "report_step",
        json!({ "session_id": session, "card_id": card, "title": "edit", "kind": "edit" }),
    );
    rig.ok(
        "complete_card",
        json!({ "session_id": session, "card_id": card, "summary": "done" }),
    );
    assert_eq!(rig.status(card), "completed");
    let detail = rig.ok("board.card", json!({ "card_id": card }));
    assert_eq!(detail["steps"].as_array().unwrap().len(), 2);
    assert!(detail["card"]["claim"].is_null());
}

#[test]
fn a_question_goes_to_the_user_and_the_answer_comes_back_to_the_holder() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    rig.ok(
        "ask_user",
        json!({ "session_id": session, "card_id": card, "question": "which one?" }),
    );
    assert_eq!(rig.status(card), "needs_you");
    let status = board_ipc::Engine::status(&rig.engine);
    assert_eq!((status.sessions, status.needs_you), (1, 1));

    rig.ok(
        "board.answer",
        json!({ "card_id": card, "answer": "the first" }),
    );
    assert_eq!(rig.status(card), "claimed");
    let again = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(again["answers"][0]["answer"], "the first");
}

#[test]
fn what_a_session_may_not_do_is_refused_and_changes_nothing() {
    // (what is tried, the words the refusal has)
    let rig = Rig::new();
    let mine = rig.session("claude");
    let other = rig.session("claude");
    let foreign = rig.session("codex");
    let card = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": mine, "card_id": card }));
    let long = "x".repeat(TITLE + 1);

    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "claim",
            json!({"session_id": other, "card_id": card}),
            "held",
        ),
        (
            "complete_card",
            json!({"session_id": other, "card_id": card}),
            "does not hold",
        ),
        (
            "release",
            json!({"session_id": other, "card_id": card}),
            "does not hold",
        ),
        (
            "report_step",
            json!({"session_id": other, "card_id": card, "title": "t", "kind": "edit"}),
            "does not hold",
        ),
        (
            "claim",
            json!({"session_id": foreign, "card_id": card}),
            "assigned to",
        ),
        (
            "claim",
            json!({"session_id": 999, "card_id": card}),
            "sync_start",
        ),
        (
            "claim",
            json!({"session_id": mine, "card_id": 999}),
            "no card",
        ),
        (
            "report_step",
            json!({"session_id": mine, "card_id": card, "title": long, "kind": "edit"}),
            "longer than",
        ),
        (
            "report_step",
            json!({"session_id": mine, "card_id": card, "title": "  ", "kind": "edit"}),
            "empty",
        ),
        (
            "report_step",
            json!({"session_id": mine, "card_id": card, "title": "t", "kind": "dance"}),
            "bad arguments",
        ),
        ("nothing", json!({}), "no tool"),
        (
            "board.answer",
            json!({"card_id": card, "answer": "a"}),
            "cannot take",
        ),
        ("board.retry", json!({"card_id": card}), "cannot take"),
        (
            "attach_screenshot",
            json!({"session_id": mine, "card_id": card, "path": "nope.png"}),
            "exists",
        ),
    ];
    for (tool, args, words) in cases {
        let said = rig.call(tool, args.clone()).unwrap_err();
        assert!(said.contains(words), "{tool} {args}: {said}");
    }
    // Paths that leave the project, or are not paths of it.
    let second = rig.card(Some("claude"));
    for bad in ["/etc/passwd", "../x", "a/../../x", "", "a\\b"] {
        let said = rig
            .call(
                "claim",
                json!({"session_id": other, "card_id": second, "files": [bad]}),
            )
            .unwrap_err();
        assert!(said.contains("not a path inside"), "{bad:?}: {said}");
    }
    assert_eq!(rig.status(card), "claimed");
    assert_eq!(rig.status(second), "assigned");
}

#[test]
fn a_card_of_another_project_is_not_touched_by_a_session() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let made = rig.ok(
        "board.add_card",
        json!({"deliverable": "g",  "project": "/q", "title": "t", "assignee": "claude" }),
    );
    let card = made["card"]["id"].as_i64().unwrap();
    let said = rig
        .call("claim", json!({ "session_id": session, "card_id": card }))
        .unwrap_err();
    assert!(said.contains("another project"), "{said}");
}

#[test]
fn a_claim_whose_agent_runs_under_a_host_does_not_lapse() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    let run = rig
        .engine
        .lock()
        .transaction(|tx| {
            tx.new_run(&board_store::NewRun {
                node: CardId(card),
                role: "worker".to_owned(),
                agent: "claude".to_owned(),
                model: None,
                dir: "/runs/1".to_owned(),
                worktree: "/p".to_owned(),
                started_ms: 1_000,
                host: None,
            })
        })
        .unwrap();
    rig.advance(5_000);
    assert_eq!(
        rig.status(card),
        "claimed",
        "the host's life holds the claim"
    );

    rig.engine
        .lock()
        .transaction(|tx| {
            tx.set_run_state(run, board_store::RunState::Lost, 6_000, None)
                .map(drop)
        })
        .unwrap();
    assert_eq!(
        rig.status(card),
        "assigned",
        "with the run gone, the lease lapses"
    );
}

#[test]
fn a_silent_holder_loses_its_card_and_a_heartbeat_keeps_it() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));

    rig.advance(900);
    rig.ok("board.heartbeat", json!({ "session_id": session }));
    rig.advance(900);
    assert_eq!(
        rig.status(card),
        "claimed",
        "the heartbeat extended the lease"
    );

    rig.advance(1_100);
    assert_eq!(
        rig.status(card),
        "assigned",
        "no heartbeat: the lease lapsed"
    );
    let said = rig
        .call(
            "complete_card",
            json!({ "session_id": session, "card_id": card }),
        )
        .unwrap_err();
    assert!(said.contains("went quiet"), "{said}");
    assert_eq!(board_ipc::Engine::status(&rig.engine).sessions, 0);

    // Another session of the kind picks it up.
    let next = rig.session("claude");
    rig.ok("claim", json!({ "session_id": next, "card_id": card }));
    assert_eq!(rig.status(card), "claimed");
}

#[test]
fn ending_a_session_frees_what_it_held_even_while_asking() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let (held, asking) = (rig.card(Some("claude")), rig.card(Some("claude")));
    for card in [held, asking] {
        rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    }
    rig.ok(
        "ask_user",
        json!({ "session_id": session, "card_id": asking, "question": "?" }),
    );
    rig.ok("board.end_session", json!({ "session_id": session }));
    assert_eq!(rig.status(held), "assigned");
    assert_eq!(rig.status(asking), "assigned");
    assert_eq!(board_ipc::Engine::status(&rig.engine).needs_you, 0);
}

#[test]
fn overlapping_files_are_flagged_not_refused() {
    let rig = Rig::new();
    let (a, b) = (rig.session("claude"), rig.session("claude"));
    let (first, second) = (rig.card(Some("claude")), rig.card(Some("claude")));
    rig.ok(
        "claim",
        json!({ "session_id": a, "card_id": first, "files": ["src"] }),
    );
    let claimed = rig.ok(
        "claim",
        json!({ "session_id": b, "card_id": second, "files": ["src/lib.rs", "docs/a.md"] }),
    );
    assert_eq!(claimed["overlaps"][0]["card_id"], first);
    assert_eq!(claimed["overlaps"][0]["files"], json!(["src/lib.rs"]));
}

#[test]
fn pausing_stops_the_agents_and_not_the_user() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    rig.ok(
        "board.set_setting",
        json!({ "key": "paused", "value": "true" }),
    );
    assert!(board_ipc::Engine::status(&rig.engine).paused);
    let said = rig
        .call("claim", json!({ "session_id": session, "card_id": card }))
        .unwrap_err();
    assert!(said.contains("paused"), "{said}");
    rig.ok("board.heartbeat", json!({ "session_id": session }));
    rig.ok(
        "board.set_setting",
        json!({ "key": "paused", "value": "false" }),
    );
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    assert!(
        rig.call("board.set_setting", json!({ "key": "rm", "value": "true" }))
            .is_err()
    );
}

#[test]
fn knowledge_is_recorded_and_found_by_the_next_session() {
    let rig = Rig::new();
    let first = rig.session("claude");
    rig.ok(
        "record_knowledge",
        json!({
            "session_id": first, "kind": "decision",
            "title": "Use SQLite", "body": "One file, with full text search",
        }),
    );
    let second = rig.ok(
        "sync_start",
        json!({ "agent": "codex", "cwd": "/p", "project": "/p" }),
    );
    assert_eq!(second["context"]["knowledge"][0]["title"], "Use SQLite");
    let found = rig.ok(
        "search_knowledge",
        json!({ "session_id": second["session_id"], "query": "full tex" }),
    );
    assert_eq!(found["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn a_superseding_entry_replaces_the_old_one_for_search_and_the_next_session() {
    let rig = Rig::new();
    let first = rig.session("claude");
    let old = rig.ok(
        "record_knowledge",
        json!({ "session_id": first, "kind": "known_issue", "title": "Slow", "body": "starts slowly" }),
    )["id"]
        .as_i64()
        .unwrap();
    let other = rig.ok(
        "record_knowledge",
        json!({ "session_id": first, "kind": "decision", "title": "Keep", "body": "stays" }),
    )["id"]
        .as_i64()
        .unwrap();
    rig.ok(
        "record_knowledge",
        json!({
            "session_id": first, "kind": "implemented_feature", "title": "Fast start",
            "body": "starts quickly", "supersedes": old,
        }),
    );
    // A closed entry cannot be replaced twice, and an unknown one is refused.
    for gone in [old, 999] {
        let refused = rig.call(
            "record_knowledge",
            json!({ "session_id": first, "kind": "decision", "title": "x", "body": "y", "supersedes": gone }),
        );
        assert!(refused.is_err(), "{gone}");
    }
    let second = rig.ok(
        "sync_start",
        json!({ "agent": "codex", "cwd": "/p", "project": "/p" }),
    );
    let titles: Vec<_> = second["context"]["knowledge"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["title"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(titles, ["Keep", "Fast start"], "{other}");
    let found = rig.ok(
        "search_knowledge",
        json!({ "session_id": second["session_id"], "query": "slowly" }),
    );
    assert!(found["entries"].as_array().unwrap().is_empty());
}

#[test]
fn entries_linked_to_the_held_files_come_first_in_the_context() {
    let rig = Rig::new();
    let session = rig.session("claude");
    for (kind, title, files) in [
        ("module_note", "Parser", json!(["src/parse.rs"])),
        ("convention", "Tabs", json!([])),
    ] {
        rig.ok(
            "record_knowledge",
            json!({ "session_id": session, "kind": kind, "title": title, "body": "b", "files": files }),
        );
    }
    let card = rig.card(Some("claude"));
    rig.ok(
        "claim",
        json!({ "session_id": session, "card_id": card, "files": ["src/parse.rs"] }),
    );
    let context = rig.ok("get_context", json!({ "session_id": session }));
    let titles: Vec<_> = context["knowledge"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Parser", "Tabs"]);
}

#[test]
fn every_change_of_state_is_in_the_event_log() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    rig.ok(
        "complete_card",
        json!({ "session_id": session, "card_id": card }),
    );
    let store = rig.engine.lock();
    let kinds: Vec<String> = store
        .read()
        .events(0, 100)
        .unwrap()
        .into_iter()
        .map(|event| event.2)
        .collect();
    assert_eq!(
        kinds,
        [
            "session.started",
            "deliverable.created",
            "card.created",
            "card.assigned",
            "card.claimed",
            "card.completed"
        ]
    );
}

#[test]
fn remotes_are_kept_replaced_and_removed() {
    let rig = Rig::new();
    let remote =
        |port| json!({ "remote": { "name": "box", "host": "example.test", "port": port } });
    rig.ok("board.set_remote", remote(22));
    rig.ok("board.set_remote", remote(2222));
    let all = rig.ok("board.remotes", json!({}));
    assert_eq!(all["remotes"].as_array().unwrap().len(), 1);
    assert_eq!(all["remotes"][0]["port"], 2222);
    assert!(
        rig.call(
            "board.set_remote",
            json!({ "remote": { "name": "x", "host": "-oProxyCommand=evil" } })
        )
        .is_err()
    );
    rig.ok("board.remove_remote", json!({ "name": "box" }));
    assert!(
        rig.call("board.remove_remote", json!({ "name": "box" }))
            .is_err()
    );
}

#[test]
fn the_user_cancels_a_card_whoever_holds_it_and_may_retry_it() {
    let rig = Rig::new();
    let session = rig.session("claude");
    let card = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    rig.ok(
        "ask_user",
        json!({ "session_id": session, "card_id": card, "question": "which?" }),
    );
    rig.ok("board.cancel", json!({ "card_id": card }));
    assert_eq!(rig.status(card), "failed");
    // The holder no longer holds it.
    assert!(
        rig.call(
            "report_step",
            json!({ "session_id": session, "card_id": card, "title": "t", "kind": "edit" })
        )
        .is_err()
    );
    rig.ok("board.retry", json!({ "card_id": card }));
    assert_eq!(rig.status(card), "queued");
    // A finished card cannot be cancelled.
    let done = rig.card(Some("claude"));
    rig.ok("claim", json!({ "session_id": session, "card_id": done }));
    rig.ok(
        "complete_card",
        json!({ "session_id": session, "card_id": done }),
    );
    assert!(
        rig.call("board.cancel", json!({ "card_id": done }))
            .is_err()
    );
}

#[test]
fn a_window_sees_that_something_changed_and_lists_a_projects_knowledge() {
    let rig = Rig::new();
    let first = rig.ok("board.changes", json!({ "after": 0 }))["seq"]
        .as_i64()
        .unwrap();
    rig.card(None);
    let second = rig.ok("board.changes", json!({ "after": first }));
    assert!(second["seq"].as_i64().unwrap() > first);
    assert_eq!(
        rig.ok("board.changes", json!({ "after": second["seq"] }))["seq"],
        second["seq"]
    );
    let session = rig.session("claude");
    rig.ok(
        "record_knowledge",
        json!({ "session_id": session, "kind": "decision", "title": "Use SQLite", "body": "One file" }),
    );
    let all = rig.ok("board.knowledge", json!({ "project": "/p" }));
    assert_eq!(all["knowledge"].as_array().unwrap().len(), 1);
    let none = rig.ok(
        "board.knowledge",
        json!({ "project": "/p", "query": "nothing" }),
    );
    assert!(none["knowledge"].as_array().unwrap().is_empty());
}

#[test]
fn the_http_port_is_a_setting_of_1024_or_more() {
    let rig = Rig::new();
    assert_eq!(rig.ok("board.settings", json!({}))["http_port"], "7637");
    rig.ok(
        "board.set_setting",
        json!({ "key": "http_port", "value": "8123" }),
    );
    assert_eq!(rig.ok("board.settings", json!({}))["http_port"], "8123");
    for bad in ["80", "x", "70000"] {
        assert!(
            rig.call(
                "board.set_setting",
                json!({ "key": "http_port", "value": bad })
            )
            .is_err()
        );
    }
}

/// One project, a real repository in a temp directory.
struct Repo {
    root: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("board-sync-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "first",
            ],
        ] {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success());
        }
        Self { root }
    }

    fn id(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl ProjectRegistry for Repo {
    fn projects(&self) -> Vec<board_core::ProjectInfo> {
        vec![board_core::ProjectInfo {
            id: ProjectId(self.id()),
            name: "p".into(),
            root: self.root.clone(),
        }]
    }
    fn project_for_path(&self, path: &Path) -> Option<board_core::ProjectInfo> {
        path.starts_with(&self.root)
            .then(|| self.projects().remove(0))
    }
    fn add_project(&self, _: &Path) -> std::result::Result<board_core::ProjectInfo, String> {
        Err("no".into())
    }
    fn remove_project(&self, _: &ProjectId) -> std::result::Result<(), String> {
        Err("no".into())
    }
}

fn deliverable_rig(name: &str) -> (Rig, Arc<Repo>, i64, i64) {
    let repo = Arc::new(Repo::new(name));
    let rig = Rig::with(Some(repo.clone()));
    let started = rig.ok("sync_start", json!({ "agent": "claude", "cwd": repo.id() }));
    let session = started["session_id"].as_i64().unwrap();
    let made = rig.ok(
        "board.add_card",
        json!({ "project": repo.id(), "title": "Login", "assignee": "claude", "deliverable": "login" }),
    );
    (rig, repo, session, made["card"]["id"].as_i64().unwrap())
}

#[test]
fn a_claim_makes_the_worktree_and_names_only_files_inside_it() {
    let (rig, repo, session, card) = deliverable_rig("claim");
    let wt = repo.root.join(".vyne/worktrees/login");
    let inside = wt.join("src/a.rs").to_string_lossy().into_owned();
    // Outside the worktree: refused, and the card stays unclaimed.
    for bad in [
        "/etc/passwd",
        "../x",
        "a/../../x",
        "",
        "a\\b",
        &repo.root.join("src/a.rs").to_string_lossy(),
    ] {
        let said = rig
            .call(
                "claim",
                json!({"session_id": session, "card_id": card, "files": [bad]}),
            )
            .unwrap_err();
        assert!(
            said.contains("outside this deliverable's worktree"),
            "{bad:?}: {said}"
        );
    }
    assert_eq!(rig.status(card), "assigned");
    let claimed = rig.ok(
        "claim",
        json!({"session_id": session, "card_id": card, "files": [inside, "b.rs"]}),
    );
    assert_eq!(claimed["worktree"], wt.to_string_lossy().as_ref());
    assert_eq!(claimed["card"]["files"], json!(["src/a.rs", "b.rs"]));
    assert!(wt.join(".git").exists());
    // report_step names files under the same rule.
    let step = |files: Value| {
        rig.call(
            "report_step",
            json!({"session_id": session, "card_id": card, "title": "edit", "kind": "edit", "files": files}),
        )
    };
    assert!(
        step(json!(["/p/other.rs"]))
            .unwrap_err()
            .contains("outside")
    );
    step(json!(["src/a.rs"])).unwrap();
    let steps = rig.ok("board.card", json!({"card_id": card}))["steps"].clone();
    assert_eq!(steps[0]["detail"], "files: src/a.rs");
}

#[test]
fn a_completed_or_failed_card_makes_no_card_after_it() {
    let (rig, repo, session, build) = deliverable_rig("flow");
    rig.ok("claim", json!({"session_id": session, "card_id": build}));
    let done = rig.ok(
        "complete_card",
        json!({"session_id": session, "card_id": build, "summary": "login form"}),
    );
    assert!(done.get("follow_up").is_none());
    let cards = |rig: &Rig| {
        rig.ok("board.cards", json!({}))["cards"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(cards(&rig), 1);
    let more = rig.ok(
        "board.add_card",
        json!({"project": repo.id(), "title": "More", "assignee": "claude", "deliverable": "login"}),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    let other = rig.ok("sync_start", json!({ "agent": "claude", "cwd": repo.id() }))["session_id"]
        .as_i64()
        .unwrap();
    rig.ok("claim", json!({"session_id": other, "card_id": more}));
    let failed = rig.ok(
        "fail_card",
        json!({"session_id": other, "card_id": more, "reason": "the button is blue"}),
    );
    assert!(failed.get("follow_up").is_none());
    assert_eq!(rig.status(more), "failed");
    assert_eq!(cards(&rig), 2);
}

#[test]
fn the_card_detail_shows_the_worktrees_diff_and_screenshots_are_kept() {
    let (rig, repo, session, card) = deliverable_rig("diff");
    rig.ok("claim", json!({"session_id": session, "card_id": card}));
    let wt = repo.root.join(".vyne/worktrees/login");
    std::fs::write(wt.join("new.txt"), "hello\n").unwrap();
    let detail = rig.ok("board.card", json!({"card_id": card}));
    assert_eq!(detail["worktree"]["branch"], "deliv/login");
    assert_eq!(detail["worktree"]["files"], json!(["new.txt"]));
    // A screenshot is copied into the project, so the temp file may go.
    let shot = std::env::temp_dir().join(format!("board-sync-{}-shot.png", std::process::id()));
    std::fs::write(&shot, b"png").unwrap();
    rig.ok(
        "attach_screenshot",
        json!({"session_id": session, "card_id": card, "path": shot.to_string_lossy()}),
    );
    std::fs::remove_file(&shot).unwrap();
    let steps = rig.ok("board.card", json!({"card_id": card}))["steps"].clone();
    let kept = steps[0]["screenshot"].as_str().unwrap();
    assert!(
        kept.starts_with(repo.root.join(".vyne/screenshots").to_str().unwrap()),
        "{kept}"
    );
    assert_eq!(std::fs::read(kept).unwrap(), b"png");
    let ignore = repo.root.join(".vyne/screenshots/.gitignore");
    assert_eq!(std::fs::read_to_string(ignore).unwrap(), "*\n");
    let text = std::env::temp_dir().join(format!("board-sync-{}-note.txt", std::process::id()));
    std::fs::write(&text, b"x").unwrap();
    let said = rig
        .call(
            "attach_screenshot",
            json!({"session_id": session, "card_id": card, "path": text.to_string_lossy()}),
        )
        .unwrap_err();
    std::fs::remove_file(&text).unwrap();
    assert!(said.contains("png, jpg"), "{said}");
}

#[test]
fn attachments_are_kept_in_the_project_given_to_the_agent_and_go_with_their_copy() {
    let (rig, repo, session, card) = deliverable_rig("attach");
    let picture = std::env::temp_dir().join(format!("board-sync-{}-ui.png", std::process::id()));
    std::fs::write(&picture, b"png").unwrap();
    let image = rig.ok(
        "board.attach",
        json!({"card_id": card, "path": picture.to_string_lossy()}),
    )["attachment"]
        .clone();
    std::fs::remove_file(&picture).unwrap();
    assert_eq!(image["kind"], "image");
    assert_eq!(image["project"], repo.id());
    let kept = image["body"].as_str().unwrap().to_owned();
    let dir = repo.root.join(".vyne/attachments");
    assert!(kept.starts_with(dir.to_str().unwrap()), "{kept}");
    assert_eq!(std::fs::read(&kept).unwrap(), b"png");
    // Git is told to leave the copies alone.
    assert_eq!(
        std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
        "*\n"
    );
    rig.ok(
        "board.attach",
        json!({"card_id": card, "text": "\n  Use the old API\nnot the new"}),
    );
    rig.ok(
        "board.attach",
        json!({"card_id": card, "url": "https://example.com/spec"}),
    );
    for wrong in [
        json!({"card_id": card, "url": "javascript:alert(1)"}),
        json!({"card_id": card, "url": "file:///etc/passwd"}),
        json!({"card_id": card, "path": "ui.png"}),
        json!({"card_id": card, "text": "a", "url": "https://example.com"}),
        json!({"card_id": card}),
    ] {
        assert!(rig.call("board.attach", wrong.clone()).is_err(), "{wrong}");
    }
    // The agent is given them with the card, the panel with its detail.
    let claimed = rig.ok("claim", json!({"session_id": session, "card_id": card}));
    let given = claimed["card"]["attachments"].as_array().unwrap().clone();
    let kinds: Vec<&str> = given.iter().map(|a| a["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["image", "text", "link"]);
    assert_eq!(given[1]["title"], "Use the old API");
    let context = rig.ok("get_context", json!({"session_id": session}));
    assert_eq!(
        context["holding"][0]["attachments"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // Removing a picture removes the copy kept of it.
    rig.ok("board.detach", json!({"attachment_id": image["id"]}));
    assert!(!Path::new(&kept).exists());
    let detail = rig.ok("board.card", json!({"card_id": card}));
    assert_eq!(detail["attachments"].as_array().unwrap().len(), 2);
}

#[test]
fn an_overlap_is_a_warning_step_on_both_cards() {
    let rig = Rig::new();
    let (a, b) = (rig.session("claude"), rig.session("claude"));
    let (first, second) = (rig.card(Some("claude")), rig.card(Some("claude")));
    rig.ok(
        "claim",
        json!({ "session_id": a, "card_id": first, "files": ["src"] }),
    );
    rig.ok(
        "claim",
        json!({ "session_id": b, "card_id": second, "files": ["src/lib.rs"] }),
    );
    for (card, other) in [(first, second), (second, first)] {
        let steps = rig.ok("board.card", json!({ "card_id": card }))["steps"].clone();
        assert_eq!(
            steps[0]["title"],
            format!("Warning: shares files with card {other}")
        );
        assert_eq!(steps[0]["status"], "failed");
    }
}

#[test]
fn a_commit_on_the_deliverables_branch_becomes_a_step_once() {
    let (rig, repo, session, card) = deliverable_rig("commits");
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    let wt = repo.root.join(".vyne/worktrees/login");
    std::fs::write(wt.join("a.txt"), "a").unwrap();
    let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
    for args in [
        vec!["add", "."],
        [&identity[..], &["commit", "-q", "-m", "add a"]].concat(),
    ] {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&wt)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    }
    let mut watch = crate::CommitWatch::default();
    assert_eq!(watch.tick(&rig.engine), 1);
    assert_eq!(watch.tick(&rig.engine), 0);
    // A fresh watcher (a restart) finds the commit again and records nothing.
    assert_eq!(crate::CommitWatch::default().tick(&rig.engine), 0);
    let steps = rig.ok("board.card", json!({ "card_id": card }))["steps"].clone();
    assert_eq!(steps.as_array().unwrap().len(), 1);
    assert!(steps[0]["title"].as_str().unwrap().ends_with(": add a"));
}

#[test]
fn knowledge_exports_as_markdown_or_json() {
    let (rig, repo, session, _card) = deliverable_rig("export");
    rig.ok(
        "record_knowledge",
        json!({ "session_id": session, "kind": "decision", "title": "Use SQLite", "body": "One file.", "files": ["db.rs"] }),
    );
    let md = rig.ok("board.knowledge_export", json!({ "project": repo.id() }));
    assert_eq!(md["count"], 1);
    assert!(
        md["text"]
            .as_str()
            .unwrap()
            .contains("## Use SQLite (Decision)")
    );
    let path = repo.root.join(".vyne/knowledge.md");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        md["text"].as_str().unwrap()
    );
    let json = rig.ok(
        "board.knowledge_export",
        json!({ "project": repo.id(), "format": "json" }),
    );
    let parsed: Value = serde_json::from_str(json["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed[0]["title"], "Use SQLite");
    assert!(
        rig.call(
            "board.knowledge_export",
            json!({ "project": repo.id(), "format": "xml" })
        )
        .is_err()
    );
}

/// A registry whose one project, `/w`, is known only once it is added.
/// A project, `/w`, known once it is added; its root a repository, where goals' worktrees go.
struct Later(std::sync::Mutex<bool>, Repo);

impl ProjectRegistry for Later {
    fn projects(&self) -> Vec<board_core::ProjectInfo> {
        let added = *self.0.lock().unwrap();
        added
            .then(|| board_core::ProjectInfo {
                id: ProjectId("/w".into()),
                name: "w".into(),
                root: self.1.root.clone(),
            })
            .into_iter()
            .collect()
    }
    fn project_for_path(&self, path: &Path) -> Option<board_core::ProjectInfo> {
        self.projects().pop().filter(|_| path.starts_with("/w"))
    }
    fn add_project(&self, _: &Path) -> std::result::Result<board_core::ProjectInfo, String> {
        Err("no".into())
    }
    fn remove_project(&self, _: &ProjectId) -> std::result::Result<(), String> {
        Err("no".into())
    }
}

#[test]
fn a_queued_card_nobody_would_assign_is_open_to_any_agent_of_its_project() {
    let later = Arc::new(Later(std::sync::Mutex::new(false), Repo::new("later-a")));
    let rig = Rig::with(Some(later.clone()));
    // Claude Code started before its project was added: it belongs to none yet.
    let started = rig.ok(
        "sync_start",
        json!({"agent": "claude-code", "cwd": "/w/src"}),
    );
    assert!(started["project"].is_null() || started.get("project").is_none());
    let session = started["session_id"].as_i64().unwrap();
    *later.0.lock().unwrap() = true;
    rig.ok(
        "board.add_card",
        json!({"deliverable": "g", "project": "/w", "title": "Not yet", "draft": true}),
    );
    let hook = |event: &str| {
        rig.ok(
            "board.hook",
            json!({"event": event, "payload": {"cwd": "/w/src"}}),
        )
    };
    // A draft waits for nobody.
    assert_eq!(hook("UserPromptSubmit"), json!({}));
    let card = rig.ok(
        "board.add_card",
        json!({"deliverable": "g", "project": "/w", "title": "Add a locale"}),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    // No rule took it and the orchestrator is off: Claude Code is told it waits.
    let told = hook("UserPromptSubmit");
    let context = told["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(
        context.contains("#2 Add a locale") && context.contains("next_work"),
        "{context}"
    );
    assert_eq!(hook("PostToolUse"), json!({}));
    // The session has its project now, is offered the card, and claiming gives it to it.
    let work = rig.ok("next_work", json!({"session_id": session}));
    assert_eq!(work["cards"][0]["id"], card);
    let claimed = rig.ok("claim", json!({"session_id": session, "card_id": card}));
    assert_eq!(claimed["card"]["assignee"], "claude-code");
    assert_eq!(claimed["card"]["status"], "claimed");
    // With the orchestrator on, it chooses: a queued card is not offered or claimed.
    let settings = board_core::OrchestratorSettings {
        enabled: true,
        ..Default::default()
    };
    rig.ok(
        "board.set_orchestrator_settings",
        json!({ "settings": settings }),
    );
    let other = rig.ok(
        "board.add_card",
        json!({"deliverable": "g", "project": "/w", "title": "Later"}),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    let work = rig.ok("next_work", json!({"session_id": session}));
    assert_eq!(work["cards"], json!([]));
    assert!(
        rig.call("claim", json!({"session_id": session, "card_id": other}))
            .is_err()
    );
    assert_eq!(hook("SessionStart"), json!({}));
}

#[test]
fn a_session_takes_more_cards_and_agents_at_once_caps_how_many_hold_them() {
    let rig = Rig::with(Some(Arc::new(Later(
        std::sync::Mutex::new(true),
        Repo::new("later-b"),
    ))));
    // Agents in Vyne terminals of one project, told apart by their tabs.
    let start = |tab: &str| {
        rig.ok(
            "sync_start",
            json!({"agent": "claude-code", "cwd": "/w", "project": "/w", "tab": tab, "origin": "vyne_terminal"}),
        )["session_id"]
            .as_i64()
            .unwrap()
    };
    let (a, b) = (start("*A*"), start("*B*"));
    let card = |title: &str| {
        rig.ok(
            "board.add_card",
            json!({"deliverable": "g", "project": "/w", "title": title}),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    };
    let (one, two, three) = (card("one"), card("two"), card("three"));
    let stop = |tab: &str| {
        rig.ok(
            "board.hook",
            json!({"event": "Stop", "payload": {"cwd": "/w", "vyne_tab": tab}}),
        )
    };
    rig.ok("claim", json!({"session_id": a, "card_id": one}));
    rig.ok("claim", json!({"session_id": b, "card_id": two}));
    rig.ok(
        "complete_card",
        json!({"session_id": b, "card_id": two, "summary": "done"}),
    );
    // Done with its card, B is let stop, and may ask for more.
    assert_eq!(stop("*B*"), json!({}));
    let work = rig.ok("next_work", json!({"session_id": b}));
    assert_eq!(work["cards"][0]["id"], three, "{work}");

    // Agents at once: with one allowed, while A holds a card a new session cannot claim.
    assert!(
        rig.call(
            "board.set_setting",
            json!({"key": "max_agents", "value": "0"})
        )
        .is_err()
    );
    rig.ok(
        "board.set_setting",
        json!({"key": "max_agents", "value": "1"}),
    );
    assert_eq!(rig.ok("board.settings", json!({}))["max_agents"], "1");
    let c = start("*C*");
    let refused = rig
        .call("claim", json!({"session_id": c, "card_id": three}))
        .unwrap_err();
    assert!(refused.contains("Agents at once"), "{refused}");
    rig.ok(
        "complete_card",
        json!({"session_id": a, "card_id": one, "summary": "done"}),
    );
    rig.ok("claim", json!({"session_id": c, "card_id": three}));
}

#[test]
fn a_card_waits_for_the_cards_it_needs() {
    let rig = Rig::new();
    let card = |title: &str| {
        rig.ok(
            "board.add_card",
            json!({"deliverable": "g", "project": "/p", "title": title}),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    };
    let (schema, api, ui) = (card("schema"), card("api"), card("ui"));
    rig.ok(
        "board.set_needs",
        json!({"card_id": api, "needs": [schema]}),
    );
    rig.ok("board.set_needs", json!({"card_id": ui, "needs": [api]}));
    // A cycle, a card of no such project, or itself is refused.
    for needs in [json!([ui]), json!([999])] {
        let set = json!({"card_id": schema, "needs": needs});
        assert!(rig.call("board.set_needs", set).is_err());
    }
    let itself = json!({"card_id": ui, "needs": [ui]});
    assert!(rig.call("board.set_needs", itself).is_err());
    let detail = rig.ok("board.card", json!({ "card_id": ui }));
    assert_eq!(detail["card"]["needs"], json!([api]));
    // Only the card that needs nothing is offered, or started; the others cannot be claimed.
    let session = rig.session("claude-code");
    let offered = |session: i64| -> Vec<i64> {
        rig.ok("next_work", json!({"session_id": session}))["cards"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(offered(session), vec![schema]);
    let starts = rig.ok("board.wake", json!({"tabs": []}))["starts"].clone();
    assert_eq!(starts[0]["card"], schema, "{starts}");
    let refused = rig
        .call("claim", json!({"session_id": session, "card_id": api}))
        .unwrap_err();
    assert!(refused.contains(&format!("needs #{schema}")), "{refused}");
    rig.ok("claim", json!({"session_id": session, "card_id": schema}));
    rig.ok(
        "complete_card",
        json!({"session_id": session, "card_id": schema, "summary": "done"}),
    );
    // Its Test card is offered too, but not ui, which still needs api.
    let next = offered(rig.session("claude-code"));
    assert!(next.contains(&api) && !next.contains(&ui), "{next:?}");
}

#[test]
fn an_agent_idle_at_its_prompt_in_a_vyne_terminal_is_woken_with_a_card_once() {
    let rig = Rig::with(Some(Arc::new(Later(
        std::sync::Mutex::new(true),
        Repo::new("later-c"),
    ))));
    let start = |tab: &str| {
        rig.ok(
            "sync_start",
            json!({"agent": "claude-code", "cwd": "/w", "project": "/w", "tab": tab, "origin": "vyne_terminal"}),
        )["session_id"]
            .as_i64()
            .unwrap()
    };
    let hook = |event: &str, tab: &str| {
        rig.ok(
            "board.hook",
            json!({"event": event, "payload": {"cwd": "/w", "vyne_tab": tab}}),
        )
    };
    let wake = |tabs: &[&str]| rig.ok("board.wake", json!({"tabs": tabs}))["wakes"].clone();
    // Only waking here: starting agents is the next test's.
    rig.ok(
        "board.set_setting",
        json!({"key": "spawn_agents", "value": "false"}),
    );
    let (a, _b) = (start("*A*"), start("*B*"));
    // Nothing waits yet; A stops, idle; B is still working on a prompt.
    hook("Stop", "*A*");
    hook("UserPromptSubmit", "*B*");
    assert_eq!(wake(&["*A*", "*B*"]), json!([]));
    let card = rig.ok(
        "board.add_card",
        json!({"deliverable": "g", "project": "/w", "title": "Add a locale"}),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    // A tab that is not running is not woken.
    assert_eq!(wake(&["*B*"]), json!([]));
    let woken = wake(&["*A*", "*B*"]);
    assert_eq!(woken.as_array().unwrap().len(), 1, "{woken}");
    assert_eq!(woken[0]["tab"], "*A*");
    let prompt = woken[0]["prompt"].as_str().unwrap();
    assert!(
        prompt.contains(&format!("#{card}")) && prompt.contains("next_work"),
        "{prompt}"
    );
    // Not again while the offer stands, to A or to anyone.
    hook("Stop", "*B*");
    assert_eq!(wake(&["*A*", "*B*"]), json!([]));
    // Holding a card, it is not idle; with Agents at once full, nobody is woken.
    rig.ok("claim", json!({"session_id": a, "card_id": card}));
    rig.ok(
        "board.set_setting",
        json!({"key": "max_agents", "value": "1"}),
    );
    rig.ok(
        "board.add_card",
        json!({"deliverable": "g", "project": "/w", "title": "Another"}),
    );
    assert_eq!(wake(&["*A*", "*B*"]), json!([]));
    rig.ok(
        "board.set_setting",
        json!({"key": "max_agents", "value": "2"}),
    );
    // With room, B is still not woken while A works in the same project.
    assert_eq!(wake(&["*A*", "*B*"]), json!([]));
    rig.ok(
        "complete_card",
        json!({"session_id": a, "card_id": card, "summary": "done"}),
    );
    assert_eq!(wake(&["*A*", "*B*"])[0]["tab"], "*B*");
}

/// A session of `agent` in tab `*A*` that did a card of `/w` and waits at its prompt.
fn an_idle_agent_that_did_a_card(rig: &Rig, agent: &str) -> i64 {
    let card = |title: &str| {
        let add = json!({"deliverable": "g", "project": "/w", "title": title});
        rig.ok("board.add_card", add)["card"]["id"]
            .as_i64()
            .unwrap()
    };
    let session = rig.ok(
        "sync_start",
        json!({"agent": agent, "cwd": "/w", "project": "/w", "tab": "*A*", "origin": "vyne_terminal"}),
    )["session_id"]
        .as_i64()
        .unwrap();
    let first = card("first");
    rig.ok("claim", json!({"session_id": session, "card_id": first}));
    rig.ok(
        "complete_card",
        json!({"session_id": session, "card_id": first, "summary": "done"}),
    );
    let payload = json!({"cwd": "/w", "vyne_tab": "*A*", "vyne_agent": agent});
    rig.ok("board.hook", json!({"event": "Stop", "payload": payload}));
    session
}

#[test]
fn an_idle_codex_that_finished_a_card_is_reused_and_no_other_is_started() {
    let rig = Rig::new();
    an_idle_agent_that_did_a_card(&rig, "codex");
    let add = json!({"deliverable": "g", "project": "/w", "title": "second", "assignee": "codex"});
    rig.ok("board.add_card", add);
    let answer = rig.ok("board.wake", json!({"tabs": ["*A*"]}));
    assert_eq!(answer["wakes"][0]["tab"], "*A*", "{answer}");
    assert_eq!(answer["starts"], json!([]), "{answer}");
}

#[test]
fn an_idle_agent_that_finished_a_card_is_reused_and_no_other_is_started() {
    let rig = Rig::new();
    let session = an_idle_agent_that_did_a_card(&rig, "claude-code");
    let add = |title: &str| {
        let add = json!({"deliverable": "g", "project": "/w", "title": title});
        rig.ok("board.add_card", add)["card"]["id"]
            .as_i64()
            .unwrap()
    };
    add("second");
    let wake = || rig.ok("board.wake", json!({"tabs": ["*A*"]}));
    let answer = wake();
    assert_eq!(answer["wakes"][0]["tab"], "*A*", "{answer}");
    assert_eq!(answer["starts"], json!([]), "{answer}");
    // Nor on the next tick, while the offer stands.
    assert_eq!(wake(), json!({"wakes": [], "starts": []}));
    // First in the queue is the Test card the first card made.
    let offered = rig.ok("next_work", json!({"session_id": session}));
    let next = &offered["cards"][0]["id"];
    rig.ok("claim", json!({"session_id": session, "card_id": next}));
    // Done within the offer's two minutes: it is not typed at again yet, nor replaced.
    rig.ok(
        "complete_card",
        json!({"session_id": session, "card_id": next, "summary": "done"}),
    );
    assert_eq!(wake(), json!({"wakes": [], "starts": []}));
}

#[test]
fn a_card_with_another_model_starts_a_new_agent_and_not_the_idle_one() {
    let rig = Rig::new();
    let session = an_idle_agent_that_did_a_card(&rig, "claude-code");
    // Only the new card is left: the first one's Test card is cancelled.
    for card in rig.ok("board.cards", json!({}))["cards"]
        .as_array()
        .unwrap()
    {
        if card["status"] != "completed" {
            rig.ok("board.cancel", json!({"card_id": card["id"]}));
        }
    }
    let add = json!({"deliverable": "g", "project": "/w", "title": "big"});
    let big = rig.ok("board.add_card", add)["card"]["id"].clone();
    rig.ok(
        "board.assign",
        json!({"card_id": big, "agent": "claude-code", "model": "opus"}),
    );
    let offered = rig.ok("next_work", json!({"session_id": session}));
    assert_eq!(offered["cards"], json!([]), "{offered}");
    let answer = rig.ok("board.wake", json!({"tabs": ["*A*"]}));
    assert_eq!(answer["wakes"], json!([]), "{answer}");
    assert_eq!(answer["starts"][0]["card"], big, "{answer}");
}

#[test]
fn the_board_starts_an_agent_for_a_waiting_card_one_to_a_project_and_under_the_limit() {
    // No registry: any project is known.
    let rig = Rig::new();
    let starts = || rig.ok("board.wake", json!({"tabs": []}))["starts"].clone();
    let card = |project: &str, title: &str| {
        rig.ok(
            "board.add_card",
            json!({"deliverable": "g", "project": project, "title": title}),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    };
    let one = card("/w", "one");
    card("/w", "two");
    card("/v", "three");
    // One agent for each project, Claude Code for a card nobody was given, told to claim it.
    let started = starts();
    let started = started.as_array().unwrap();
    assert_eq!(started.len(), 2, "{started:?}");
    assert_eq!(started[0]["card"], one);
    assert_eq!(started[0]["agent"], "claude-code");
    assert_eq!(started[0]["directory"], "/w");
    let prompt = started[0]["prompt"].as_str().unwrap();
    assert!(
        prompt.contains(&format!("claim tool for card {one}")),
        "{prompt}"
    );
    assert_eq!(started[1]["directory"], "/v");
    // Not again while those agents start, nor a second one in /w.
    assert_eq!(starts(), json!([]));
    // Off in Settings, none is started.
    rig.ok(
        "board.set_setting",
        json!({"key": "spawn_agents", "value": "false"}),
    );
    assert_eq!(rig.ok("board.settings", json!({}))["spawn_agents"], "false");
    assert_eq!(starts(), json!([]));
}

#[test]
fn an_agent_starts_with_the_model_picked_for_its_card_else_its_model_in_settings() {
    let rig = Rig::new();
    let starts = || rig.ok("board.wake", json!({"tabs": []}))["starts"].clone();
    let card = |project: &str| {
        rig.ok(
            "board.add_card",
            json!({"deliverable": "g", "project": project, "title": "work"}),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    };
    let (picked, plain, own) = (card("/a"), card("/b"), card("/c"));
    let bad = json!({"card_id": picked, "agent": "claude-code", "model": "op us"});
    assert!(rig.call("board.assign", bad).is_err());
    rig.ok(
        "board.assign",
        json!({"card_id": picked, "agent": "claude-code", "model": "opus"}),
    );
    rig.ok("board.assign", json!({"card_id": own, "agent": "codex"}));
    rig.ok(
        "board.set_setting",
        json!({"key": "model.claude-code", "value": "sonnet"}),
    );
    assert_eq!(
        rig.ok("board.settings", json!({}))["model.claude-code"],
        "sonnet"
    );
    let started = starts();
    let model = |id: i64| {
        let found = started.as_array().unwrap().iter().find(|s| s["card"] == id);
        found.map(|s| s["model"].clone()).unwrap_or_default()
    };
    assert_eq!(model(picked), "opus", "{started}");
    assert_eq!(model(plain), "sonnet", "{started}");
    // Codex, with no model of its own in Settings, runs with its default.
    assert_eq!(model(own), Value::Null, "{started}");
    // Where `s` starts agents: a host and the folder there, kept as typed.
    rig.ok(
        "board.set_setting",
        json!({"key": "agent_host", "value": "ssh:root@devbox"}),
    );
    rig.ok(
        "board.set_setting",
        json!({"key": "agent_root", "value": "~/my work"}),
    );
    let settings = rig.ok("board.settings", json!({}));
    assert_eq!(settings["agent_host"], "ssh:root@devbox");
    assert_eq!(settings["agent_root"], "~/my work");
    // And where the engine's own starts go.
    rig.ok(
        "board.set_setting",
        json!({"key": "max_agents", "value": "5"}),
    );
    let there = card("/d");
    let open = card("/e");
    rig.ok(
        "board.assign",
        json!({"card_id": open, "agent": "opencode"}),
    );
    rig.ok(
        "board.set_setting",
        json!({"key": "model.opencode", "value": "a/b"}),
    );
    let started = starts();
    let opencode = started
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["card"] == open);
    assert_eq!(opencode.unwrap()["agent"], "opencode");
    assert_eq!(opencode.unwrap()["model"], "a/b");
    let found = started
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["card"] == there);
    let found = found.unwrap_or_else(|| panic!("{started}"));
    assert_eq!(found["host"], "ssh:root@devbox");
    assert_eq!(found["root"], "~/my work");
    for bad in ["-oProxyCommand=x", "a host"] {
        let set = json!({"key": "agent_host", "value": bad});
        assert!(rig.call("board.set_setting", set).is_err(), "{bad}");
    }
}

#[test]
fn an_agent_starts_on_its_cards_host_else_its_deliverables_else_the_setting() {
    let rig = Rig::new();
    rig.ok(
        "board.set_setting",
        json!({"key": "max_agents", "value": "8"}),
    );
    rig.ok(
        "board.set_setting",
        json!({"key": "agent_host", "value": "ssh:setting"}),
    );
    rig.ok(
        "board.set_deliverable",
        json!({ "project": "/p3", "deliverable": {
            "slug": "d", "title": "D", "host": "tailscale:box" } }),
    );
    let card = |project: &str, extra: Value| {
        let mut args = json!({"deliverable": "g", "project": project, "title": "work"});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        rig.ok("board.add_card", args)["card"]["id"]
            .as_i64()
            .unwrap()
    };
    let own = card("/p1", json!({"host": "ssh:own"}));
    let local = card("/p2", json!({"host": "local"}));
    let by_deliverable = card("/p3", json!({"deliverable": "d"}));
    let plain = card("/p4", json!({}));
    let later = card("/p5", json!({}));
    rig.ok(
        "board.set_host",
        json!({"card_id": later, "host": "user@vps"}),
    );
    let bad = json!({"card_id": later, "host": "-oProxyCommand=x"});
    assert!(rig.call("board.set_host", bad).is_err());
    let started = rig.ok("board.wake", json!({"tabs": []}))["starts"].clone();
    let host = |id: i64| {
        let found = started.as_array().unwrap().iter().find(|s| s["card"] == id);
        found.map(|s| s["host"].clone()).unwrap_or(Value::Null)
    };
    assert_eq!(host(own), "ssh:own", "{started}");
    assert_eq!(host(local), Value::Null, "{started}");
    assert_eq!(host(by_deliverable), "tailscale:box", "{started}");
    assert_eq!(host(plain), "ssh:setting", "{started}");
    assert_eq!(host(later), "user@vps", "{started}");
    let detail = rig.ok("board.card", json!({"card_id": by_deliverable}));
    assert_eq!(detail["runs_on"], "tailscale:box");
    // Emptied, a card follows its deliverable and the setting again.
    rig.ok("board.set_host", json!({"card_id": own, "host": ""}));
    let detail = rig.ok("board.card", json!({"card_id": own}));
    assert_eq!(detail["runs_on"], "ssh:setting");
}

#[test]
fn an_agent_started_under_a_host_is_bound_to_its_run_and_reports_its_live_state() {
    let rig = Rig::new();
    let card = rig.card(Some("claude"));
    let run = rig
        .engine
        .lock()
        .transaction(|tx| {
            tx.new_run(&board_store::NewRun {
                node: CardId(card),
                role: "worker".to_owned(),
                agent: "claude".to_owned(),
                model: None,
                dir: "/runs/1".to_owned(),
                worktree: "/p".to_owned(),
                started_ms: 1_000,
                host: None,
            })
        })
        .unwrap();
    let started = rig.ok(
        "sync_start",
        json!({ "agent": "claude", "cwd": "/p", "project": "/p", "run": run }),
    );
    assert_eq!(started["run"]["node"], card, "{started}");
    assert_eq!(started["run"]["role"], "worker");
    let session = started["session_id"].as_i64().unwrap();
    let row = rig.engine.lock().read().run(run).unwrap().unwrap();
    assert_eq!(row.session, Some(session));
    // It holds its node, with no claim of its own.
    let step = rig.call(
        "report_step",
        json!({ "session_id": session, "card_id": card, "title": "read", "kind": "edit" }),
    );
    assert!(step.is_ok(), "{step:?}");

    // Started as `board.run_start` starts it, it completes its node itself.
    rig.engine
        .lock()
        .transaction(|tx| {
            let mut node = tx.read().card(CardId(card))?.unwrap();
            node.node_go(
                board_core::node::NodeAction::Start,
                board_core::node::Actor::Engine,
                true,
                1,
            )
            .unwrap();
            tx.save_card(&node)
        })
        .unwrap();
    let done = rig.ok(
        "complete_card",
        json!({ "session_id": session, "card_id": card, "summary": "done" }),
    );
    let node = rig
        .engine
        .lock()
        .read()
        .card(CardId(card))
        .unwrap()
        .unwrap();
    assert_eq!(
        node.node,
        board_core::node::NodeStatus::NeedsReview,
        "{done}"
    );

    let unknown = rig
        .call(
            "sync_start",
            json!({ "agent": "claude", "cwd": "/p", "project": "/p", "run": run + 9 }),
        )
        .unwrap_err();
    assert!(unknown.contains("no live run"), "{unknown}");

    // Its live state: what it reports, then its tool's hook events. The run is still within
    // its start grace, so the reconciler in `board.runs` leaves it be.
    let live = |rig: &Rig| {
        let runs = rig.ok("board.runs", json!({}));
        let row = runs["runs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == run)
            .unwrap()
            .clone();
        (
            row["live"].as_str().unwrap().to_owned(),
            row["report"].clone(),
        )
    };
    assert_eq!(live(&rig).0, "starting");
    rig.ok(
        "report_status",
        json!({ "session_id": session, "status": "reading the store" }),
    );
    assert_eq!(
        live(&rig),
        ("working".to_owned(), json!("reading the store"))
    );
    rig.advance(10);
    let hook = |event: &str, message: &str| {
        rig.ok(
            "board.hook",
            json!({ "event": event, "payload": {
                "cwd": "/p", "vyne_run": run.to_string(), "message": message,
            }}),
        );
    };
    hook("Notification", "Claude needs your permission to use Bash");
    assert_eq!(live(&rig).0, "waiting_for_permission");
    rig.advance(10);
    hook("PostToolUse", "");
    assert_eq!(live(&rig).0, "working");
    rig.advance(10_000);
    assert_eq!(live(&rig).0, "thinking");

    let outsider = rig.ok("sync_start", json!({ "agent": "codex", "cwd": "/p" }));
    let refused = rig
        .call(
            "report_status",
            json!({ "session_id": outsider["session_id"], "status": "hi" }),
        )
        .unwrap_err();
    assert!(refused.contains("board started"), "{refused}");
}

#[test]
fn a_run_given_hooks_of_its_own_counts_those_alone_and_other_sessions_count_as_before() {
    let rig = Rig::new();
    let dir = tempfile::tempdir().unwrap();
    let run_in = |name: &str, args: Vec<String>| {
        let dir = dir.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        let run = board_host::Run {
            hook: Vec::new(),
            program: "claude".to_owned(),
            args,
            cwd: "/p".into(),
            env: Default::default(),
            cols: 1,
            rows: 1,
        };
        board_host::write_json(&dir.join(board_host::RUN), &run).unwrap();
        let card = rig.card(Some("claude-code"));
        let run = rig
            .engine
            .lock()
            .transaction(|tx| {
                tx.new_run(&board_store::NewRun {
                    node: CardId(card),
                    role: "worker".to_owned(),
                    agent: "claude-code".to_owned(),
                    model: None,
                    dir: dir.to_string_lossy().into_owned(),
                    worktree: format!("/{name}"),
                    started_ms: 1_000,
                    host: None,
                })
            })
            .unwrap();
        (card, run)
    };
    let steps = |card: i64| {
        let said = rig.ok("board.card", json!({ "card_id": card }));
        said["steps"].as_array().unwrap().len()
    };
    let used = |name: &str, run: Option<i64>, injected: bool| {
        let mut payload = json!({
            "cwd": format!("/{name}"), "tool_name": "Edit", "tool_input": { "file_path": "a.rs" },
        });
        if let Some(run) = run {
            payload["vyne_run"] = json!(run.to_string());
        }
        if injected {
            payload["vyne_injected"] = json!(true);
        }
        let hook = json!({ "event": "PostToolUse", "payload": payload });
        assert_eq!(rig.ok("board.hook", hook), json!({}));
    };
    let start = |name: &str, run: Option<i64>| {
        let started = rig.ok(
            "sync_start",
            json!({ "agent": "claude-code", "cwd": format!("/{name}"), "project": "/p", "run": run }),
        );
        started["session_id"].as_i64().unwrap()
    };
    let vyne = std::path::Path::new("/b/vyne");
    let given =
        crate::master::with_board("claude", vyne, "/s.sock".as_ref(), "/p", vec!["go".into()]);

    // Given hooks: the user's installed one fires too, before or after, and is not counted.
    let (card, run) = run_in("given", given);
    let heard = |event: &str| {
        let payload = json!({
            "cwd": "/given", "vyne_run": run.to_string(), "vyne_injected": true,
        });
        rig.ok("board.hook", json!({ "event": event, "payload": payload }));
    };
    // Its first hook comes before it is bound, and makes no second session.
    heard("SessionStart");
    start("given", Some(run));
    heard("Stop");
    let events = rig.engine.lock().read().events(0, 500).unwrap();
    for once in ["session.started", "agent.idle"] {
        let count = events.iter().filter(|event| event.2 == once).count();
        assert_eq!(count, 1, "{once}");
    }
    used("given", Some(run), false);
    assert_eq!(steps(card), 0);
    assert_eq!(
        rig.engine
            .lock()
            .read()
            .run(run)
            .unwrap()
            .unwrap()
            .hook
            .as_deref(),
        Some("stop")
    );
    used("given", Some(run), true);
    used("given", Some(run), false);
    assert_eq!(steps(card), 1);

    // A run from before the engine gave any has only the installed ones.
    let (card, run) = run_in("older", vec!["go --injected".into()]);
    start("older", Some(run));
    used("older", Some(run), false);
    assert_eq!(steps(card), 1);

    // And so has a session the user started.
    let card = rig.card(Some("claude-code"));
    let session = start("own", None);
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
    used("own", None, false);
    assert_eq!(steps(card), 1);
}
