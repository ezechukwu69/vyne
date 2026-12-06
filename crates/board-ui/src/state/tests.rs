//! The keyboard drives every screen: these press keys and read what the state asks for.

use board_core::{Origin, ProjectInfo, Question, QuestionId, Session, SessionId, Stage};

use super::*;
use crate::model::Column;

fn card(id: i64, stage: Stage, status: Status) -> Card {
    let mut card = Card::new(
        CardId(id),
        ProjectId("/p".into()),
        stage,
        &format!("card {id}"),
        "",
        0,
    );
    card.status = status;
    card
}

fn project(name: &str) -> ProjectInfo {
    ProjectInfo {
        id: ProjectId(format!("/dev/{name}")),
        name: name.to_owned(),
        root: format!("/dev/{name}").into(),
    }
}

/// A board with a queued card, a card that needs the user and a failed one.
pub(super) fn state() -> State {
    let mut state = State::new(None, None);
    let mut snapshot = Snapshot {
        cards: vec![
            card(1, Stage::Build, Status::Queued),
            card(2, Stage::Build, Status::NeedsYou),
            card(3, Stage::Test, Status::Failed),
        ],
        projects: vec![project("vyne"), project("notes")],
        ..Snapshot::default()
    };
    snapshot.sessions.push(Session {
        id: SessionId(1),
        agent: "claude-code".into(),
        origin: Origin::External,
        model: None,
        cwd: "/p".into(),
        project: None,
        started_ms: 0,
        heartbeat_ms: 0,
        ended_ms: None,
        tab: None,
    });
    state.apply(Reply::Polled(Ok(Polled {
        seq: 5,
        snapshot: Some(snapshot),
        ..Polled::default()
    })));
    state
}

pub(super) fn press(state: &mut State, keys: &str) {
    for word in keys.split(' ') {
        let key = match word {
            "ctrl-x" => Key::ctrl("x"),
            "ctrl-p" => Key::ctrl("p"),
            "ctrl-u" => Key::ctrl("u"),
            "space" => Key {
                name: "space".into(),
                text: Some(" ".into()),
                ..Key::default()
            },
            other => Key::new(other),
        };
        state.key(&key);
    }
}

pub(super) fn type_text(state: &mut State, text: &str) {
    for c in text.chars() {
        state.key(&Key::new(&c.to_string()));
    }
}

pub(super) fn question(card: i64) -> Detail {
    Detail {
        worktree: None,
        runs_on: None,
        assignment: None,
        attachments: vec![],
        steps: vec![],
        questions: vec![Question {
            id: QuestionId(1),
            card: CardId(card),
            session: SessionId(1),
            text: "start the engine?".into(),
            answer: None,
            asked_ms: 0,
            answered_ms: None,
        }],
    }
}

#[test]
fn focus_starts_on_a_card_and_the_arrows_and_vi_keys_move_it() {
    let mut s = state();
    assert_eq!(s.focus, Some(CardId(1)));
    press(&mut s, "l");
    assert_eq!(s.focus, Some(CardId(2)));
    press(&mut s, "j");
    assert_eq!(s.focus, Some(CardId(3)));
    press(&mut s, "k h");
    assert_eq!(s.focus, Some(CardId(1)));
    press(&mut s, "right down");
    assert_eq!(s.focus, Some(CardId(3)));
}

#[test]
fn a_question_is_answered_from_the_keyboard() {
    let mut s = state();
    press(&mut s, "l enter");
    assert_eq!(s.take_jobs(), [Job::Detail(CardId(2))]);
    // The detail comes with an open question, which puts the answer box in front.
    s.apply(Reply::Detail(CardId(2), Ok(question(2))));
    assert!(matches!(s.mode, Mode::Typing(Target::Answer, _)));
    // While typing, a command's letter is only a letter.
    type_text(&mut s, "rq yes");
    press(&mut s, "enter");
    let jobs = s.take_jobs();
    assert_eq!(
        jobs,
        [Job::Call {
            tool: "board.answer",
            args: json!({ "card_id": 2, "answer": "rq yes" }),
            done: "answered".into()
        }]
    );
    assert_eq!(s.mode, Mode::Normal);
}

#[test]
fn escape_leaves_the_answer_box_and_i_returns_to_it() {
    let mut s = state();
    press(&mut s, "l enter");
    s.take_jobs();
    s.apply(Reply::Detail(CardId(2), Ok(question(2))));
    press(&mut s, "escape");
    assert_eq!(s.mode, Mode::Normal);
    assert!(s.panel.is_some());
    press(&mut s, "i");
    assert!(matches!(s.mode, Mode::Typing(Target::Answer, _)));
    // An empty answer is not sent.
    press(&mut s, "enter");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "escape q");
    assert!(s.panel.is_none());
}

#[test]
fn only_a_failed_card_is_retried() {
    let mut s = state();
    press(&mut s, "enter r");
    assert!(s.take_jobs().iter().all(|j| matches!(j, Job::Detail(_))));
    assert!(s.message.contains("only a failed card"));
    press(&mut s, "l j r");
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(|j| matches!(
            j,
            Job::Call {
                tool: "board.retry",
                ..
            }
        )),
        "{jobs:?}"
    );
}

#[test]
fn cancelling_takes_two_presses_and_any_other_key_keeps_the_card() {
    let mut s = state();
    press(&mut s, "enter c");
    s.take_jobs();
    assert!(s.message.contains("again"));
    press(&mut s, "c");
    let jobs = s.take_jobs();
    assert!(matches!(
        jobs.as_slice(),
        [Job::Call {
            tool: "board.cancel",
            ..
        }]
    ));
    press(&mut s, "c j c");
    assert!(s.take_jobs().iter().all(|j| !matches!(j, Job::Call { .. })));
}

#[test]
fn reassigning_chooses_an_agent_in_the_menu() {
    let mut s = state();
    press(&mut s, "enter a");
    s.take_jobs();
    let Mode::Menu(menu) = &s.mode else {
        panic!("{:?}", s.mode)
    };
    // Agents with a live session come first.
    assert_eq!(menu.items[0], "claude-code");
    type_text(&mut s, "codex");
    press(&mut s, "enter");
    assert_eq!(
        s.take_jobs(),
        [Job::Call {
            tool: "board.assign",
            args: json!({ "card_id": 1, "agent": "codex" }),
            done: "assigned to codex".into()
        }]
    );
    press(&mut s, "a escape");
    assert_eq!(s.mode, Mode::Normal);
}

#[test]
fn p_puts_a_card_in_a_stage_from_a_menu() {
    let mut s = state();
    press(&mut s, "enter p");
    s.take_jobs();
    let Mode::Menu(menu) = &s.mode else {
        panic!("{:?}", s.mode)
    };
    assert_eq!(menu.items, ["plan", "build", "test"]);
    let now = s.snapshot.card(CardId(1)).unwrap().stage.as_str();
    type_text(&mut s, if now == "test" { "plan" } else { "test" });
    press(&mut s, "enter");
    let jobs = s.take_jobs();
    assert!(
        matches!(jobs.as_slice(), [Job::Call { tool: "board.move_card", args, .. }]
            if args["stage"] != now && args["draft"] == false),
        "{jobs:?}"
    );
}

#[test]
fn the_filter_narrows_the_board_as_it_is_typed_and_escape_clears_it() {
    let mut s = state();
    press(&mut s, "/");
    type_text(&mut s, "card 3");
    assert_eq!(
        s.focus,
        Some(CardId(3)),
        "focus follows onto a card that is still shown"
    );
    let layout = s.layout();
    assert!(layout[1].iter().all(Vec::is_empty));
    press(&mut s, "escape");
    assert!(s.filter.is_empty());
    assert!(!s.layout()[1].iter().all(Vec::is_empty));
}

#[test]
fn a_lane_folds_and_focus_leaves_it() {
    let mut s = state();
    press(&mut s, "z");
    assert!(s.folded[1]);
    assert_eq!(s.focus, Some(CardId(3)));
    press(&mut s, "k");
    assert_eq!(s.focus, Some(CardId(3)));
}

#[test]
fn number_keys_chords_and_pause_work_everywhere() {
    let mut s = state();
    press(&mut s, "2");
    assert_eq!(s.screen, Section::Agents);
    assert_eq!(s.take_jobs(), [Job::Detect]);
    press(&mut s, "6");
    assert_eq!(s.screen, Section::Knowledge);
    s.take_jobs();
    press(&mut s, "5");
    assert_eq!(s.screen, Section::Workflow);
    press(&mut s, "ctrl-x p p");
    assert!(matches!(&s.mode, Mode::Menu(m) if m.items == ["All projects", "vyne", "notes"]));
    type_text(&mut s, "not");
    press(&mut s, "enter");
    assert_eq!(s.project, Some(ProjectId("/dev/notes".into())));
    press(&mut s, "P");
    assert_eq!(
        s.take_jobs(),
        [Job::Call {
            tool: "board.set_setting",
            args: json!({ "key": "paused", "value": "true" }),
            done: "sync paused".into()
        }]
    );
}

#[test]
fn the_projects_screen_selects_adds_and_forgets() {
    let mut s = state();
    press(&mut s, "1 j j enter");
    assert_eq!(s.screen, Section::Workflow);
    assert_eq!(s.project, Some(ProjectId("/dev/notes".into())));
    press(&mut s, "1 a");
    type_text(&mut s, "/dev/new");
    press(&mut s, "enter");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call {
            tool: "board.add_project",
            ..
        }]
    ));
    press(&mut s, "j x");
    assert!(s.take_jobs().is_empty(), "the first x only asks");
    press(&mut s, "x");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call {
            tool: "board.remove_project",
            ..
        }]
    ));
}

#[test]
fn an_agent_is_connected_by_its_diff_and_a_second_key() {
    let mut s = state();
    press(&mut s, "2");
    s.take_jobs();
    s.apply(Reply::Agents(vec![crate::engine::AgentRow {
        slug: "claude-code",
        name: "Claude Code",
        found: vec![],
        installed: "not connected".into(),
    }]));
    press(&mut s, "c");
    assert_eq!(
        s.take_jobs(),
        [Job::Diff {
            slug: "claude-code",
            install: true
        }]
    );
    s.apply(Reply::Diff {
        slug: "claude-code",
        install: true,
        result: Ok("+ vyne-board".into()),
    });
    assert!(s.agents.diff.is_some());
    press(&mut s, "escape");
    assert!(s.agents.diff.is_none() && s.take_jobs().is_empty());
    press(&mut s, "d");
    s.take_jobs();
    s.apply(Reply::Diff {
        slug: "claude-code",
        install: false,
        result: Ok("- vyne-board".into()),
    });
    press(&mut s, "enter");
    assert_eq!(
        s.take_jobs(),
        [Job::Apply {
            slug: "claude-code",
            install: false
        }]
    );
}

#[test]
fn knowledge_is_searched_as_the_query_is_typed() {
    let mut s = state();
    press(&mut s, "6");
    assert_eq!(
        s.take_jobs(),
        [Job::Knowledge {
            project: "/dev/vyne".into(),
            query: String::new()
        }]
    );
    press(&mut s, "/");
    type_text(&mut s, "sql");
    let jobs = s.take_jobs();
    assert_eq!(jobs.len(), 3);
    assert_eq!(
        jobs[2],
        Job::Knowledge {
            project: "/dev/vyne".into(),
            query: "sql".into()
        }
    );
    press(&mut s, "enter");
    assert_eq!(s.mode, Mode::Normal);
    assert_eq!(s.knowledge.query, "sql");
}

#[test]
fn settings_toggle_edit_the_port_rotate_after_asking_and_keep_remotes() {
    let mut s = state();
    s.snapshot.remotes.push(Remote {
        name: "box".into(),
        host: "example.test".into(),
        port: Some(2222),
        user: None,
        auth: board_core::Auth::Default,
        jump: None,
    });
    s.snapshot
        .settings
        .insert("http_port".into(), "7637".into());
    press(&mut s, "7");
    s.take_jobs();
    press(&mut s, "enter");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call { tool: "board.set_setting", args, .. }] if args["key"] == "keep_background"
    ));
    press(&mut s, "j j j enter");
    assert_eq!(s.take_jobs(), [Job::Launchers]);
    press(&mut s, "j enter");
    assert_eq!(s.mode, Mode::Typing(Target::Port, Input("7637".into())));
    press(&mut s, "ctrl-u");
    type_text(&mut s, "8123");
    press(&mut s, "enter");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call { tool: "board.set_setting", args, .. }] if args["value"] == "8123"
    ));
    press(&mut s, "j enter");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "enter");
    assert_eq!(s.take_jobs(), [Job::RotateToken]);
    // The remote is edited in place, and removed after asking.
    press(&mut s, "j enter");
    assert_eq!(
        s.mode,
        Mode::Typing(Target::Remote, Input("box example.test port=2222".into()))
    );
    press(&mut s, "escape x");
    assert!(s.take_jobs().is_empty());
    press(&mut s, "x");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call {
            tool: "board.remove_remote",
            ..
        }]
    ));
    press(&mut s, "j enter");
    type_text(&mut s, "nas 10.0.0.2 user=me key=/k jump=j");
    press(&mut s, "enter");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call {
            tool: "board.set_remote",
            ..
        }]
    ));
}

#[test]
fn a_remote_is_one_line_and_a_bad_one_says_what_is_wrong() {
    let remote = parse_remote("box example.test user=ada port=2222 key=/k jump=j@h").unwrap();
    assert_eq!(parse_remote(&format_remote(&remote)).unwrap(), remote);
    assert!(parse_remote("box").is_err());
    assert!(
        parse_remote("box host port=x")
            .unwrap_err()
            .contains("not a port")
    );
    assert!(parse_remote("box host colour=red").is_err());
    assert!(parse_remote("box -oProxyCommand=x").is_err());
}

#[test]
fn a_card_asked_for_at_start_opens_with_its_panel_and_its_project() {
    let mut s = State::new(Some("notes".into()), Some(CardId(2)));
    let mut asked = card(2, Stage::Build, Status::NeedsYou);
    asked.project = ProjectId("/dev/notes".into());
    s.apply(Reply::Polled(Ok(Polled {
        snapshot: Some(Snapshot {
            cards: vec![asked],
            projects: vec![project("notes")],
            ..Snapshot::default()
        }),
        ..Polled::default()
    })));
    // The project named wins; the card is focused and its panel asks for its detail.
    assert_eq!(s.project, Some(ProjectId("/dev/notes".into())));
    assert_eq!(s.focus, Some(CardId(2)));
    assert_eq!(s.take_jobs(), [Job::Detail(CardId(2))]);
    assert!(s.panel.is_some());
}

#[test]
fn a_lost_engine_shows_why_and_the_board_comes_back_with_it() {
    let mut s = state();
    s.apply(Reply::Polled(Err("the engine is not running".into())));
    assert!(s.error.is_some());
    assert_eq!(s.snapshot.cards.len(), 3, "the last board stays on screen");
    s.apply(Reply::Polled(Ok(Polled::default())));
    assert!(s.error.is_none());
}

#[test]
fn the_needs_you_panel_shows_only_the_cards_that_need_the_user() {
    let mut s = state();
    s.show(Section::Workflow, true);
    let cards: usize = s.layout().iter().flatten().map(Vec::len).sum();
    assert_eq!(cards, 1, "only card 2 needs the user");
    assert_eq!(s.focus, Some(CardId(2)));
    s.show(Section::Workflow, false);
    let all: usize = s.layout().iter().flatten().map(Vec::len).sum();
    assert_eq!(all, 3);
    s.show(Section::Knowledge, false);
    assert_eq!(s.screen, Section::Knowledge);
}

#[test]
fn t_jumps_to_the_terminal_of_a_session_started_in_one_and_says_no_otherwise() {
    let mut s = state();
    press(&mut s, "2");
    s.take_jobs();
    press(&mut s, "t");
    assert!(
        s.message.contains("not started in a Vyne terminal"),
        "{}",
        s.message
    );
    assert!(s.take_jobs().is_empty());
    s.snapshot.sessions[0].origin = Origin::VyneTerminal;
    s.snapshot.sessions[0].tab = Some("*Claude*".into());
    press(&mut s, "t");
    assert!(
        matches!(s.take_jobs().as_slice(), [Job::Jump(x)] if x.tab.as_deref() == Some("*Claude*"))
    );
}

#[test]
fn s_starts_the_cards_agent_told_to_claim_it_only_while_the_card_waits() {
    let open = |s: &mut State, card: i64| {
        s.focus = Some(CardId(card));
        press(s, "enter");
        s.take_jobs();
    };
    let mut s = state();
    s.goto(Section::Workflow);
    open(&mut s, 1);
    press(&mut s, "s");
    let jobs = s.take_jobs();
    let [
        Job::Start {
            agent,
            model,
            directory,
            prompt,
            remote: None,
        },
    ] = jobs.as_slice()
    else {
        panic!("{jobs:?}");
    };
    assert_eq!(agent, "claude-code");
    assert_eq!(model, &None);
    assert_eq!(
        directory,
        &std::path::PathBuf::from(&s.snapshot.cards[0].project.0)
    );
    assert!(
        prompt.contains("card #1") && prompt.contains("claim"),
        "{prompt}"
    );
    open(&mut s, 2);
    press(&mut s, "s");
    assert!(s.take_jobs().is_empty());
    assert!(s.message.contains("waits for an agent"), "{}", s.message);
    // With Agents run on set, on that host, in the folder there (~ when unset).
    s.snapshot
        .settings
        .insert("agent_host".into(), "ssh:root@devbox".into());
    open(&mut s, 1);
    press(&mut s, "s");
    let jobs = s.take_jobs();
    assert!(
        matches!(jobs.as_slice(), [Job::Start { remote: Some((h, r)), .. }] if h == "ssh:root@devbox" && r == "~"),
        "{jobs:?}"
    );
    // A card's own host beats the setting, and `local` puts it back on this machine.
    s.snapshot.cards[0].host = Some("tailscale:box".into());
    press(&mut s, "s");
    let jobs = s.take_jobs();
    assert!(
        matches!(jobs.as_slice(), [Job::Start { remote: Some((h, _)), .. }] if h == "tailscale:box"),
        "{jobs:?}"
    );
    s.snapshot.cards[0].host = Some("local".into());
    press(&mut s, "s");
    let jobs = s.take_jobs();
    assert!(
        matches!(jobs.as_slice(), [Job::Start { remote: None, .. }]),
        "{jobs:?}"
    );
    // o asks the host for the machines, then offers them in a menu: its default, this
    // machine, each machine listed and a typed host.
    press(&mut s, "o");
    assert_eq!(s.take_jobs(), [Job::Machines(Some(CardId(1)))]);
    let machines = vec![crate::Machine {
        host: "tailscale:vps".into(),
        name: "vps".into(),
        what: "tailscale ssh".into(),
    }];
    s.apply(Reply::Machines(Some(CardId(1)), machines));
    let Mode::Menu(menu) = &s.mode else {
        panic!("{:?}", s.mode)
    };
    assert_eq!(menu.items.len(), 4, "{:?}", menu.items);
    assert!(
        menu.items[2].starts_with("tailscale:vps  vps"),
        "{:?}",
        menu.items
    );
    press(&mut s, "v p s enter");
    let jobs = s.take_jobs();
    assert!(
        matches!(jobs.as_slice(), [Job::Call { tool: "board.set_host", args, .. }] if args["host"] == "tailscale:vps"),
        "{jobs:?}"
    );
    // Its last item types one, and a host ssh would read as an option is refused.
    press(&mut s, "o");
    s.take_jobs();
    s.apply(Reply::Machines(Some(CardId(1)), vec![]));
    press(&mut s, "o t h e r");
    press(&mut s, "enter");
    assert!(matches!(s.mode, Mode::Typing(Target::Host(_), _)));
    press(&mut s, "ctrl-u");
    type_text(&mut s, "-oProxyCommand=x");
    press(&mut s, "enter");
    assert!(matches!(s.mode, Mode::Typing(Target::Host(_), _)));
    assert!(s.take_jobs().is_empty());
    press(&mut s, "ctrl-u");
    type_text(&mut s, "user@vps");
    press(&mut s, "enter");
    let jobs = s.take_jobs();
    assert!(
        matches!(jobs.as_slice(), [Job::Call { tool: "board.set_host", args, .. }] if args["host"] == "user@vps"),
        "{jobs:?}"
    );
}

// ---- moving cards, drafts and the mouse ----

fn move_calls(state: &mut State) -> Vec<Value> {
    state
        .take_jobs()
        .into_iter()
        .filter_map(|job| match job {
            Job::Call {
                tool: "board.move_card",
                args,
                ..
            } => Some(args),
            _ => None,
        })
        .collect()
}

/// Two queued Build cards and a Build draft, focused on the first queued one.
fn moving() -> State {
    let mut s = state();
    s.snapshot.cards = vec![
        card(1, Stage::Build, Status::Queued),
        card(4, Stage::Build, Status::Queued),
        card(5, Stage::Build, Status::Draft),
    ];
    s.focus = Some(CardId(1));
    s.take_jobs();
    s
}

#[test]
fn shifted_keys_move_the_focused_card_and_a_drop_sends_the_same_command() {
    let mut s = moving();
    press(&mut s, "J");
    assert_eq!(
        move_calls(&mut s),
        [json!({ "card_id": 1, "stage": "build", "draft": false, "before": null })]
    );
    // Down at a column's end goes on into the lane below, at its top.
    s.focus = Some(CardId(4));
    press(&mut s, "J");
    assert_eq!(
        move_calls(&mut s),
        [json!({ "card_id": 4, "stage": "test", "draft": false, "before": null })]
    );
    // Up at the top goes into the lane above.
    s.focus = Some(CardId(1));
    press(&mut s, "K");
    assert_eq!(move_calls(&mut s)[0]["stage"], "plan");
    // H puts a queued card among the drafts, L promotes a draft.
    press(&mut s, "H");
    assert_eq!(move_calls(&mut s)[0]["draft"], true);
    s.focus = Some(CardId(5));
    press(&mut s, "L");
    assert_eq!(move_calls(&mut s)[0]["draft"], false);
    // Dropping card 4 before card 1 is K's command for it.
    s.drop_card(CardId(4), 1, Column::Queued.index(), Some(CardId(1)));
    let dropped = move_calls(&mut s);
    s.focus = Some(CardId(4));
    press(&mut s, "K");
    assert_eq!(dropped, move_calls(&mut s));
    // A drop on Drafts shelves it; on a column of another status it is refused.
    s.drop_card(CardId(4), 0, Column::Drafts.index(), None);
    assert_eq!(
        move_calls(&mut s),
        [json!({ "card_id": 4, "stage": "plan", "draft": true, "before": null })]
    );
    s.drop_card(CardId(4), 1, Column::Completed.index(), None);
    assert!(move_calls(&mut s).is_empty());
    assert!(s.message.contains("Drafts or Queued"));
}

#[test]
fn n_makes_a_draft_in_the_focused_lane_of_the_shown_project_only() {
    let mut s = moving();
    s.focus = None;
    press(&mut s, "n");
    assert!(matches!(s.mode, Mode::Normal));
    assert!(s.message.contains("choose a project"));
    s.focus = Some(CardId(4));
    press(&mut s, "n");
    type_text(&mut s, "Later");
    press(&mut s, "enter");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call { tool: "board.add_card", args, .. }]
            if args["draft"] == true && args["stage"] == "build" && args["project"] == "/p"
    ));
}

#[test]
fn the_right_click_menu_presses_the_keys_of_its_items() {
    let mut s = moving();
    s.context_menu(Some(CardId(5)));
    let Mode::Menu(menu) = &s.mode else {
        panic!("no menu");
    };
    assert!(menu.items.iter().any(|i| i == "Promote to the queue"));
    // A draft can be given an agent ahead, which it goes to once promoted.
    assert!(menu.items.iter().any(|i| i == "Give to an agent"));
    let row = menu
        .visible()
        .iter()
        .position(|i| menu.items[*i] == "Promote to the queue");
    s.choose_row(row.unwrap());
    assert_eq!(move_calls(&mut s)[0]["draft"], false);
    // A panel key opens the card first.
    s.context_menu(Some(CardId(4)));
    let Mode::Menu(menu) = &s.mode else {
        panic!("no menu");
    };
    let row = menu
        .visible()
        .iter()
        .position(|i| menu.items[*i] == "Give to an agent");
    s.choose_row(row.unwrap());
    assert_eq!(s.panel.as_ref().map(|p| p.card), Some(CardId(4)));
    assert!(matches!(&s.mode, Mode::Menu(m) if m.then == Then::Reassign(CardId(4))));
    // A screen's menu: clicking a row of the Projects screen chooses it.
    press(&mut s, "escape");
    s.goto(Section::Projects);
    s.point(1);
    assert_eq!(s.list, 1);
    s.context_menu(None);
    assert!(matches!(&s.mode, Mode::Menu(m) if m.items.iter().any(|i| i == "Add a project")));
}

#[test]
fn a_attaches_a_text_a_link_or_files_to_the_card_from_the_menu_or_a_drop() {
    let mut s = moving();
    // From the right-click menu of a draft: the panel opens, then the attach menu.
    s.context_menu(Some(CardId(5)));
    let Mode::Menu(menu) = &s.mode else {
        panic!("no menu");
    };
    let row = menu
        .visible()
        .iter()
        .position(|i| menu.items[*i].starts_with("Attach"));
    s.choose_row(row.unwrap());
    assert_eq!(s.panel.as_ref().map(|p| p.card), Some(CardId(5)));
    assert!(matches!(&s.mode, Mode::Menu(m) if m.then == Then::Attach(CardId(5))));
    s.take_jobs();
    s.choose_row(1);
    type_text(&mut s, "use the old API");
    press(&mut s, "enter");
    assert!(matches!(
        s.take_jobs().as_slice(),
        [Job::Call { tool: "board.attach", args, .. }]
            if args["card_id"] == 5 && args["text"] == "use the old API"
    ));
    // A, then the picture item, asks the window for its file picker.
    press(&mut s, "A");
    s.choose_row(0);
    assert_eq!(s.take_jobs(), [Job::PickFiles(CardId(5))]);
    press(&mut s, "A");
    s.choose_row(2);
    press(&mut s, "enter");
    assert!(s.message.contains("no link"));
    // Files dropped, or picked, are attached one by one.
    s.attach_paths(CardId(4), &["/a/shot.png".into(), "/a/notes.md".into()]);
    let paths: Vec<_> = s
        .take_jobs()
        .into_iter()
        .filter_map(|job| match job {
            Job::Call {
                tool: "board.attach",
                args,
                ..
            } => Some(args["path"].clone()),
            _ => None,
        })
        .collect();
    assert_eq!(paths, ["/a/shot.png", "/a/notes.md"]);
}
