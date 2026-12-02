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
        let time = Arc::new(AtomicU64::new(1_000));
        let clock = Arc::clone(&time);
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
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
            json!({ "project": "/p", "stage": "build", "title": "t", "assignee": assignee }),
        );
        made["card"]["id"].as_i64().unwrap()
    }

    fn status(&self, card: i64) -> String {
        let said = self.ok("board.card", json!({ "card_id": card }));
        said["card"]["status"].as_str().unwrap().to_owned()
    }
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
        json!({ "project": "/q", "stage": "build", "title": "t", "assignee": "claude" }),
    );
    let card = made["card"]["id"].as_i64().unwrap();
    let said = rig
        .call("claim", json!({ "session_id": session, "card_id": card }))
        .unwrap_err();
    assert!(said.contains("another project"), "{said}");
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
    assert!(rig.call("board.cancel", json!({ "card_id": done })).is_err());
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
