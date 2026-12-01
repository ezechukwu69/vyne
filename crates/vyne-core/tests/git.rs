//! The asking of Git about a buffer's file, and the comparison scripts are handed.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::*;
use vyne_core::*;

/// A file just opened, with what came of that: Git asked about it.
fn asking() -> (Editor, Vec<Effect>, RequestId, BufferId, Arc<AtomicBool>) {
    let mut e = editor(&[1]);
    e.handle(Event::Restyle {
        changes: vec![StyleChange::Setting {
            name: GIT_SETTING.to_owned(),
            value: Setting::Bool(true),
        }],
    });
    e.handle(Event::DeclareModes {
        changes: vec![ModeChange::Hooked(STATUS_HOOK.to_owned())],
    });
    e.handle(Event::Define {
        definitions: vec![Definition {
            name: "count".to_owned(),
            description: "A command of a test.".to_owned(),
            category: "test".to_owned(),
            example: "(example cx)".to_owned(),
            interactive: true,
            runs: Runs::Script,
        }],
    });
    e.keymap_mut().bind("C-t", "count").unwrap();

    let mut effects = Vec::new();
    let found = e.handle(Event::OpenFile {
        session: A,
        path: "/notes".into(),
    });
    let [Effect::ReadFile { request, .. }] = found[..] else {
        panic!("{found:?}");
    };
    effects.extend(e.handle(read(request, "/notes", "a\nb\n")));
    let asked = effects.iter().find_map(|effect| match effect {
        Effect::ReadGit {
            request,
            buffer,
            dropped,
            ..
        } => Some((*request, *buffer, Arc::clone(dropped))),
        _ => None,
    });
    let (request, buffer, dropped) = asked.expect("Git is asked");
    (e, effects, request, buffer, dropped)
}

#[test]
fn a_question_about_a_buffer_that_is_killed_is_stopped() {
    let (mut e, effects, _, buffer, dropped) = asking();
    for effect in &effects {
        if let Effect::RunBeside(call) = effect {
            e.handle(Event::ScriptDone {
                ticket: call.ticket,
                result: Ok(ScriptOutcome::default()),
            });
        }
    }
    assert!(!dropped.load(Ordering::Relaxed));
    let effects = press(&mut e, A, "C-t");
    let call = effects.into_iter().find_map(|effect| match effect {
        Effect::RunScript(call) => Some(call),
        _ => None,
    });
    let kill = Action::KillBuffer {
        buffer,
        discard: None,
    };
    e.handle(Event::ScriptDone {
        ticket: call.expect("the command runs").ticket,
        result: Ok(ScriptOutcome {
            actions: vec![kill],
            ..ScriptOutcome::default()
        }),
    });
    assert!(dropped.load(Ordering::Relaxed));
}

#[test]
fn scripts_are_handed_the_comparison_already_made() {
    let (mut e, effects, request, buffer, _) = asking();
    // The run the opening owed ends, so that another can start.
    for effect in &effects {
        if let Effect::RunBeside(call) = effect {
            e.handle(Event::ScriptDone {
                ticket: call.ticket,
                result: Ok(ScriptOutcome::default()),
            });
        }
    }
    let (base, _) = decode(b"a\n").unwrap();
    let file = GitFile {
        branch: "main".to_owned(),
        state: GitState::Committed,
        base: Some(base),
        watched: Vec::new(),
    };
    let effects = e.handle(Event::GitRead {
        request,
        buffer,
        file: Some(file),
    });
    // Before the first comparison the status line is told of no changes, so that it
    // does not compare for itself, and a command is handed nothing.
    let status = effects.iter().find_map(|effect| match effect {
        Effect::RunBeside(call) => call.comparison.clone(),
        _ => None,
    });
    assert_eq!(status.expect("the status line runs").changes, []);
    let job = effects.into_iter().find_map(|effect| match effect {
        Effect::Compare(job) => Some(job),
        _ => None,
    });
    let job = job.expect("the text is compared");
    let command = |e: &mut Editor| {
        let effects = press(e, A, "C-t");
        let call = effects.into_iter().find_map(|effect| match effect {
            Effect::RunScript(call) => Some(call),
            _ => None,
        });
        let call = call.expect("the command runs");
        e.handle(Event::ScriptDone {
            ticket: call.ticket,
            result: Ok(ScriptOutcome::default()),
        });
        call.comparison.clone()
    };
    assert_eq!(command(&mut e), None);

    let changes = job.run();
    e.handle(Event::Compared {
        request: job.request,
        buffer,
        changes: changes.clone(),
    });
    let handed = command(&mut e).expect("the one made");
    assert_eq!(Some(handed.changes.clone()), changes);
    // Not once the text has gone further.
    press(&mut e, A, "x");
    assert_eq!(command(&mut e), None);
}
