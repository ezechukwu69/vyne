//! Rules, deliverables, plans, import, and the settings of the orchestrator, from the keyboard.

use board_core::{Allow, PlanItem, PlanOutput, Rule, RuleStatus, Stage};

use super::tests::{press, question, state, type_text};
use super::*;
use crate::views::{CandidateView, DeliverableView, PlanView, RuleView};

fn rule_view(id: i64, name: &str, status: RuleStatus) -> RuleView {
    RuleView {
        id,
        global: false,
        author: "user".into(),
        status,
        rule: Rule {
            name: name.into(),
            allow: vec![Allow {
                agent: "claude-code".into(),
                model: None,
            }],
            ..Rule::default()
        },
    }
}

/// The state on the Rules screen with these rules, and its fetch taken.
fn rules_state(rules: Vec<RuleView>) -> State {
    let mut s = state();
    press(&mut s, "3");
    assert_eq!(s.screen, Section::Rules);
    assert_eq!(
        s.take_jobs(),
        [Job::Rules {
            project: "/dev/vyne".into()
        }]
    );
    s.apply(Reply::Rules(Ok(rules)));
    s
}

fn only_call(s: &mut State) -> (&'static str, Value) {
    let mut jobs = s.take_jobs();
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    match jobs.remove(0) {
        Job::Call { tool, args, .. } => (tool, args),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_suggested_rule_is_accepted_or_rejected_only_by_a_key() {
    let mut s = rules_state(vec![
        rule_view(1, "active one", RuleStatus::Active),
        rule_view(2, "suggested two", RuleStatus::Suggested),
        rule_view(3, "suggested three", RuleStatus::Suggested),
    ]);
    // Nothing is accepted by arriving: the suggestions wait on their own tab.
    assert_eq!(s.rules_shown().len(), 1);
    press(&mut s, "a");
    assert!(
        s.take_jobs().is_empty(),
        "a is only for a rule not yet active"
    );
    press(&mut s, "]");
    assert_eq!(s.rules.tab, RulesTab::Suggested);
    press(&mut s, "j a");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.set_rule_status");
    assert_eq!(args, json!({ "rule_id": 3, "status": "active" }));
    press(&mut s, "k r");
    let (_, args) = only_call(&mut s);
    assert_eq!(args, json!({ "rule_id": 2, "status": "rejected" }));
}

#[test]
fn rules_are_reordered_turned_off_and_deleted_with_two_presses() {
    let mut s = rules_state(vec![
        rule_view(1, "first", RuleStatus::Active),
        rule_view(2, "second", RuleStatus::Active),
    ]);
    press(&mut s, "K");
    assert!(s.take_jobs().is_empty(), "the first cannot move up");
    press(&mut s, "J");
    let (tool, args) = only_call(&mut s);
    assert_eq!(
        (tool, args),
        ("board.move_rule", json!({ "rule_id": 1, "by": 1 }))
    );
    assert_eq!(s.list, 1);
    press(&mut s, "J");
    assert!(s.take_jobs().is_empty(), "the last cannot move down");
    press(&mut s, "d");
    assert_eq!(
        only_call(&mut s).1,
        json!({ "rule_id": 2, "status": "disabled" })
    );
    press(&mut s, "x");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "x");
    assert_eq!(
        only_call(&mut s),
        ("board.delete_rule", json!({ "rule_id": 2 }))
    );
}

#[test]
fn a_rule_is_made_in_the_form_and_saved_only_when_it_is_valid() {
    let mut s = rules_state(vec![]);
    press(&mut s, "n");
    assert!(s.rules.editor.is_some());
    press(&mut s, "s");
    assert!(
        s.take_jobs().is_empty(),
        "a rule with no name or agent is refused"
    );
    assert!(!s.message.is_empty());
    assert!(s.rules.editor.is_some());
    press(&mut s, "enter");
    type_text(&mut s, "ui to claude");
    press(&mut s, "enter");
    // Stage flips: any, then plan, then build.
    press(&mut s, "j j enter enter");
    assert_eq!(
        s.rules.editor.as_ref().unwrap().rule.stage,
        Some(Stage::Build)
    );
    // Allow, the ninth field.
    press(&mut s, "j j j j j j enter");
    type_text(&mut s, "claude-code:opus codex");
    press(&mut s, "enter s");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.add_rule");
    assert_eq!(args["project"], "/dev/vyne");
    assert_eq!(args["rule"]["name"], "ui to claude");
    assert_eq!(args["rule"]["stage"], "build");
    assert_eq!(
        args["rule"]["allow"][0],
        json!({ "agent": "claude-code", "model": "opus" })
    );
    assert_eq!(args["rule"]["allow"][1]["agent"], "codex");
    assert!(s.rules.editor.is_none());
}

#[test]
fn a_global_rule_is_saved_under_the_star() {
    let mut s = rules_state(vec![]);
    press(&mut s, "n j enter");
    assert!(s.rules.editor.as_ref().unwrap().global);
    press(&mut s, "k enter");
    type_text(&mut s, "all");
    press(&mut s, "enter j j j j j j j j enter");
    type_text(&mut s, "codex");
    press(&mut s, "enter s");
    assert_eq!(only_call(&mut s).1["project"], "*");
}

#[test]
fn the_preview_asks_what_a_card_like_this_would_get() {
    let mut s = rules_state(vec![rule_view(1, "one", RuleStatus::Active)]);
    press(&mut s, "p");
    type_text(&mut s, "stage=build tags=ui,db attempt=2 kind=fix");
    press(&mut s, "enter");
    match s.take_jobs().as_slice() {
        [Job::Preview { project, args }] => {
            assert_eq!(project, "/dev/vyne");
            assert_eq!(args["stage"], "build");
            assert_eq!(args["tags"], json!(["ui", "db"]));
            assert_eq!(args["attempt"], 2);
            assert_eq!(args["kind"], "fix");
        }
        other => panic!("{other:?}"),
    }
    s.apply(Reply::Preview(Ok(vec!["rule \"one\" wins".into()])));
    assert_eq!(s.rules.pane, Pane::Preview);
    assert_eq!(s.rules.preview.len(), 1);
    press(&mut s, "escape");
    assert_eq!(s.rules.pane, Pane::List);
    // A word it does not know is said, and the line stays to be mended.
    press(&mut s, "p");
    type_text(&mut s, "colour=red");
    press(&mut s, "enter");
    assert!(s.take_jobs().is_empty());
    assert!(matches!(s.mode, Mode::Typing(Target::Preview, _)));
}

#[test]
fn coverage_and_the_files_are_asked_for() {
    let mut s = rules_state(vec![]);
    press(&mut s, "c");
    assert_eq!(
        s.take_jobs(),
        [Job::Coverage {
            project: "/dev/vyne".into()
        }]
    );
    assert_eq!(s.rules.pane, Pane::Coverage);
    press(&mut s, "escape E");
    assert_eq!(
        s.take_jobs(),
        [Job::RulesExport {
            project: "/dev/vyne".into(),
            path: "/dev/vyne/.vyne/board-rules.json".into()
        }]
    );
    press(&mut s, "I");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::RulesImport { .. }]
    ));
}

#[test]
fn turn_into_rule_drafts_a_rule_of_the_card_and_opens_the_form() {
    let mut s = state();
    press(&mut s, "l enter");
    s.take_jobs();
    press(&mut s, "u");
    assert_eq!(s.take_jobs(), [Job::RuleDraft(CardId(2))]);
    s.apply(Reply::Draft(Ok(Rule {
        name: "build cards go to claude-code".into(),
        ..Rule::default()
    })));
    assert_eq!(s.screen, Section::Rules);
    assert_eq!(
        s.rules.editor.as_ref().unwrap().rule.name,
        "build cards go to claude-code"
    );
    assert!(
        s.rules.editor.as_ref().unwrap().id.is_none(),
        "saving adds it"
    );
}

#[test]
fn the_user_approves_the_agent_a_rule_proposed() {
    let mut s = state();
    press(&mut s, "l enter");
    s.take_jobs();
    let mut detail = question(2);
    detail.questions.clear();
    detail.assignment = Some(board_core::Assignment {
        source: board_core::AssignSource::Rule(4),
        agent: "codex".into(),
        model: None,
        reason: "rule asks approval".into(),
        confidence: 100,
        alternatives: vec![],
    });
    s.apply(Reply::Detail(CardId(2), Ok(detail)));
    press(&mut s, "y");
    let (tool, args) = only_call(&mut s);
    assert_eq!(
        (tool, args),
        ("board.assign", json!({ "card_id": 2, "agent": "codex" }))
    );
    // A card that waits for nothing says so.
    press(&mut s, "h");
    s.take_jobs();
    press(&mut s, "y");
    assert!(s.take_jobs().is_empty());
}

fn deliverable(slug: &str) -> DeliverableView {
    DeliverableView {
        item: board_core::Deliverable {
            slug: slug.into(),
            title: slug.into(),
            ..board_core::Deliverable::default()
        },
        cards: 2,
        completed: 1,
    }
}

fn work_state(work: Work) -> State {
    let mut s = state();
    press(&mut s, "4");
    assert_eq!(s.screen, Section::Deliverables);
    assert_eq!(
        s.take_jobs(),
        [Job::Work {
            project: "/dev/vyne".into()
        }]
    );
    s.apply(Reply::Work(Ok(work)));
    s
}

#[test]
fn a_deliverable_is_made_edited_and_removed_from_the_keyboard() {
    let mut s = work_state(Work {
        deliverables: vec![deliverable("login")],
        ..Work::default()
    });
    press(&mut s, "n s");
    assert!(s.take_jobs().is_empty(), "a deliverable needs a title");
    press(&mut s, "enter");
    type_text(&mut s, "Login page");
    press(&mut s, "enter j j j j enter");
    type_text(&mut s, "codex");
    press(&mut s, "enter s");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.set_deliverable");
    assert_eq!(args["project"], "/dev/vyne");
    assert_eq!(args["deliverable"]["slug"], "login-page");
    assert_eq!(args["deliverable"]["agent"], "codex");
    // An existing one keeps its slug.
    press(&mut s, "e enter ctrl-u");
    type_text(&mut s, "Sign in");
    press(&mut s, "enter s");
    assert_eq!(only_call(&mut s).1["deliverable"]["slug"], "login");
    press(&mut s, "x");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "x");
    assert_eq!(
        only_call(&mut s),
        (
            "board.remove_deliverable",
            json!({ "slug": "login", "project": "/dev/vyne" })
        )
    );
}

#[test]
fn a_deliverable_s_agent_model_and_host_are_chosen_from_menus() {
    let mut s = work_state(Work::default());
    // The model is an agent's: with none chosen it says so.
    press(&mut s, "n j j j j j enter");
    assert!(
        s.message.contains("choose the agent first"),
        "{}",
        s.message
    );
    press(&mut s, "k enter");
    let Mode::Menu(menu) = &s.mode else {
        panic!("{:?}", s.mode)
    };
    assert!(
        menu.items[0].starts_with("by the rules"),
        "{:?}",
        menu.items
    );
    type_text(&mut s, "claude-code");
    press(&mut s, "enter j enter");
    let Mode::Menu(menu) = &s.mode else {
        panic!("{:?}", s.mode)
    };
    assert!(menu.items.iter().any(|i| i == "opus"), "{:?}", menu.items);
    type_text(&mut s, "opus");
    press(&mut s, "enter j enter");
    assert_eq!(s.take_jobs(), [Job::Machines(None)]);
    s.apply(Reply::Machines(None, vec![]));
    type_text(&mut s, "local");
    press(&mut s, "enter");
    let editor = s.work.editor.as_ref().unwrap();
    assert_eq!(
        (editor.value(4), editor.value(5), editor.value(6)),
        ("claude-code".into(), "opus".into(), "local".into())
    );
    // Another agent takes the model away; "other…" types one.
    press(&mut s, "k k enter");
    type_text(&mut s, "codex");
    press(&mut s, "enter");
    assert_eq!(s.work.editor.as_ref().unwrap().value(5), "");
    press(&mut s, "j enter");
    type_text(&mut s, "other");
    press(&mut s, "enter");
    assert!(matches!(
        s.mode,
        Mode::Typing(Target::DeliverableField(5), _)
    ));
}

fn plan(id: i64, status: &str, items: usize) -> PlanView {
    PlanView {
        id,
        status: status.into(),
        plan: PlanOutput {
            title: format!("plan {id}"),
            description: String::new(),
            criteria: vec![],
            tags: vec![],
            items: (0..items)
                .map(|i| PlanItem {
                    title: format!("item {i}"),
                    detail: String::new(),
                    files: vec![],
                    tags: vec![],
                    after: None,
                })
                .collect(),
        },
        cards: vec![],
    }
}

#[test]
fn a_plan_makes_cards_only_when_the_user_approves_its_items() {
    let mut s = work_state(Work {
        plans: vec![plan(7, "proposed", 3), plan(8, "approved", 1)],
        ..Work::default()
    });
    press(&mut s, "]");
    assert_eq!(s.work.tab, WorkTab::Plans);
    // Items 0 and 2 picked: only those.
    press(&mut s, "space j j space k k a");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.approve_plan");
    assert_eq!(args, json!({ "plan_id": 7, "items": [0, 2] }));
    // Nothing picked: the whole plan.
    s.work.picked.clear();
    press(&mut s, "a");
    assert_eq!(
        only_call(&mut s).1,
        json!({ "plan_id": 7, "items": [0, 1, 2] })
    );
    // A plan already approved is not approved again.
    press(&mut s, "j j j a");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "k k k r");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "r");
    assert_eq!(
        only_call(&mut s),
        ("board.reject_plan", json!({ "plan_id": 7 }))
    );
}

fn candidate(name: &str, confidence: u8) -> CandidateView {
    CandidateView {
        fingerprint: name.into(),
        state: "pending".into(),
        class: "todo".into(),
        becomes: "card (build)".into(),
        title: format!("title {name}"),
        detail: String::new(),
        group: "docs".into(),
        confidence,
        tags: vec![],
        sources: vec!["PLAN.md:3".into()],
    }
}

fn import_state() -> State {
    let mut s = work_state(Work {
        candidates: vec![candidate("a", 90), candidate("b", 60), candidate("c", 85)],
        ..Work::default()
    });
    press(&mut s, "] ]");
    assert_eq!(s.work.tab, WorkTab::Import);
    s
}

#[test]
fn import_candidates_are_accepted_rejected_merged_and_split() {
    let mut s = import_state();
    press(&mut s, "a");
    assert_eq!(
        only_call(&mut s),
        (
            "board.import_accept",
            json!({ "project": "/dev/vyne", "fingerprints": ["a"] })
        )
    );
    press(&mut s, "j x");
    assert_eq!(only_call(&mut s).1["fingerprints"], json!(["b"]));
    // Marked ones are what a choice applies to.
    press(&mut s, "k space j j space m");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.import_merge");
    assert_eq!(args["fingerprints"], json!(["a", "c"]));
    assert!(s.work.marked.is_empty());
    press(&mut s, "m");
    assert!(s.take_jobs().is_empty(), "a merge needs two");
    press(&mut s, "e ctrl-u");
    type_text(&mut s, "better");
    press(&mut s, "enter");
    assert_eq!(only_call(&mut s).1["title"], "better");
    press(&mut s, "S");
    type_text(&mut s, "one");
    press(&mut s, "enter");
    assert!(s.take_jobs().is_empty(), "a split needs two parts");
    type_text(&mut s, "; two");
    press(&mut s, "enter");
    assert_eq!(only_call(&mut s).1["titles"], json!(["one", "two"]));
}

#[test]
fn bulk_accept_names_how_many_and_takes_a_second_press() {
    let mut s = import_state();
    press(&mut s, "A");
    assert!(s.take_jobs().is_empty());
    assert!(s.message.contains('2'), "{}", s.message);
    press(&mut s, "A");
    let (tool, args) = only_call(&mut s);
    assert_eq!(
        (tool, args),
        (
            "board.import_accept_above",
            json!({ "project": "/dev/vyne", "threshold": 80 })
        )
    );
    press(&mut s, "+");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.set_import_settings");
    assert_eq!(args["settings"]["threshold"], 85);
    press(&mut s, "s");
    assert_eq!(only_call(&mut s).0, "board.import_scan");
}

fn at_setting(s: &mut State, row: SettingRow) {
    press(s, "7");
    s.take_jobs();
    s.list = s
        .settings_rows()
        .iter()
        .position(|r| *r == row)
        .expect("the row is there");
}

#[test]
fn the_orchestrator_and_import_settings_are_edited_in_the_settings_screen() {
    let mut s = state();
    assert!(!s.snapshot.orchestrator.enabled);
    at_setting(&mut s, SettingRow::OrchEnabled);
    press(&mut s, "enter");
    let (tool, args) = only_call(&mut s);
    assert_eq!(tool, "board.set_orchestrator_settings");
    assert_eq!(args["settings"]["enabled"], true);
    at_setting(&mut s, SettingRow::Orch("confidence"));
    press(&mut s, "enter ctrl-u");
    type_text(&mut s, "55");
    press(&mut s, "enter");
    assert_eq!(only_call(&mut s).1["settings"]["confidence_threshold"], 55);
    at_setting(&mut s, SettingRow::Orch("timeout"));
    press(&mut s, "enter ctrl-u");
    type_text(&mut s, "many");
    press(&mut s, "enter");
    assert!(s.take_jobs().is_empty());
    assert!(matches!(
        s.mode,
        Mode::Typing(Target::Setting("timeout"), _)
    ));
    press(&mut s, "escape");
    at_setting(&mut s, SettingRow::Orch("agent"));
    press(&mut s, "enter");
    type_text(&mut s, "claude-code");
    press(&mut s, "enter");
    assert_eq!(only_call(&mut s).1["settings"]["agent"], "claude-code");
    at_setting(&mut s, SettingRow::ImportSource("history"));
    press(&mut s, "enter");
    let sources = only_call(&mut s).1["settings"]["sources"].clone();
    assert_eq!(sources.as_array().unwrap().len(), 5);
    assert!(!sources.to_string().contains("history"));
    at_setting(&mut s, SettingRow::ImportAuto);
    press(&mut s, "space");
    assert_eq!(only_call(&mut s).1["settings"]["auto_accept"], true);
}

#[test]
fn a_list_screen_asks_again_when_something_changed_and_a_form_keeps_its_digits() {
    let mut s = rules_state(vec![rule_view(1, "one", RuleStatus::Active)]);
    s.apply(Reply::Done(Ok("done".into())));
    assert_eq!(
        s.take_jobs(),
        [Job::Rules {
            project: "/dev/vyne".into()
        }]
    );
    press(&mut s, "n");
    press(&mut s, "5");
    assert_eq!(
        s.screen,
        Section::Rules,
        "a digit in the form does not leave the screen"
    );
}

#[test]
fn the_api_key_is_typed_once_for_the_keychain_and_removed_with_x() {
    let mut s = state();
    press(&mut s, "7");
    assert_eq!(s.take_jobs(), [Job::KeyStatus]);
    s.apply(Reply::Key(true));
    assert_eq!(s.api_key, Some(true));
    at_setting(&mut s, SettingRow::OrchKey);
    press(&mut s, "enter");
    assert!(matches!(s.mode, Mode::Typing(Target::ApiKey, _)));
    type_text(&mut s, "sk-test");
    press(&mut s, "enter");
    assert_eq!(s.take_jobs(), [Job::SetKey("sk-test".into())]);
    press(&mut s, "x");
    assert_eq!(s.take_jobs(), [Job::ClearKey]);
    // The backend row switches between Vyne's agent and the provider API.
    at_setting(&mut s, SettingRow::OrchBackend);
    press(&mut s, "enter");
    assert_eq!(only_call(&mut s).1["settings"]["backend"], "direct_api");
}

#[test]
fn the_knowledge_screen_exports_markdown_or_json() {
    let mut s = state();
    press(&mut s, "6");
    s.take_jobs();
    press(&mut s, "e");
    assert_eq!(
        s.take_jobs(),
        [Job::Export {
            project: "/dev/vyne".into(),
            format: "markdown"
        }]
    );
    press(&mut s, "E");
    assert_eq!(
        s.take_jobs(),
        [Job::Export {
            project: "/dev/vyne".into(),
            format: "json"
        }]
    );
}
