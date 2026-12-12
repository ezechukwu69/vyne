//! Commands that run outside the core: what a session does while it waits, and what
//! becomes of the outcome.

mod common;

use common::*;
use vyne_core::*;

fn definition(name: &str) -> Definition {
    Definition {
        name: name.to_owned(),
        description: "A command of a test.".to_owned(),
        category: "test".to_owned(),
        example: "(example cx)".to_owned(),
        interactive: true,
        runs: Runs::Script,
    }
}

/// Defines a script command for each name and binds it to its key.
fn scripted(editor: &mut Editor, commands: &[(&str, &str)]) {
    let definitions = commands.iter().map(|(name, _)| definition(name)).collect();
    assert!(editor.handle(Event::Define { definitions }).is_empty());
    for (name, key) in commands {
        editor.keymap_mut().bind(key, *name).unwrap();
    }
}

/// The one script asked for among the effects.
fn call_of(effects: &[Effect]) -> ScriptCall {
    let calls: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::RunScript(call) => Some(call.as_ref().clone()),
            _ => None,
        })
        .collect();
    assert_eq!(calls.len(), 1, "{effects:?}");
    calls[0].clone()
}

fn interrupted(effects: &[Effect]) -> Vec<Ticket> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::InterruptScript { ticket } => Some(*ticket),
            _ => None,
        })
        .collect()
}

fn done(editor: &mut Editor, ticket: Ticket, outcome: ScriptOutcome) -> Vec<Effect> {
    editor.handle(Event::ScriptDone {
        ticket,
        result: Ok(outcome),
    })
}

fn inserting(at: usize, new: &str) -> ScriptOutcome {
    ScriptOutcome {
        changes: ChangeSet::insert(at, new),
        selection: Some(Selection::cursor(at + new.len())),
        ..ScriptOutcome::default()
    }
}

#[test]
fn a_call_carries_what_the_command_may_read() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("shout", "C-t")]);
    open(&mut e, A, "/notes", "one\r\ntwo");
    press(&mut e, A, "C-f");
    let call = call_of(&press(&mut e, A, "C-t"));
    assert_eq!((call.session, call.command.as_str()), (A, "shout"));
    assert_eq!(call.input, None);
    assert_eq!(call.name, "notes");
    assert_eq!(call.path.as_deref(), Some("/notes".as_ref()));
    assert_eq!(call.format.line_ending, LineEnding::CrLf);
    assert_eq!(call.snapshot.text.to_string(), "one\ntwo");
    assert_eq!(call.selection, Selection::cursor(1));
    assert_eq!(e.session(A).unwrap().running_command(), Some("shout"));
}

#[test]
fn input_waits_for_the_command_and_then_runs_in_order() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("mark", "C-t")]);
    typed(&mut e, A, "ab");
    let first = call_of(&press(&mut e, A, "C-t"));
    assert!(press(&mut e, A, "c C-t").is_empty());
    e.handle(Event::Text {
        session: A,
        text: "de".to_owned(),
    });
    let path = "/next".into();
    assert!(e.handle(Event::OpenFile { session: A, path }).is_empty());
    assert_eq!(text(&e, A), "ab");

    // Up to the next script command, which has to be waited for in turn.
    let second = call_of(&done(&mut e, first.ticket, inserting(2, "<1>")));
    assert_ne!(second.ticket, first.ticket);
    assert_eq!(second.snapshot.text.to_string(), "ab<1>c");
    assert_eq!(text(&e, A), "ab<1>c");

    let effects = done(&mut e, second.ticket, inserting(6, "<2>"));
    assert!(matches!(effects.last(), Some(Effect::ReadFile { .. })));
    assert_eq!(text(&e, A), "ab<1>c<2>de");
    assert_eq!(e.session(A).unwrap().running_command(), None);
}

#[test]
fn quitting_gives_up_on_the_command_and_what_waited() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("slow", "C-t")]);
    typed(&mut e, A, "a");
    let call = call_of(&press(&mut e, A, "C-t"));
    press(&mut e, A, "b c");
    let effects = press(&mut e, A, "C-g");
    assert_eq!(interrupted(&effects), [call.ticket]);
    assert!(said(&effects, A, "Quit"));
    assert!(done(&mut e, call.ticket, inserting(0, "late")).is_empty());
    typed(&mut e, A, "d");
    assert_eq!(text(&e, A), "ad");
    // The dropped keys do not come back after a later command.
    let next = call_of(&press(&mut e, A, "C-t"));
    done(&mut e, next.ticket, ScriptOutcome::default());
    assert_eq!(text(&e, A), "ad");
    // With nothing to wait for, C-g is an ordinary key again.
    let effects = press(&mut e, A, "C-g");
    assert!(interrupted(&effects).is_empty());
}

#[test]
fn other_sessions_do_not_wait() {
    let mut e = editor(&[1, 2]);
    scripted(&mut e, &[("slow", "C-t")]);
    press(&mut e, A, "C-t");
    typed(&mut e, B, "hi");
    assert_eq!(text(&e, B), "hi");
    // Their C-g is their own.
    assert!(interrupted(&press(&mut e, B, "C-g")).is_empty());
    assert_eq!(e.session(A).unwrap().running_command(), Some("slow"));
}

#[test]
fn changes_are_moved_past_those_made_meanwhile() {
    let mut e = editor(&[1, 2]);
    scripted(&mut e, &[("mark", "C-t")]);
    typed(&mut e, A, "abc");
    let call = call_of(&press(&mut e, A, "C-t"));
    press(&mut e, B, "M-<");
    typed(&mut e, B, ">> ");
    done(&mut e, call.ticket, inserting(3, "!"));
    assert_eq!(text(&e, A), ">> abc!");
    assert_eq!(cursor(&e, A), 7);
}

#[test]
fn a_command_overtaken_in_the_same_text_does_nothing() {
    let mut e = editor(&[1, 2]);
    scripted(&mut e, &[("upcase", "C-t")]);
    typed(&mut e, A, "abc");
    let call = call_of(&press(&mut e, A, "C-t"));
    press(&mut e, A, "x");
    press(&mut e, B, "C-d");
    let outcome = ScriptOutcome {
        changes: ChangeSet::replace(0..3, "ABC").unwrap(),
        messages: vec!["upcased".to_owned()],
        actions: vec![Action::Disconnect(Leave::Asking)],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, call.ticket, outcome);
    let [(_, ref refusal)] = messages(&effects)[..] else {
        panic!("{effects:?}");
    };
    assert!(
        refusal.starts_with("upcase did nothing: conflicts"),
        "{refusal}"
    );
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Disconnect { .. }))
    );
    // What waited still runs.
    assert_eq!(text(&e, A), "bcx");
}

#[test]
fn outcomes_that_do_not_fit_are_refused() {
    let wrong = [
        ScriptOutcome {
            changes: ChangeSet::insert(9, "x"),
            ..ScriptOutcome::default()
        },
        // Inside the two bytes of é.
        ScriptOutcome {
            changes: ChangeSet::insert(1, "x"),
            ..ScriptOutcome::default()
        },
        ScriptOutcome {
            selection: Some(Selection::cursor(1)),
            ..ScriptOutcome::default()
        },
        ScriptOutcome {
            changes: ChangeSet::insert(0, "x"),
            selection: Some(Selection::cursor(usize::MAX)),
            ..ScriptOutcome::default()
        },
    ];
    for outcome in wrong {
        let mut e = editor(&[1]);
        scripted(&mut e, &[("wrong", "C-t")]);
        typed(&mut e, A, "é");
        let call = call_of(&press(&mut e, A, "C-t"));
        let effects = done(&mut e, call.ticket, outcome.clone());
        let [(_, ref refusal)] = messages(&effects)[..] else {
            panic!("{outcome:?}: {effects:?}");
        };
        assert!(refusal.starts_with("wrong did nothing: "), "{refusal}");
        assert_eq!((text(&e, A).as_str(), cursor(&e, A)), ("é", 2));
        assert_eq!(e.session(A).unwrap().running_command(), None);
    }
}

#[test]
fn an_error_is_shown_and_what_waited_runs() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("broken", "C-t")]);
    let call = call_of(&press(&mut e, A, "C-t"));
    press(&mut e, A, "a");
    let effects = e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Err("broken: no such thing".to_owned()),
    });
    assert!(said(&effects, A, "broken: no such thing"));
    assert_eq!(text(&e, A), "a");
}

#[test]
fn an_ended_session_stops_its_script() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("slow", "C-t")]);
    let call = call_of(&press(&mut e, A, "C-t"));
    press(&mut e, A, "a");
    let effects = e.handle(Event::SessionEnded { session: A });
    assert_eq!(interrupted(&effects), [call.ticket]);
    assert!(done(&mut e, call.ticket, inserting(0, "late")).is_empty());
    let scratch = e.buffers().next().unwrap().1;
    assert!(scratch.buffer().text().is_empty());
}

#[test]
fn a_ticket_nobody_waits_for_is_ignored() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("mark", "C-t")]);
    let call = call_of(&press(&mut e, A, "C-t"));
    assert!(done(&mut e, Ticket(call.ticket.0 + 1), inserting(0, "x")).is_empty());
    done(&mut e, call.ticket, inserting(0, "once"));
    assert!(done(&mut e, call.ticket, inserting(0, "twice")).is_empty());
    assert_eq!(text(&e, A), "once");
}

#[test]
fn a_commands_changes_are_its_users_and_undone_in_one_step() {
    let mut e = editor(&[1, 2]);
    scripted(&mut e, &[("wrap", "C-t")]);
    typed(&mut e, A, "a");
    let call = call_of(&press(&mut e, A, "C-t"));
    let outcome = ScriptOutcome {
        changes: ChangeSet::new([Edit::new(0..0, "("), Edit::new(1..1, ")")]).unwrap(),
        ..ScriptOutcome::default()
    };
    done(&mut e, call.ticket, outcome);
    assert_eq!(text(&e, A), "(a)");
    // The other user has made no change to undo.
    assert!(said(
        &press(&mut e, B, "C-/"),
        B,
        "No further undo information"
    ));
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "a");
}

#[test]
fn actions_act_on_the_buffer_the_command_was_given() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("keep", "C-t"), ("back", "C-o")]);
    open(&mut e, A, "/other", "");
    let read = e.handle(Event::OpenFile {
        session: A,
        path: "/slow".into(),
    });
    let [Effect::ReadFile { request, .. }] = read[..] else {
        panic!("{read:?}");
    };
    typed(&mut e, A, "text");
    let call = call_of(&press(&mut e, A, "C-t"));
    // The window turns to another file while the script runs.
    e.handle(missing(request, "/slow"));
    assert_eq!(buffer_of(&e, A).name(), "slow");
    let outcome = ScriptOutcome {
        messages: vec!["saving".to_owned()],
        actions: vec![Action::Save, Action::Disconnect(Leave::Asking)],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, call.ticket, outcome);
    assert_eq!(write_of(&effects).1, "text");
    assert!(said(&effects, A, "saving"));
    let left = |effect: &Effect| matches!(effect, Effect::Disconnect { session: A, .. });
    assert!(effects.iter().any(left), "{effects:?}");

    // In an empty buffer there is nothing of this user's to undo.
    let call = call_of(&press(&mut e, A, "C-o"));
    let outcome = ScriptOutcome {
        actions: vec![Action::Undo],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, call.ticket, outcome);
    assert!(said(&effects, A, "No further undo information"));
}

#[test]
fn a_definition_replaces_a_command_of_its_name() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "ab");
    let definitions = vec![definition("backward-char"), definition(SELF_INSERT)];
    e.handle(Event::Define { definitions });
    let call = call_of(&press(&mut e, A, "C-b"));
    assert_eq!(cursor(&e, A), 2);
    done(&mut e, call.ticket, ScriptOutcome::default());
    let call = call_of(&press(&mut e, A, "c"));
    assert_eq!(call.input.as_deref(), Some("c"));

    let mut bare = definition("bare");
    bare.description = String::new();
    let effects = e.handle(Event::Define {
        definitions: vec![bare, definition("fine")],
    });
    let [Effect::NotDefined { ref error }, Effect::Changed { .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(*error, RegisterError::Undocumented("bare".to_owned()));
    assert!(e.registry().get("bare").is_none());
    assert!(e.registry().get("fine").is_some());
}

/// What the script of a test does with a call. It depends only on the call.
fn answer(call: &ScriptCall) -> ScriptOutcome {
    let range = call.selection.primary();
    let text = &call.snapshot.text;
    match call.command.as_str() {
        "s-insert" => ScriptOutcome {
            changes: ChangeSet::replace(range.start()..range.end(), "<>").unwrap(),
            selection: Some(Selection::cursor(range.start() + 1)),
            ..ScriptOutcome::default()
        },
        "s-delete" => {
            let end = text.next_grapheme_boundary(range.end());
            ScriptOutcome {
                changes: ChangeSet::replace(range.start()..end, "").unwrap(),
                ..ScriptOutcome::default()
            }
        }
        "s-end" => ScriptOutcome {
            selection: Some(Selection::cursor(text.len())),
            messages: vec![format!("end of {}", text.len())],
            ..ScriptOutcome::default()
        },
        "s-undo" => ScriptOutcome {
            actions: vec![Action::Undo],
            ..ScriptOutcome::default()
        },
        other => panic!("no script for {other}"),
    }
}

const SCRIPTS: [(&str, &str); 4] = [
    ("s-insert", "C-t"),
    ("s-delete", "C-o"),
    ("s-end", "C-v"),
    ("s-undo", "C-z"),
];

const KEYS: [&str; 18] = [
    "C-f", "C-b", "C-a", "C-e", "C-n", "C-p", "DEL", "C-d", "RET", "a", "é", "C-/", "C-M-_", "C-t",
    "C-t", "C-o", "C-v", "C-z",
];

/// However long scripts take, a session whose keys wait for them ends up where it
/// would if they had answered at once.
#[test]
fn slow_scripts_change_nothing_but_the_time_taken() {
    let (mut waited, mut calls_seen) = (0, 0);
    for seed in 1..=500 {
        let mut rng = Rng::new(seed);
        let keys: Vec<&str> = (0..200).map(|_| *rng.pick(&KEYS)).collect();
        let run = |mut delay: Option<&mut Rng>, waited: &mut usize, calls_seen: &mut usize| {
            let mut e = editor(&[1]);
            scripted(&mut e, &SCRIPTS);
            let mut outstanding: Option<ScriptCall> = None;
            let mut said = Vec::new();
            let mut sent = keys.iter();
            loop {
                let key = sent.next();
                let mut effects = Vec::new();
                if let Some(key) = key {
                    *waited += usize::from(outstanding.is_some());
                    effects = press(&mut e, A, key);
                }
                loop {
                    for effect in effects.drain(..) {
                        match effect {
                            Effect::RunScript(call) => {
                                assert!(outstanding.is_none(), "seed {seed}");
                                outstanding = Some(*call);
                                *calls_seen += 1;
                            }
                            Effect::Message { text, .. } => said.push(text),
                            _ => {}
                        }
                    }
                    // Answer now, or let more keys arrive first.
                    let now = key.is_none() || delay.as_mut().is_none_or(|rng| rng.below(4) == 0);
                    match outstanding.take_if(|_| now) {
                        Some(call) => effects = done(&mut e, call.ticket, answer(&call)),
                        None => break,
                    }
                }
                if key.is_none() {
                    break;
                }
            }
            let end = (text(&e, A), selection(&e, A));
            // The undo history is the same too.
            let history: Vec<String> = (0..250)
                .map(|_| {
                    press(&mut e, A, "C-/");
                    text(&e, A)
                })
                .collect();
            (end, said, history)
        };
        let prompt = run(None, &mut 0, &mut 0);
        let slow = run(Some(&mut rng), &mut waited, &mut calls_seen);
        assert_eq!(slow, prompt, "seed {seed}");
    }
    assert!(
        waited > 10_000 && calls_seen > 10_000,
        "{waited} {calls_seen}"
    );
}

/// Everything about an editor that a client could see.
fn observe(editor: &Editor) -> String {
    let mut seen = String::new();
    for (id, open) in editor.buffers() {
        let buffer = open.buffer();
        seen += &format!("{id:?} {:?} {:?}\n", buffer.version(), buffer.text());
    }
    for session in (1..=3).map(SessionId) {
        if let Some(state) = editor.session(session) {
            let window = state.window();
            let buffer = editor.buffer(window.buffer).unwrap().buffer();
            seen += &format!(
                "{session:?} {window:?} {:?} {:?}\n",
                state.running_command(),
                buffer.selection(window.view)
            );
        }
    }
    seen
}

/// Several users, scripts that answer late, wrongly or never, and users who quit or
/// leave. Replaying the events gives the same state, selections always fit, copies
/// kept from the effects match their buffers, every script asked for is awaited by
/// its session until it is answered or interrupted, and an answer given again
/// changes nothing.
#[test]
fn random_scripts_keep_the_state_sound() {
    let (mut applied, mut refused, mut quit) = (0, 0, 0);
    for seed in 1..=300 {
        let mut rng = Rng::new(seed);
        let start = || {
            let mut e = fresh();
            scripted(&mut e, &SCRIPTS);
            e
        };
        let mut e = start();
        let mut log = Vec::new();
        let mut effects_log = String::new();
        // Calls not yet answered or interrupted, and ones that were.
        let mut awaited: Vec<ScriptCall> = Vec::new();
        let mut past: Vec<ScriptCall> = Vec::new();
        let scratch = e.buffers().next().unwrap().0;
        let (mut copy, mut copied) = {
            let buffer = e.buffers().next().unwrap().1.buffer();
            (buffer.text().clone(), buffer.version())
        };

        for step in 0..400 {
            let context = format!("seed {seed} step {step}");
            let session = SessionId(1 + rng.below(3) as u64);
            let mut again = false;
            let event = match rng.below(20) {
                0 => Event::SessionStarted {
                    session,
                    user: session.0,
                },
                1 if rng.below(4) == 0 => Event::SessionEnded { session },
                2..=5 if !awaited.is_empty() => {
                    let call = awaited.remove(rng.below(awaited.len()));
                    past.push(call.clone());
                    let result = match rng.below(10) {
                        0 => Err("failed".to_owned()),
                        1 => Ok(inserting(rng.below(call.snapshot.text.len() + 3), "?")),
                        _ => Ok(answer(&call)),
                    };
                    Event::ScriptDone {
                        ticket: call.ticket,
                        result,
                    }
                }
                6 if !past.is_empty() => {
                    again = true;
                    Event::ScriptDone {
                        ticket: rng.pick(&past).ticket,
                        result: Ok(inserting(0, "stale")),
                    }
                }
                _ => {
                    let key = match rng.below(12) {
                        0 => "C-g",
                        _ => rng.pick(&KEYS),
                    };
                    Event::Key {
                        session,
                        key: Key::sequence(key).unwrap()[0],
                    }
                }
            };
            log.push(event.clone());
            let before = again.then(|| observe(&e));
            let effects = e.handle(event);
            effects_log += &format!("{effects:?}\n");
            if let Some(before) = before {
                assert!(effects.is_empty(), "{context}: {effects:?}");
                assert_eq!(observe(&e), before, "{context}");
            }
            for effect in effects {
                match effect {
                    Effect::RunScript(call) => awaited.push(*call),
                    Effect::InterruptScript { ticket } => {
                        let found = awaited.iter().position(|call| call.ticket == ticket);
                        past.push(awaited.remove(found.expect(&context)));
                        quit += 1;
                    }
                    Effect::Changed {
                        buffer,
                        applied: change,
                    } if buffer == scratch => {
                        assert!(copied < change.version, "{context}");
                        change.changes.apply(&mut copy).expect(&context);
                        copied = change.version;
                        applied += 1;
                    }
                    Effect::Message { text, .. } => {
                        refused += usize::from(text.contains("did nothing"));
                    }
                    _ => {}
                }
            }
            let buffer = e.buffers().next().unwrap().1.buffer();
            assert_eq!(
                (&copy, copied),
                (buffer.text(), buffer.version()),
                "{context}"
            );
            let mut running = 0;
            for session in (1..=3).map(SessionId) {
                let Some(state) = e.session(session) else {
                    continue;
                };
                let window = state.window();
                let selection = buffer.selection(window.view).expect(&context);
                assert!(selection.fits(buffer.text()), "{context}");
                let theirs: Vec<_> = awaited.iter().filter(|c| c.session == session).collect();
                match state.running_command() {
                    Some(command) => {
                        assert_eq!(theirs.len(), 1, "{context}");
                        assert_eq!(theirs[0].command, command, "{context}");
                        running += 1;
                    }
                    None => assert!(theirs.is_empty(), "{context}"),
                }
            }
            assert_eq!(running, awaited.len(), "{context}");
        }
        let mut replay = start();
        let replayed: String = log
            .into_iter()
            .map(|event| format!("{:?}\n", replay.handle(event)))
            .collect();
        assert_eq!(replayed, effects_log, "seed {seed}");
        assert_eq!(observe(&replay), observe(&e), "seed {seed}");
    }
    assert!(
        applied > 10_000 && refused > 200 && quit > 500,
        "{applied} {refused} {quit}"
    );
}

#[test]
fn a_window_follows_where_a_script_leaves_the_cursor() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("fill", "C-t")]);
    e.handle(Event::Viewport {
        session: A,
        rows: 5,
    });
    let call = call_of(&press(&mut e, A, "C-t"));
    let outcome = ScriptOutcome {
        changes: ChangeSet::replace(0..0, "\n".repeat(20)).unwrap(),
        selection: Some(Selection::cursor(20)),
        ..ScriptOutcome::default()
    };
    done(&mut e, call.ticket, outcome);
    assert_eq!(e.first_line(A), Some(16));
}

#[test]
fn a_script_may_save_over_what_others_wrote() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("force", "C-t")]);
    open(&mut e, A, "/f", "x");
    let call = call_of(&press(&mut e, A, "C-t"));
    let outcome = ScriptOutcome {
        actions: vec![Action::Overwrite],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, call.ticket, outcome);
    assert!(
        matches!(
            effects[..],
            [Effect::WriteFile {
                expect: Expect::Anything,
                ..
            }]
        ),
        "{effects:?}"
    );
}

#[test]
fn what_was_said_before_an_input_that_waited_does_not_outlast_it() {
    let mut e = editor(&[1]);
    scripted(&mut e, &[("speak", "C-t")]);
    let call = call_of(&press(&mut e, A, "C-t"));
    typed(&mut e, A, "x");
    let outcome = ScriptOutcome {
        messages: vec!["spoken".to_owned()],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, call.ticket, outcome.clone());
    assert!(said(&effects, A, "spoken"));
    assert_eq!(e.session(A).unwrap().echo(), None);

    // With nothing waiting it stays, and an input's own message replaces it.
    let call = call_of(&press(&mut e, A, "C-t"));
    done(&mut e, call.ticket, outcome.clone());
    assert_eq!(e.session(A).unwrap().echo(), Some("spoken"));
    let call = call_of(&press(&mut e, A, "C-t"));
    press(&mut e, A, "C-x z");
    let effects = done(&mut e, call.ticket, outcome);
    assert_eq!(messages(&effects).len(), 2);
    assert_eq!(e.session(A).unwrap().echo(), Some("C-x z is undefined"));
    // Each is noted once.
    let log = e.buffers().find(|(_, open)| open.name() == MESSAGES);
    assert_eq!(
        log.unwrap().1.buffer().text().to_string(),
        "spoken\nspoken\nspoken\nC-x z is undefined\n"
    );
}
