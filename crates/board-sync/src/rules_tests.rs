//! Routing rules through the command bus (M43): that they apply before the orchestrator,
//! that a card waits for an agent when none is live and goes when one appears, that
//! approval is the user's. The commands that added and listed rules went with the old
//! Board's Rules screen, so these tests store their rules directly.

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
            Timing::default(),
        );
        Self { engine, time }
    }

    fn ok(&self, tool: &str, args: Value) -> Value {
        self.engine
            .call(tool, args)
            .unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    fn session(&self, agent: &str) -> i64 {
        self.ok(
            "sync_start",
            json!({ "agent": agent, "cwd": "/p", "project": "/p" }),
        )["session_id"]
            .as_i64()
            .unwrap()
    }

    fn card(&self, title: &str) -> i64 {
        self.ok(
            "board.add_card",
            json!({"deliverable": "g",  "project": "/p", "title": title }),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    }

    fn detail(&self, card: i64) -> Value {
        self.ok("board.card", json!({ "card_id": card }))
    }

    fn status(&self, card: i64) -> String {
        self.detail(card)["card"]["status"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// An active rule of the user's, stored as the Rules screen stored it.
    fn rule(&self, project: &str, rule: Value) -> i64 {
        let rule: board_core::Rule = serde_json::from_value(rule).unwrap();
        rule.check().unwrap();
        let data = serde_json::to_string(&rule).unwrap();
        let project = ProjectId(project.to_owned());
        let now = self.time.load(Ordering::SeqCst);
        self.engine
            .lock()
            .transaction(|tx| tx.add_rule(&project, "user", "active", &data, now))
            .map_err(Error::from)
            .unwrap()
    }
}

fn build_to(agent: &str) -> Value {
    json!({ "name": format!("build to {agent}"), "allow": [{ "agent": agent }] })
}

#[test]
fn an_active_rule_gives_a_card_its_agent_with_the_reason_before_the_orchestrator() {
    let rig = Rig::new();
    rig.session("codex");
    let id = rig.rule("/p", build_to("codex"));
    let card = rig.card("Parse flags");
    let detail = rig.detail(card);
    assert_eq!(detail["card"]["status"], "assigned");
    assert_eq!(detail["card"]["assignee"], "codex");
    assert_eq!(detail["assignment"]["source"], json!({ "rule": id }));
    assert!(
        detail["assignment"]["reason"]
            .as_str()
            .unwrap()
            .contains("build to codex")
    );
}

#[test]
fn a_card_waits_for_an_agent_until_a_session_of_it_appears() {
    let rig = Rig::new();
    let card = {
        rig.rule("/p", build_to("codex"));
        rig.card("t")
    };
    assert_eq!(rig.status(card), "waiting_for_agent");
    assert_eq!(rig.detail(card)["card"]["assignee"], "codex");
    let session = rig.session("codex");
    assert_eq!(rig.status(card), "assigned");
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(work["cards"][0]["id"], card);
}

#[test]
fn a_user_assignment_to_an_agent_that_is_not_there_waits_too() {
    let rig = Rig::new();
    let card = rig.card("t");
    rig.ok("board.assign", json!({ "card_id": card, "agent": "goose" }));
    assert_eq!(rig.status(card), "waiting_for_agent");
    let session = rig.session("goose");
    assert_eq!(rig.status(card), "assigned");
    rig.ok("claim", json!({ "session_id": session, "card_id": card }));
}

#[test]
fn project_rules_beat_global_rules_and_fallback_passes_on() {
    let rig = Rig::new();
    rig.session("codex");
    rig.session("claude-code");
    rig.rule(GLOBAL, build_to("codex"));
    rig.rule("/p", build_to("claude-code"));
    let card = rig.card("t");
    assert_eq!(rig.detail(card)["card"]["assignee"], "claude-code");

    let rig = Rig::new();
    rig.session("codex");
    let mut absent = build_to("goose");
    absent["fallback"] = json!(true);
    rig.rule("/p", absent);
    rig.rule(GLOBAL, build_to("codex"));
    let card = rig.card("t");
    assert_eq!(rig.detail(card)["card"]["assignee"], "codex");
    assert_eq!(rig.status(card), "assigned");
}

#[test]
fn the_deliverables_agent_is_a_card_override_that_beats_rules() {
    let rig = Rig::new();
    rig.session("codex");
    rig.session("aider");
    rig.rule("/p", build_to("codex"));
    rig.ok(
        "board.set_deliverable",
        json!({ "project": "/p", "deliverable": { "slug": "d", "title": "D", "agent": "aider" } }),
    );
    let card = rig.ok(
        "board.add_card",
        json!({ "project": "/p", "title": "t", "deliverable": "d" }),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    assert_eq!(rig.detail(card)["card"]["assignee"], "aider");
    assert_eq!(rig.detail(card)["assignment"]["source"], "override");
}

#[test]
fn a_rule_that_requires_approval_asks_and_the_users_pick_is_the_approval() {
    let rig = Rig::new();
    rig.session("codex");
    let mut careful = build_to("codex");
    careful["require_approval"] = json!(true);
    rig.rule("/p", careful);
    let card = rig.card("t");
    let detail = rig.detail(card);
    assert_eq!(detail["card"]["status"], "needs_you");
    assert_eq!(detail["card"]["assignee"], Value::Null);
    assert_eq!(detail["assignment"]["agent"], "codex");
    rig.ok("board.assign", json!({ "card_id": card, "agent": "codex" }));
    assert_eq!(rig.status(card), "assigned");
}

#[test]
fn max_concurrent_and_escalate_on_retry_pick_the_agent() {
    let rig = Rig::new();
    let (a, b) = (rig.session("codex"), rig.session("claude-code"));
    let mut capped = json!({
        "name": "capped", "allow": [{ "agent": "codex" }, { "agent": "claude-code" }],
        "max_concurrent": 1,
    });
    rig.rule("/p", capped.take());
    let first = rig.card("one");
    let second = rig.card("two");
    assert_eq!(rig.detail(first)["card"]["assignee"], "codex");
    assert_eq!(rig.detail(second)["card"]["assignee"], "claude-code");
    let third = rig.card("three");
    assert_eq!(rig.status(third), "waiting_for_agent");
    let _ = (a, b);

    let rig = Rig::new();
    let (a, b) = (rig.session("codex"), rig.session("claude-code"));
    rig.rule(
        "/p",
        json!({
            "name": "climb", "allow": [{ "agent": "codex" }, { "agent": "claude-code" }],
            "escalate_on_retry": true,
        }),
    );
    let card = rig.card("t");
    assert_eq!(rig.detail(card)["card"]["assignee"], "codex");
    rig.ok("claim", json!({ "session_id": a, "card_id": card }));
    rig.ok(
        "fail_card",
        json!({ "session_id": a, "card_id": card, "reason": "no" }),
    );
    rig.ok("board.retry", json!({ "card_id": card }));
    let after = rig.detail(card);
    assert_eq!(after["card"]["attempt"], 1);
    assert_eq!(after["card"]["assignee"], "claude-code");
    let _ = b;
}

#[test]
fn deliverables_are_kept_counted_and_dropped_with_their_cards_and_agents() {
    let rig = Rig::new();
    let made = rig.ok(
        "board.set_deliverable",
        json!({ "project": "/p", "deliverable": {
            "slug": "export", "title": "Export", "criteria": ["it writes JSON"] } }),
    );
    assert_eq!(made["new"], true);
    let again = rig.ok(
        "board.set_deliverable",
        json!({ "project": "/p", "deliverable": { "slug": "export", "title": "Export 2" } }),
    );
    assert_eq!(again["new"], false);
    assert!(
        rig.engine
            .call(
                "board.set_deliverable",
                json!({ "project": "/p", "deliverable": { "slug": "Bad Slug", "title": "t" } })
            )
            .is_err()
    );
    let card = rig.ok(
        "board.add_card",
        json!({ "project": "/p", "title": "t", "deliverable": "export" }),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    rig.ok(
        "board.add_context",
        json!({ "project": "/p", "goal": "export", "kind": "text", "title": "n", "body": "b" }),
    );
    let listed = rig.ok("board.deliverables", json!({ "project": "/p" }));
    assert_eq!(listed["deliverables"][0]["title"], "Export 2");
    assert_eq!(listed["deliverables"][0]["cards"], 1);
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

    rig.engine
        .lock()
        .transaction(|tx| tx.set_setting("at_once:/p:export", "1"))
        .unwrap();

    // Dropping a goal with nodes and a running agent works: it all goes in one transaction,
    // and its agent is stopped through its host after it, as `K` stops one.
    let context = rig.engine.context();
    let (dropped, effects) = rig
        .engine
        .lock()
        .transaction(|tx| context.drop_goal(tx, "/p", "export"))
        .unwrap();
    assert_eq!(
        (dropped["agents"].as_u64(), dropped["nodes"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(
        effects,
        vec![crate::swarm::Effect::Stop {
            dir: "/runs/1".into()
        }]
    );
    {
        let store = rig.engine.lock();
        let read = store.read();
        let p = ProjectId("/p".to_owned());
        assert_eq!(read.run(run).unwrap().unwrap().node, CardId(card));
        let node = read.card(CardId(card)).unwrap().unwrap();
        assert_eq!(node.node, board_core::node::NodeStatus::Removed);
        assert_eq!(
            node.deliverable, None,
            "a new goal of that name starts empty"
        );
        assert!(read.deliverables(&p).unwrap().is_empty());
        assert!(read.context(&p, "export").unwrap().is_empty());
        assert_eq!(read.setting("at_once:/p:export").unwrap(), None);
    }
    assert!(
        rig.engine
            .call(
                "board.remove_deliverable",
                json!({ "project": "/p", "slug": "export" })
            )
            .is_err(),
        "a goal is dropped once"
    );
    rig.time.store(5_000, Ordering::SeqCst);
}

#[test]
fn a_vyne_terminal_session_keeps_its_tab_and_other_origins_do_not() {
    let rig = Rig::new();
    let start = |agent: &str, origin: &str| {
        rig.ok(
            "sync_start",
            json!({ "agent": agent, "cwd": "/p", "project": "/p", "origin": origin, "tab": "*Claude*" }),
        );
    };
    start("a", "vyne_terminal");
    start("b", "external");
    let live = rig.ok("board.sessions", json!({ "project": "/p" }));
    let tabs: Vec<_> = live["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["agent"].as_str().unwrap().to_owned(),
                s["tab"].as_str().map(str::to_owned),
            )
        })
        .collect();
    assert!(
        tabs.contains(&("a".into(), Some("*Claude*".into()))),
        "{tabs:?}"
    );
    assert!(tabs.contains(&("b".into(), None)), "{tabs:?}");
}

// ---- drafts and project isolation ----

impl Rig {
    fn draft(&self, project: &str, title: &str) -> i64 {
        self.ok(
            "board.add_card",
            json!({"deliverable": "g",  "project": project, "title": title, "draft": true }),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    }
}

#[test]
fn a_draft_is_never_routed_offered_or_claimed() {
    let rig = Rig::new();
    let session = rig.session("codex");
    rig.rule("/p", build_to("codex"));
    let card = rig.draft("/p", "Not yet");
    assert_eq!(rig.status(card), "draft");
    assert!(rig.detail(card)["card"]["assignee"].is_null());
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(work["cards"], json!([]));
    assert!(
        rig.engine
            .call("claim", json!({ "session_id": session, "card_id": card }))
            .is_err()
    );
}

#[test]
fn projects_see_and_touch_only_their_own_cards() {
    let rig = Rig::new();
    let a_card = rig.card("in p");
    let other = rig.ok(
        "board.add_card",
        json!({"deliverable": "g",  "project": "/q", "title": "in q", "assignee": "codex" }),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    // A session of /p is offered its own queued card, nothing of /q, and cannot claim /q's.
    let p = rig.session("codex");
    let offered = rig.ok("next_work", json!({ "session_id": p }))["cards"].clone();
    assert_eq!(offered.as_array().unwrap().len(), 1);
    assert_eq!(offered[0]["project"], "/p");
    assert!(
        rig.engine
            .call("claim", json!({ "session_id": p, "card_id": other }))
            .is_err()
    );
    // A session of no project is offered nothing and can claim nothing.
    let lost = rig.ok("sync_start", json!({ "agent": "codex", "cwd": "/nowhere" }))["session_id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        rig.ok("next_work", json!({ "session_id": lost }))["cards"],
        json!([])
    );
    assert!(
        rig.engine
            .call("claim", json!({ "session_id": lost, "card_id": other }))
            .is_err()
    );
    // Files of the same name in two projects are not shared.
    let q = rig.ok(
        "sync_start",
        json!({ "agent": "codex", "cwd": "/q", "project": "/q" }),
    )["session_id"]
        .as_i64()
        .unwrap();
    let claimed = rig.ok(
        "claim",
        json!({ "session_id": q, "card_id": other, "files": ["src/lib.rs"] }),
    );
    assert_eq!(claimed["overlaps"], json!([]));
    rig.ok(
        "board.assign",
        json!({ "card_id": a_card, "agent": "codex" }),
    );
    let claimed = rig.ok(
        "claim",
        json!({ "session_id": p, "card_id": a_card, "files": ["src/lib.rs"] }),
    );
    assert_eq!(claimed["overlaps"], json!([]));
}

#[test]
fn a_card_whose_agent_is_not_there_has_it_started_with_the_model_chosen() {
    let rig = Rig::new();
    let card = rig.card("For codex");
    rig.ok(
        "board.assign",
        json!({ "card_id": card, "agent": "codex", "model": "gpt-5" }),
    );
    assert_eq!(rig.status(card), "waiting_for_agent");
    assert_eq!(rig.detail(card)["card"]["assignee"], "codex");
    let starts = rig.ok("board.wake", json!({ "tabs": [] }))["starts"].clone();
    assert_eq!(starts[0]["agent"], "codex", "{starts}");
    assert_eq!(starts[0]["model"], "gpt-5", "{starts}");
}
