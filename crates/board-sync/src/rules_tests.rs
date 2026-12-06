//! Routing rules through the command bus (M43): that they apply before the orchestrator,
//! that a card waits for an agent when none is live and goes when one appears, that
//! approval and suggestions are the user's, and the Rules screen's other commands.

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

    fn card(&self, stage: &str, title: &str) -> i64 {
        self.ok(
            "board.add_card",
            json!({ "project": "/p", "stage": stage, "title": title }),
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

    fn rule(&self, project: &str, rule: Value) -> i64 {
        self.ok(
            "board.add_rule",
            json!({ "project": project, "rule": rule }),
        )["rule_id"]
            .as_i64()
            .unwrap()
    }

    fn rules(&self, status: &str) -> Vec<Value> {
        self.ok("board.rules", json!({ "project": "/p", "status": status }))["rules"]
            .as_array()
            .unwrap()
            .clone()
    }
}

fn build_to(agent: &str) -> Value {
    json!({ "name": format!("build to {agent}"), "stage": "build", "allow": [{ "agent": agent }] })
}

#[test]
fn an_active_rule_gives_a_card_its_agent_with_the_reason_before_the_orchestrator() {
    let rig = Rig::new();
    rig.session("codex");
    let id = rig.rule("/p", build_to("codex"));
    let card = rig.card("build", "Parse flags");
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
    // Another stage is no rule's: it stays queued for the orchestrator.
    let plan = rig.card("plan", "Think");
    assert_eq!(rig.status(plan), "queued");
}

#[test]
fn a_card_waits_for_an_agent_until_a_session_of_it_appears() {
    let rig = Rig::new();
    let card = {
        rig.rule("/p", build_to("codex"));
        rig.card("build", "t")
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
    let card = rig.card("build", "t");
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
    let card = rig.card("build", "t");
    assert_eq!(rig.detail(card)["card"]["assignee"], "claude-code");

    let rig = Rig::new();
    rig.session("codex");
    let mut absent = build_to("goose");
    absent["fallback"] = json!(true);
    rig.rule("/p", absent);
    rig.rule(GLOBAL, build_to("codex"));
    let card = rig.card("build", "t");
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
        json!({ "project": "/p", "stage": "build", "title": "t", "deliverable": "d" }),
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
    let card = rig.card("build", "t");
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
    let first = rig.card("build", "one");
    let second = rig.card("build", "two");
    assert_eq!(rig.detail(first)["card"]["assignee"], "codex");
    assert_eq!(rig.detail(second)["card"]["assignee"], "claude-code");
    let third = rig.card("build", "three");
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
    let card = rig.card("build", "t");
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
fn a_new_rule_routes_the_cards_already_queued() {
    let rig = Rig::new();
    rig.session("codex");
    let card = rig.card("build", "t");
    assert_eq!(rig.status(card), "queued");
    rig.rule("/p", build_to("codex"));
    assert_eq!(rig.status(card), "assigned");
}

#[test]
fn suggestions_are_accepted_or_rejected_only_by_the_user_and_order_can_change() {
    let rig = Rig::new();
    let orchestrator = rig.ok(
        "sync_start",
        json!({ "agent": "orchestrator", "cwd": "/p", "project": "/p", "origin": "vyne_acp" }),
    )["session_id"]
        .as_i64()
        .unwrap();
    rig.session("codex");
    let suggested = rig.ok(
        "propose_rule",
        json!({
            "session_id": orchestrator, "name": "tests to codex", "stage": "test",
            "allow": [{ "agent": "codex" }], "evidence": "five passes",
        }),
    )["rule_id"]
        .as_i64()
        .unwrap();
    assert_eq!(rig.rules("suggested").len(), 1);
    // Suggested: it routes nothing.
    let card = rig.card("test", "t");
    assert_eq!(rig.status(card), "queued");
    // The orchestrator cannot decide it: the status command is not its tool.
    assert!(
        rig.engine
            .call("board.set_rule_status", json!({ "rule_id": suggested }))
            .is_err()
    );
    rig.ok(
        "board.set_rule_status",
        json!({ "rule_id": suggested, "status": "active" }),
    );
    assert_eq!(rig.status(card), "assigned");
    assert_eq!(rig.rules("suggested").len(), 0);
    assert_eq!(rig.rules("active")[0]["author"], "orchestrator");

    let a = rig.rule("/p", build_to("codex"));
    let b = rig.rule("/p", build_to("aider"));
    let order = |rig: &Rig| -> Vec<i64> {
        rig.rules("active")
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(order(&rig), [suggested, a, b]);
    rig.ok("board.move_rule", json!({ "rule_id": b, "by": -1 }));
    assert_eq!(order(&rig), [suggested, b, a]);
    rig.ok("board.move_rule", json!({ "rule_id": suggested, "by": -1 }));
    assert_eq!(order(&rig), [suggested, b, a], "the first cannot go higher");
    rig.ok(
        "board.set_rule_status",
        json!({ "rule_id": b, "status": "rejected" }),
    );
    assert_eq!(rig.rules("rejected").len(), 1);
    rig.ok("board.delete_rule", json!({ "rule_id": b }));
    assert_eq!(rig.rules("rejected").len(), 0);
}

#[test]
fn a_bad_rule_is_refused_and_rules_export_and_import_round_trip() {
    let rig = Rig::new();
    let why = rig
        .engine
        .call(
            "board.add_rule",
            json!({ "project": "/p", "rule": { "name": "x", "allow": [] } }),
        )
        .unwrap_err();
    assert!(why.contains("allows at least one agent"), "{why}");
    rig.rule("/p", build_to("codex"));
    let out = rig.ok("board.rules_export", json!({ "project": "/p" }));
    assert_eq!(out["rules"].as_array().unwrap().len(), 1);
    let imported = rig.ok(
        "board.rules_import",
        json!({ "project": "/p", "rules": out["rules"] }),
    );
    assert_eq!(imported["rule_ids"].as_array().unwrap().len(), 1);
    assert_eq!(rig.rules("active").len(), 2);
    let why = rig
        .engine
        .call(
            "board.rules_import",
            json!({ "project": "/p", "rules": [build_to("a"), { "name": "", "allow": [{ "agent": "b" }] }] }),
        )
        .unwrap_err();
    assert!(why.contains("rule 2"), "{why}");
    assert_eq!(
        rig.rules("active").len(),
        2,
        "nothing of a bad batch is kept"
    );
}

#[test]
fn the_preview_the_coverage_and_the_draft_say_what_the_rules_do() {
    let rig = Rig::new();
    rig.session("codex");
    let id = rig.rule("/p", build_to("codex"));
    let seen = rig.ok(
        "board.rule_preview",
        json!({ "project": "/p", "stage": "build" }),
    );
    assert_eq!(seen["resolution"]["by"], "rule");
    assert_eq!(seen["matched"][0]["id"], id);
    let seen = rig.ok(
        "board.rule_preview",
        json!({ "project": "/p", "stage": "test" }),
    );
    assert_eq!(seen["resolution"]["by"], "orchestrator");

    let _build = rig.card("build", "b");
    let loose = rig.card("test", "t");
    let cover = rig.ok("board.rule_coverage", json!({ "project": "/p" }));
    assert_eq!(
        cover["stages"]["build"],
        json!({ "cards": 1, "covered": 1 })
    );
    assert_eq!(cover["stages"]["test"], json!({ "cards": 1, "covered": 0 }));
    assert_eq!(cover["uncovered"][0]["id"], loose);
    assert_eq!(cover["rules"][0]["wins"], 1);

    let built = rig.card("build", "Fix: broken");
    let draft = rig.ok("board.rule_draft", json!({ "card_id": built }));
    assert_eq!(draft["rule"]["stage"], "build");
    assert_eq!(draft["rule"]["kind"], "fix");
    assert_eq!(draft["rule"]["allow"][0]["agent"], "codex");
    assert!(
        rig.engine
            .call("board.rule_draft", json!({ "card_id": loose }))
            .is_err()
    );
}

#[test]
fn deliverables_are_kept_counted_and_removed_only_when_no_card_uses_them() {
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
    rig.ok(
        "board.add_card",
        json!({ "project": "/p", "stage": "build", "title": "t", "deliverable": "export" }),
    );
    let listed = rig.ok("board.deliverables", json!({ "project": "/p" }));
    assert_eq!(listed["deliverables"][0]["title"], "Export 2");
    assert_eq!(listed["deliverables"][0]["cards"], 1);
    assert!(
        rig.engine
            .call(
                "board.remove_deliverable",
                json!({ "project": "/p", "slug": "export" })
            )
            .is_err()
    );
    rig.time.store(5_000, Ordering::SeqCst);
}

#[test]
fn an_approved_plans_cards_are_routed_by_their_tags_and_files() {
    let rig = Rig::new();
    let orchestrator = rig.ok(
        "sync_start",
        json!({ "agent": "orchestrator", "cwd": "/p", "project": "/p", "origin": "vyne_acp" }),
    )["session_id"]
        .as_i64()
        .unwrap();
    rig.session("codex");
    rig.rule(
        "/p",
        json!({ "name": "ui", "tags": ["ui"], "files": ["src/ui/**"], "allow": [{ "agent": "codex" }] }),
    );
    let plan = rig.ok(
        "submit_plan",
        json!({
            "session_id": orchestrator, "title": "Screen",
            "items": [
                { "title": "Draw", "tags": ["ui"], "files": ["src/ui/a.rs"] },
                { "title": "Store", "tags": ["db"] },
            ],
        }),
    )["plan_id"]
        .as_i64()
        .unwrap();
    let cards = rig.ok("board.approve_plan", json!({ "plan_id": plan }))["cards"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rig.status(cards[0].as_i64().unwrap()), "assigned");
    assert_eq!(rig.status(cards[1].as_i64().unwrap()), "queued");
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

// ---- drafts, moves and project isolation ----

impl Rig {
    fn draft(&self, project: &str, stage: &str, title: &str) -> i64 {
        self.ok(
            "board.add_card",
            json!({ "project": project, "stage": stage, "title": title, "draft": true }),
        )["card"]["id"]
            .as_i64()
            .unwrap()
    }

    fn titles(&self, project: &str, stage: &str) -> Vec<String> {
        let all = self.ok("board.cards", json!({ "project": project }));
        all["cards"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["stage"] == stage)
            .map(|c| c["title"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[test]
fn a_draft_is_never_routed_offered_or_claimed_until_promoted() {
    let rig = Rig::new();
    let session = rig.session("codex");
    rig.rule("/p", build_to("codex"));
    let card = rig.draft("/p", "build", "Not yet");
    assert_eq!(rig.status(card), "draft");
    assert!(rig.detail(card)["card"]["assignee"].is_null());
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(work["cards"], json!([]));
    assert!(
        rig.engine
            .call("claim", json!({ "session_id": session, "card_id": card }))
            .is_err()
    );
    // Promoting it is a move out of the drafts: the rules route it, and it is offered.
    rig.ok(
        "board.move_card",
        json!({ "card_id": card, "stage": "build", "draft": false }),
    );
    assert_eq!(rig.status(card), "assigned");
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(work["cards"][0]["id"], card);
    // And back among the drafts, it loses its agent.
    rig.ok(
        "board.move_card",
        json!({ "card_id": card, "stage": "build", "draft": true }),
    );
    assert_eq!(rig.status(card), "draft");
    assert!(rig.detail(card)["card"]["assignee"].is_null());
}

#[test]
fn moving_a_card_orders_its_stage_and_a_new_stage_routes_it_again() {
    let rig = Rig::new();
    rig.session("codex");
    rig.rule("/p", build_to("codex"));
    let a = rig.card("plan", "a");
    let b = rig.card("plan", "b");
    let c = rig.card("plan", "c");
    rig.ok(
        "board.move_card",
        json!({ "card_id": c, "stage": "plan", "before": a }),
    );
    assert_eq!(rig.titles("/p", "plan"), ["c", "a", "b"]);
    rig.ok("board.move_card", json!({ "card_id": b, "stage": "build" }));
    assert_eq!(rig.titles("/p", "plan"), ["c", "a"]);
    assert_eq!(rig.titles("/p", "build"), ["b"]);
    assert_eq!(rig.detail(b)["card"]["assignee"], "codex");
    // A held card keeps its stage.
    let session = rig.session("codex");
    rig.ok("claim", json!({ "session_id": session, "card_id": b }));
    assert!(
        rig.engine
            .call("board.move_card", json!({ "card_id": b, "stage": "test" }))
            .is_err()
    );
    let _ = (a, c);
}

#[test]
fn what_is_attached_to_a_draft_reaches_the_agent_once_it_is_promoted() {
    let rig = Rig::new();
    let session = rig.session("codex");
    rig.rule("/p", build_to("codex"));
    let card = rig.draft("/p", "build", "Later");
    rig.ok(
        "board.attach",
        json!({ "card_id": card, "url": "https://example.com/a" }),
    );
    assert_eq!(
        rig.ok("next_work", json!({ "session_id": session }))["cards"],
        json!([])
    );
    // A file needs the project's folder to be kept in, which this project has not.
    let here = std::env::current_exe().unwrap();
    assert!(
        rig.engine
            .call(
                "board.attach",
                json!({ "card_id": card, "path": here.to_string_lossy() })
            )
            .is_err()
    );
    rig.ok(
        "board.move_card",
        json!({ "card_id": card, "stage": "build", "draft": false }),
    );
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(
        work["cards"][0]["attachments"][0]["body"],
        "https://example.com/a"
    );
    assert_eq!(work["cards"][0]["attachments"][0]["project"], "/p");
}

#[test]
fn projects_see_and_touch_only_their_own_cards() {
    let rig = Rig::new();
    let a_card = rig.card("build", "in p");
    let other = rig.ok(
        "board.add_card",
        json!({ "project": "/q", "stage": "build", "title": "in q", "assignee": "codex" }),
    )["card"]["id"]
        .as_i64()
        .unwrap();
    // A card moves only among its own project's cards.
    assert!(
        rig.engine
            .call(
                "board.move_card",
                json!({ "card_id": a_card, "stage": "build", "before": other }),
            )
            .is_err()
    );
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
    // Each project keeps its own import settings.
    let mut changed = rig.ok("board.import_settings", json!({ "project": "/p" }));
    changed["depth"] = json!(7);
    rig.ok(
        "board.set_import_settings",
        json!({ "project": "/p", "settings": changed }),
    );
    assert_eq!(
        rig.ok("board.import_settings", json!({ "project": "/p" }))["depth"],
        7
    );
    assert_ne!(
        rig.ok("board.import_settings", json!({ "project": "/q" }))["depth"],
        7
    );
}

#[test]
fn a_draft_keeps_the_agent_chosen_and_goes_to_it_once_promoted() {
    let rig = Rig::new();
    let session = rig.session("claude");
    rig.rule("/p", build_to("codex"));
    let card = rig.draft("/p", "build", "Ready later");
    rig.ok(
        "board.assign",
        json!({ "card_id": card, "agent": "claude" }),
    );
    // Still a draft: nobody is offered it yet.
    assert_eq!(rig.status(card), "draft");
    assert_eq!(rig.detail(card)["card"]["assignee"], "claude");
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(work["cards"], json!([]));
    // Promoted, it goes to the agent chosen, not to the rule's.
    rig.ok(
        "board.move_card",
        json!({ "card_id": card, "stage": "build", "draft": false }),
    );
    assert_eq!(rig.status(card), "assigned");
    assert_eq!(rig.detail(card)["card"]["assignee"], "claude");
    let work = rig.ok("next_work", json!({ "session_id": session }));
    assert_eq!(work["cards"][0]["id"], card);
    // With no session of that agent, it waits for one, which the Board starts.
    let other = rig.draft("/p", "build", "For codex");
    rig.ok(
        "board.assign",
        json!({ "card_id": other, "agent": "codex", "model": "gpt-5" }),
    );
    rig.ok(
        "board.move_card",
        json!({ "card_id": other, "stage": "build", "draft": false }),
    );
    assert_eq!(rig.status(other), "waiting_for_agent");
    assert_eq!(rig.detail(other)["card"]["assignee"], "codex");
    let starts = rig.ok("board.wake", json!({ "tabs": [] }))["starts"].clone();
    assert_eq!(starts[0]["agent"], "codex", "{starts}");
    assert_eq!(starts[0]["model"], "gpt-5", "{starts}");
}
