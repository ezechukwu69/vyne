//! The negotiation and what follows, against fake agents that speak v1 only, v2 only and
//! both, run in this process over pipes (decision 6 of PLAN.md keeps these table-driven).

use std::io::{BufReader, pipe};
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

use vyne_acp::fake::{Fake, serve};
use vyne_acp::model::{Entry, Role};
use vyne_acp::{Agent, Answer, Config, Options, Refused, StartError, Turn, Version};

fn config(v2: bool) -> Config {
    Config {
        name: "fake".into(),
        command: "fake".into(),
        args: vec![],
        env: vec![],
        v2,
    }
}

fn connect(fake: Fake, v2: bool, options: Options) -> Result<Agent, StartError> {
    let (agent_in, client_out) = pipe().unwrap();
    let (client_in, agent_out) = pipe().unwrap();
    thread::spawn(move || serve(BufReader::new(agent_in), agent_out, &fake));
    Agent::connect(
        BufReader::new(client_in),
        client_out,
        &config(v2),
        options,
        None,
    )
}

fn options() -> Options {
    Options::new(std::env::temp_dir())
}

fn said(agent: &Agent) -> String {
    agent.with(|s| {
        s.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Message(m) if m.role == Role::Agent => Some(m.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|")
    })
}

fn finish(agent: &Agent) -> Turn {
    agent.wait_idle(Duration::from_secs(10), &AtomicBool::new(false))
}

#[test]
fn the_version_is_settled_at_initialize() {
    // (agent speaks, Vyne asks for v2, result)
    let table: &[(&[u32], bool, Result<Version, ()>)] = &[
        (&[1], false, Ok(Version::V1)),
        (&[1], true, Ok(Version::V1)),
        (&[2], true, Ok(Version::V2)),
        (&[1, 2], true, Ok(Version::V2)),
        (&[1, 2], false, Ok(Version::V1)),
        // A v2-only agent has nothing at or below 1.
        (&[2], false, Err(())),
    ];
    for (speaks, v2, expected) in table {
        let made = connect(Fake::speaking(speaks), *v2, options());
        match (made, expected) {
            (Ok(agent), Ok(version)) => {
                assert_eq!(agent.version, *version, "{speaks:?} asked v2 {v2}")
            }
            (Err(StartError::Refused(Refused::Unsupported { .. })), Err(())) => {}
            (other, expected) => panic!(
                "{speaks:?} asked v2 {v2}: {:?} but wanted {expected:?}",
                other.map(|a| a.version)
            ),
        }
    }
}

#[test]
fn an_unsupported_version_names_both_sides_versions() {
    let Err(StartError::Refused(refused)) = connect(Fake::speaking(&[2]), false, options()) else {
        panic!("a v2-only agent served v1");
    };
    assert_eq!(
        refused,
        Refused::Unsupported {
            asked: 1,
            offered: vec![2]
        }
    );
    let shown = refused.to_string();
    assert!(
        shown.contains("asked for version 1") && shown.contains("offers 2"),
        "{shown}"
    );
}

#[test]
fn an_answer_above_the_one_asked_closes_the_connection() {
    let rogue = Fake {
        rogue: Some(3),
        ..Fake::speaking(&[1, 2])
    };
    assert!(matches!(
        connect(rogue, true, options()),
        Err(StartError::Refused(Refused::Answered {
            asked: 2,
            answered: 3
        }))
    ));
    // Version 2 where only 1 was asked is as bad.
    let rogue = Fake {
        rogue: Some(2),
        ..Fake::speaking(&[1, 2])
    };
    assert!(matches!(
        connect(rogue, false, options()),
        Err(StartError::Refused(Refused::Answered {
            asked: 1,
            answered: 2
        }))
    ));
}

#[test]
fn a_turn_ends_on_the_prompts_answer_in_v1_and_on_an_idle_update_in_v2() {
    for speaks in [&[1u32][..], &[2], &[1, 2]] {
        let agent = connect(Fake::speaking(speaks), true, options()).unwrap();
        agent.new_session().unwrap();
        agent.prompt("hello", &[]).unwrap();
        assert_eq!(
            finish(&agent),
            Turn::Idle(Some("end_turn".into())),
            "{speaks:?}"
        );
        assert_eq!(said(&agent), "hello", "{speaks:?}");
        // The user's words are in the transcript, so the panel shows them.
        assert!(agent.with(|s| {
            s.entries.iter().any(
                |e| matches!(e, Entry::Message(m) if m.role == Role::User && m.text == "hello"),
            )
        }));
    }
}

#[test]
fn a_plan_is_read_from_either_version() {
    for speaks in [&[1u32][..], &[2]] {
        let agent = connect(Fake::speaking(speaks), true, options()).unwrap();
        agent.new_session().unwrap();
        agent.prompt("plan", &[]).unwrap();
        finish(&agent);
        let plan = agent.with(|s| {
            s.plan
                .iter()
                .map(|p| format!("{}:{}", p.content, p.status))
                .collect::<Vec<_>>()
        });
        assert_eq!(
            plan,
            [
                "Read it:completed",
                "Change it:in_progress",
                "Test it:pending"
            ],
            "{speaks:?}"
        );
    }
}

#[test]
fn modes_are_v1s_and_config_options_v2s_and_both_can_be_set() {
    let v1 = connect(Fake::speaking(&[1]), true, options()).unwrap();
    v1.new_session().unwrap();
    assert_eq!(v1.with(|s| s.config[0].id.clone()), "mode");
    v1.set_config("mode", "code").unwrap();
    assert_eq!(v1.with(|s| s.config[0].current.clone()), "code");
    let v2 = connect(Fake::speaking(&[2]), true, options()).unwrap();
    v2.new_session().unwrap();
    assert_eq!(
        (
            v2.with(|s| s.config[0].id.clone()),
            v2.with(|s| s.config[0].category.clone())
        ),
        ("model".into(), "model".into())
    );
    v2.set_config("model", "big").unwrap();
    assert_eq!(v2.with(|s| s.config[0].current.clone()), "big");
    // Stopping one tool call alone is v2's, and a v1 connection says so.
    assert!(v1.cancel_tool("t").unwrap_err().contains("version 2"));
}

#[test]
fn a_permission_is_answered_by_kind_and_each_answer_reaches_the_agent() {
    for speaks in [&[1u32][..], &[2]] {
        for (answer, outcome) in [
            (Answer::AllowOnce, "yes"),
            (Answer::AllowAlways, "always"),
            (Answer::Deny, "no"),
        ] {
            let agent = connect(Fake::speaking(speaks), true, options()).unwrap();
            agent.new_session().unwrap();
            agent.prompt("ask", &[]).unwrap();
            wait_for_ask(&agent);
            let (id, title) = agent.with(|s| (s.asks[0].id, s.asks[0].title.clone()));
            assert!(title.contains("cargo test"), "{title}");
            assert!(agent.with(|s| s.turn == Turn::NeedsYou));
            agent.answer(id, &answer).unwrap();
            finish(&agent);
            assert_eq!(
                said(&agent),
                format!("outcome: {outcome}"),
                "{speaks:?} {answer:?}"
            );
        }
    }
}

fn wait_for_ask(agent: &Agent) {
    for _ in 0..200 {
        if agent.with(|s| !s.asks.is_empty()) {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("no question came");
}

#[test]
fn always_allowed_for_the_session_is_not_asked_again() {
    let agent = connect(Fake::speaking(&[1]), true, options()).unwrap();
    agent.new_session().unwrap();
    agent.prompt("ask", &[]).unwrap();
    wait_for_ask(&agent);
    let id = agent.with(|s| s.asks[0].id);
    agent.answer(id, &Answer::AllowAlways).unwrap();
    finish(&agent);
    agent.prompt("ask", &[]).unwrap();
    finish(&agent);
    assert_eq!(agent.with(|s| s.asks.len()), 0);
    assert!(
        said(&agent).ends_with("outcome: always"),
        "{}",
        said(&agent)
    );
}

#[test]
fn nothing_is_asked_in_a_headless_run_and_what_was_refused_is_said() {
    let headless = Options {
        headless: true,
        files: false,
        ..options()
    };
    let agent = connect(Fake::speaking(&[1]), true, headless).unwrap();
    agent.new_session().unwrap();
    agent.prompt("ask", &[]).unwrap();
    finish(&agent);
    assert_eq!(said(&agent), "outcome: no");
    assert!(agent.with(|s| {
        s.entries
            .iter()
            .any(|e| matches!(e, Entry::Note(n) if n.starts_with("Refused")))
    }));
    // fs and terminal are not offered to it either.
    agent.prompt("run", &[]).unwrap();
    finish(&agent);
    assert!(
        said(&agent).contains("refused: terminal/create is not served here"),
        "{}",
        said(&agent)
    );
}

#[test]
fn cancelling_stops_a_turn_and_answers_waiting_questions_as_cancelled() {
    for speaks in [&[1u32][..], &[2]] {
        let agent = connect(Fake::speaking(speaks), true, options()).unwrap();
        agent.new_session().unwrap();
        agent.prompt("loop", &[]).unwrap();
        thread::sleep(Duration::from_millis(100));
        assert_eq!(agent.with(|s| s.turn.clone()), Turn::Running);
        agent.cancel();
        assert_eq!(
            finish(&agent),
            Turn::Idle(Some("cancelled".into())),
            "{speaks:?}"
        );
    }
}

#[test]
fn v1_serves_files_inside_the_project_only_and_reads_unsaved_buffers() {
    let dir = std::env::temp_dir().join(format!("vyne-acp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, "on disk\n").unwrap();
    let agent = connect(Fake::speaking(&[1]), true, Options::new(&dir)).unwrap();
    agent.new_session().unwrap();
    agent
        .prompt(&format!("read {}", file.display()), &[])
        .unwrap();
    finish(&agent);
    assert_eq!(said(&agent), "read: on disk\n");
    agent.set_overlay([(file.display().to_string(), "unsaved\n".to_owned())].into());
    agent
        .prompt(&format!("read {}", file.display()), &[])
        .unwrap();
    finish(&agent);
    assert!(
        said(&agent).ends_with("read: unsaved\n"),
        "{}",
        said(&agent)
    );
    agent.prompt("read /etc/hosts", &[]).unwrap();
    finish(&agent);
    assert!(
        said(&agent).ends_with("refused: the path is outside the project"),
        "{}",
        said(&agent)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_v1_write_waits_for_the_hunks_and_only_the_accepted_are_written() {
    let dir = std::env::temp_dir().join(format!("vyne-acp-write-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let agent = connect(Fake::speaking(&[1]), true, Options::new(&dir)).unwrap();
    agent.new_session().unwrap();
    agent
        .prompt(&format!("write {}", file.display()), &[])
        .unwrap();
    wait_for_ask(&agent);
    // Nothing is written until it is accepted.
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nb\nc\nd\ne\n");
    let id = agent.with(|s| s.asks[0].id);
    assert_eq!(agent.with(|s| s.asks[0].files[0].hunks.len()), 2);
    agent.decide(id, 0, 0, false).unwrap();
    agent.decide(id, 0, 1, true).unwrap();
    finish(&agent);
    assert_eq!(said(&agent), "written");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nb\nc\nd\nE\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_rejected_v1_write_is_refused_to_the_agent_and_changes_nothing() {
    let dir = std::env::temp_dir().join(format!("vyne-acp-reject-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let agent = connect(Fake::speaking(&[1]), true, Options::new(&dir)).unwrap();
    agent.new_session().unwrap();
    agent
        .prompt(&format!("write {}", file.display()), &[])
        .unwrap();
    wait_for_ask(&agent);
    let id = agent.with(|s| s.asks[0].id);
    agent.answer(id, &Answer::Deny).unwrap();
    finish(&agent);
    assert!(said(&agent).starts_with("refused:"), "{}", said(&agent));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nb\nc\nd\ne\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_permission_for_hunks_lets_through_only_those_hunks_in_the_write_that_follows() {
    // The fake asks permission for an edit of /tmp/x.rs, whose hunks are lines 1 and 5.
    let agent = connect(Fake::speaking(&[1]), true, options()).unwrap();
    agent.new_session().unwrap();
    agent.prompt("edit", &[]).unwrap();
    wait_for_ask(&agent);
    let id = agent.with(|s| s.asks[0].id);
    assert_eq!(agent.with(|s| s.asks[0].files[0].hunks.len()), 2);
    agent.decide(id, 0, 0, true).unwrap();
    agent.decide(id, 0, 1, false).unwrap();
    finish(&agent);
    // Some hunks were accepted, so the agent's option was the allowing one.
    assert_eq!(said(&agent), "outcome: yes");
}

#[test]
fn v2_permissions_are_whole_only_and_the_diff_arrives_as_a_patch() {
    let agent = connect(Fake::speaking(&[2]), true, options()).unwrap();
    agent.new_session().unwrap();
    agent.prompt("edit", &[]).unwrap();
    wait_for_ask(&agent);
    let id = agent.with(|s| s.asks[0].id);
    assert!(agent.with(|s| s.asks[0].whole_only));
    assert!(agent.decide(id, 0, 0, true).is_err());
    assert!(agent.with(|s| s.asks[0].files[0].new.contains("+b")));
    agent.answer(id, &Answer::Deny).unwrap();
    finish(&agent);
    assert_eq!(said(&agent), "outcome: no");
}

#[test]
fn v1_commands_wait_to_be_allowed_and_then_run() {
    let agent = connect(Fake::speaking(&[1]), true, options()).unwrap();
    agent.new_session().unwrap();
    agent.prompt("run", &[]).unwrap();
    wait_for_ask(&agent);
    assert!(agent.with(|s| s.asks[0].title.contains("echo hi")));
    let id = agent.with(|s| s.asks[0].id);
    agent.answer(id, &Answer::AllowOnce).unwrap();
    finish(&agent);
    assert_eq!(said(&agent), "ran: hi");
}

#[test]
fn a_session_comes_back_by_load_in_v1_and_resume_in_v2() {
    for speaks in [&[1u32][..], &[2]] {
        let agent = connect(Fake::speaking(speaks), true, options()).unwrap();
        agent.resume("old").unwrap();
        // The replay is read on the agent's own thread, and may land just after.
        for _ in 0..200 {
            if !said(&agent).is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(said(&agent), "replayed");
    }
}

#[test]
fn the_agents_program_is_started_and_stopped() {
    let program = env!("CARGO_BIN_EXE_fake-acp-agent");
    let config = Config {
        name: "fake".into(),
        command: program.into(),
        args: vec!["1".into()],
        env: vec![],
        v2: true,
    };
    let agent = Agent::spawn(&config, options()).unwrap();
    assert_eq!(agent.version, Version::V1);
    agent.new_session().unwrap();
    agent.prompt("hello", &[]).unwrap();
    assert_eq!(finish(&agent), Turn::Idle(Some("end_turn".into())));
    agent.stop();
    assert!(matches!(agent.with(|s| s.turn.clone()), Turn::Ended(_)));
    let missing = Config {
        command: "/no/such/program".into(),
        ..config
    };
    assert!(matches!(
        Agent::spawn(&missing, options()),
        Err(StartError::Spawn(_))
    ));
}
