//! Killing buffers and saving ones a command was not run in, with scripts answered
//! by hand.

mod common;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use common::*;
use vyne_core::*;

/// Two sessions, with the search commands under keys and `C-t` running a script.
fn two() -> Editor {
    let mut e = editor(&[1, 2]);
    let definitions = vec![Definition {
        name: "act".to_owned(),
        description: "A command of the tests.".to_owned(),
        category: "test".to_owned(),
        example: "(act cx)".to_owned(),
        interactive: true,
        runs: Runs::Script,
    }];
    let bindings = [("C-t", "act"), ("C-s", "isearch-forward")]
        .map(|(keys, command)| Binding {
            keymap: None,
            keys: keys.to_owned(),
            command: command.to_owned(),
        })
        .to_vec();
    assert!(e.handle(Event::Define { definitions }).is_empty());
    assert!(e.handle(Event::Bind { bindings }).is_empty());
    e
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

fn done(e: &mut Editor, call: &ScriptCall, actions: Vec<Action>) -> Vec<Effect> {
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(ScriptOutcome {
            actions,
            ..ScriptOutcome::default()
        }),
    })
}

/// Runs the script command for a session and has it ask for these.
fn act(e: &mut Editor, session: SessionId, actions: Vec<Action>) -> Vec<Effect> {
    let call = call_of(&press(e, session, "C-t"));
    done(e, &call, actions)
}

fn kill(e: &mut Editor, session: SessionId, buffer: BufferId) -> Vec<Effect> {
    let discard = None;
    act(e, session, vec![Action::KillBuffer { buffer, discard }])
}

fn shown(e: &Editor, session: SessionId) -> BufferId {
    e.session(session).unwrap().window().buffer
}

fn named(e: &Editor, name: &str) -> Option<BufferId> {
    let mut buffers = e.buffers();
    buffers
        .find(|(_, open)| open.name() == name)
        .map(|(id, _)| id)
}

fn name(e: &Editor, session: SessionId) -> &str {
    buffer_of(e, session).name()
}

fn version(e: &Editor, id: BufferId) -> u64 {
    e.buffer(id).unwrap().buffer().version().number()
}

fn heard(effects: &[Effect], session: SessionId) -> Vec<String> {
    messages(effects)
        .into_iter()
        .filter(|(to, _)| *to == session)
        .map(|(_, text)| text)
        .collect()
}

fn closed(effects: &[Effect]) -> Vec<BufferId> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Closed { buffer } => Some(*buffer),
            _ => None,
        })
        .collect()
}

/// The request to write a file among the effects.
fn write_of(effects: &[Effect]) -> RequestId {
    let writes: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::WriteFile { request, .. } => Some(*request),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1, "{effects:?}");
    writes[0]
}

/// The copy requests among the effects: each path with the text to keep, if any.
fn copies(effects: &[Effect]) -> Vec<(RequestId, PathBuf, Option<String>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AutoSave {
                request,
                path,
                contents,
            } => {
                let text = contents.as_ref().map(|(s, _)| s.text.to_string());
                Some((*request, path.clone(), text))
            }
            _ => None,
        })
        .collect()
}

fn written(e: &mut Editor, request: RequestId) -> Vec<Effect> {
    let result = Ok(FileStamp::of(b"x"));
    e.handle(Event::FileWritten { request, result })
}

#[test]
fn every_window_showing_a_killed_buffer_goes_back_to_what_it_showed_before() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    open(&mut e, B, "/two", "2");
    open(&mut e, A, "/three", "3");
    open(&mut e, B, "/three", "3");
    let three = shown(&e, A);

    let effects = kill(&mut e, A, three);
    assert_eq!(closed(&effects), [three]);
    assert!(e.buffer(three).is_none());
    assert_eq!((name(&e, A), name(&e, B)), ("one", "two"));
    // Only the other session is told.
    assert!(heard(&effects, A).is_empty());
    assert_eq!(
        heard(&effects, B),
        ["three was killed, so this window shows two"]
    );
    // Both go on working.
    typed(&mut e, A, "a");
    typed(&mut e, B, "b");
    assert_eq!((text(&e, A), text(&e, B)), ("a1".into(), "b2".into()));
}

#[test]
fn a_window_that_showed_nothing_else_goes_to_the_newest_file_or_scratch() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    open(&mut e, A, "/two", "2");
    // B has only ever shown scratch.
    let scratch = shown(&e, B);
    kill(&mut e, A, scratch);
    assert_eq!(name(&e, B), "two");
    // With nothing but the special buffers left, both come to the scratch buffer.
    for file in ["one", "two"] {
        let id = named(&e, file).unwrap();
        kill(&mut e, A, id);
    }
    assert_eq!((name(&e, A), name(&e, B)), ("*scratch*", "*scratch*"));
}

#[test]
fn a_killed_scratch_buffer_is_replaced_by_an_empty_one() {
    let mut e = two();
    typed(&mut e, A, "notes");
    let old = shown(&e, A);
    // It has unsaved text but no file, so there is nothing to ask.
    let effects = kill(&mut e, A, old);
    assert_eq!(closed(&effects), [old]);
    let new = shown(&e, A);
    assert_ne!(new, old);
    assert_eq!((name(&e, A), text(&e, A)), ("*scratch*", String::new()));
    assert_eq!(shown(&e, B), new);
    let opened = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Opened { buffer, .. } if *buffer == new));
    assert!(opened, "{effects:?}");
    // A session that begins later starts there.
    let c = SessionId(3);
    e.handle(Event::SessionStarted {
        session: c,
        user: 3,
    });
    assert_eq!(shown(&e, c), new);
}

#[test]
fn the_messages_buffer_and_a_buffer_already_gone_are_not_killed() {
    let mut e = two();
    let log = named(&e, MESSAGES).unwrap();
    let effects = kill(&mut e, A, log);
    assert_eq!(heard(&effects, A), ["*messages* cannot be killed"]);
    assert!(e.buffer(log).is_some());

    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    kill(&mut e, A, one);
    for actions in [
        Action::KillBuffer {
            buffer: one,
            discard: None,
        },
        Action::SaveBuffer(one),
    ] {
        let effects = act(&mut e, B, vec![actions]);
        assert_eq!(heard(&effects, B), ["That buffer has already been killed"]);
    }
}

#[test]
fn unsaved_changes_to_a_file_are_lost_only_at_the_version_agreed_to() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    open(&mut e, B, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let effects = kill(&mut e, A, one);
    assert_eq!(
        heard(&effects, A),
        ["one has unsaved changes, so it was not killed"]
    );
    let asked = version(&e, one);
    // The other session types while the question is open.
    typed(&mut e, B, "y");
    let discard = |version| {
        vec![Action::KillBuffer {
            buffer: one,
            discard: Some(version),
        }]
    };
    let effects = act(&mut e, A, discard(asked));
    assert_eq!(
        heard(&effects, A),
        ["one has changed since you were asked, so it was not killed"]
    );
    assert_eq!(text(&e, B), "yx1");
    let now = version(&e, one);
    let effects = act(&mut e, A, discard(now));
    assert_eq!(closed(&effects), [one]);
}

#[test]
fn a_search_on_a_killed_buffer_ends_and_what_waited_for_it_is_taken_up() {
    let mut e = two();
    open(&mut e, A, "/one", "abc");
    open(&mut e, B, "/one", "abc");
    let one = shown(&e, A);
    press(&mut e, B, "C-s");
    // The find is not answered, so the next key waits for it.
    let effects = e.handle(Event::Text {
        session: B,
        text: "b".to_owned(),
    });
    let job = effects.iter().find_map(|effect| match effect {
        Effect::Search(job) => Some(job.clone()),
        _ => None,
    });
    let job = job.expect("a search looks");
    press(&mut e, B, "RET");
    assert!(e.session(B).unwrap().waiting() > 0);

    let effects = kill(&mut e, A, one);
    let cancelled = effects.iter().any(
        |effect| matches!(effect, Effect::CancelSearch { request } if *request == job.request),
    );
    assert!(cancelled, "{effects:?}");
    assert!(e.search(B).is_none());
    assert_eq!(e.session(B).unwrap().waiting(), 0);
    // The key that waited went to the buffer shown now.
    assert_eq!(text(&e, B), "\n");
    // A late answer is ignored.
    let report = job.run(|| false).unwrap();
    let effects = e.handle(Event::Searched {
        session: B,
        request: job.request,
        report,
    });
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn a_script_given_a_killed_buffer_does_nothing_and_says_so() {
    let mut e = two();
    open(&mut e, A, "/one", "abc");
    open(&mut e, B, "/one", "abc");
    let one = shown(&e, A);
    let slow = call_of(&press(&mut e, B, "C-t"));
    // Typed after the command, so it waits.
    typed(&mut e, B, "z");
    kill(&mut e, A, one);
    assert_eq!(e.session(B).unwrap().running_command(), Some("act"));
    let effects = e.handle(Event::ScriptDone {
        ticket: slow.ticket,
        result: Ok(ScriptOutcome {
            changes: ChangeSet::insert(0, "!"),
            actions: vec![Action::Save, Action::Disconnect],
            ..ScriptOutcome::default()
        }),
    });
    assert_eq!(
        heard(&effects, B),
        ["act did nothing: its buffer was killed"]
    );
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::WriteFile { .. } | Effect::Disconnect { .. }))
    );
    assert_eq!(text(&e, B), "z");
}

#[test]
fn a_prompt_stays_open_when_the_buffer_beneath_it_is_killed() {
    let mut e = two();
    open(&mut e, B, "/one", "abc");
    let one = shown(&e, B);
    let request = PromptRequest {
        label: "Which: ".to_owned(),
        command: "act".to_owned(),
        initial: String::new(),
        candidates: Candidates::Listed(vec![Candidate {
            text: "this".to_owned(),
            note: String::new(),
        }]),
    };
    let data = Action::PromptData(vec!["kept".to_owned()]);
    act(&mut e, B, vec![Action::Prompt(Box::new(request)), data]);
    kill(&mut e, A, one);
    assert_eq!(e.session(B).unwrap().prompt().unwrap().input(), "");
    let call = call_of(&press(&mut e, B, "RET"));
    assert_eq!(call.answer.as_deref(), Some("this"));
    assert_eq!(call.answer_data, ["kept"]);
    assert_eq!(call.name, "*scratch*");
    // Nothing is handed on to a later command.
    done(&mut e, &call, Vec::new());
    assert!(call_of(&press(&mut e, B, "C-t")).answer_data.is_empty());
}

#[test]
fn a_script_is_told_what_each_buffer_is() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    typed(&mut e, A, "x");
    let call = call_of(&press(&mut e, B, "C-t"));
    assert_eq!(call.buffers, ["*scratch*", "*messages*", "one"]);
    let one = &call.states[2];
    assert_eq!(one.id, shown(&e, A));
    assert_eq!(one.path.as_deref(), Some(Path::new("/one")));
    assert!(one.modified);
    assert_eq!(one.version, version(&e, one.id));
    assert!(!call.states[0].modified && call.states[0].path.is_none());
}

#[test]
fn a_buffer_saved_and_then_killed_goes_once_it_is_written() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let save_and_kill = vec![
        Action::SaveBuffer(one),
        Action::KillBuffer {
            buffer: one,
            discard: None,
        },
    ];
    // Asked from a window that shows another buffer.
    let effects = act(&mut e, B, save_and_kill.clone());
    let request = write_of(&effects);
    assert_eq!(
        heard(&effects, B),
        ["one will be killed once it has been written"]
    );
    assert!(closed(&effects).is_empty());
    let effects = written(&mut e, request);
    assert_eq!(closed(&effects), [one]);
    assert_eq!(heard(&effects, B), ["Wrote /one"]);
    assert_eq!(name(&e, A), "*scratch*");

    // Typing while it is written keeps it.
    open(&mut e, A, "/two", "2");
    let two = shown(&e, A);
    typed(&mut e, A, "x");
    let request = write_of(&act(
        &mut e,
        B,
        vec![
            Action::SaveBuffer(two),
            Action::KillBuffer {
                buffer: two,
                discard: None,
            },
        ],
    ));
    typed(&mut e, A, "y");
    let effects = written(&mut e, request);
    assert_eq!(
        heard(&effects, B),
        [
            "Wrote /two",
            "two has unsaved changes, so it was not killed"
        ]
    );
    assert!(closed(&effects).is_empty());
    // The kill does not wait for any later save.
    let request = write_of(&press(&mut e, A, "C-x C-s"));
    assert!(closed(&written(&mut e, request)).is_empty());
}

#[test]
fn a_write_that_fails_keeps_the_buffer_and_shows_why() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let request = write_of(&press(&mut e, A, "C-x C-s"));
    let discard = Some(version(&e, one));
    let effects = act(
        &mut e,
        A,
        vec![Action::KillBuffer {
            buffer: one,
            discard,
        }],
    );
    assert!(closed(&effects).is_empty());
    let result = Err(WriteError::Failed("no space".to_owned()));
    let effects = e.handle(Event::FileWritten { request, result });
    assert_eq!(
        heard(&effects, A),
        ["one was not killed", "cannot write /one: no space"]
    );
    assert_eq!(
        e.session(A).unwrap().echo(),
        Some("cannot write /one: no space")
    );
    // The next save does not kill it after all.
    let request = write_of(&press(&mut e, A, "C-x C-s"));
    assert!(closed(&written(&mut e, request)).is_empty());
}

#[test]
fn a_save_asked_again_during_the_write_is_done_before_the_kill() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let first = write_of(&press(&mut e, A, "C-x C-s"));
    typed(&mut e, A, "y");
    act(
        &mut e,
        B,
        vec![
            Action::SaveBuffer(one),
            Action::KillBuffer {
                buffer: one,
                discard: None,
            },
        ],
    );
    let effects = written(&mut e, first);
    assert!(closed(&effects).is_empty(), "{effects:?}");
    let effects = written(&mut e, write_of(&effects));
    assert_eq!(closed(&effects), [one]);
}

#[test]
fn killing_a_buffer_removes_this_runs_copy_of_it() {
    // With the copy made, and with it still being made.
    for answered in [true, false] {
        let mut e = two();
        open(&mut e, A, "/one", "1");
        let one = shown(&e, A);
        typed(&mut e, A, "x");
        let asked = copies(&e.handle(Event::AutoSave));
        let (request, _, Some(_)) = asked[0].clone() else {
            panic!("{asked:?}");
        };
        if answered {
            let result = Ok(());
            e.handle(Event::AutoSaved { request, result });
        }
        let discard = Some(version(&e, one));
        let effects = act(
            &mut e,
            A,
            vec![Action::KillBuffer {
                buffer: one,
                discard,
            }],
        );
        let removal = copies(&effects);
        assert_eq!(removal.len(), 1, "{effects:?}");
        assert_eq!((&removal[0].1, &removal[0].2), (&"/one".into(), &None));
        for request in [request, removal[0].0] {
            let result = Ok(());
            assert!(e.handle(Event::AutoSaved { request, result }).is_empty());
        }
        assert!(!e.is_writing());
    }
    // With no copy there is nothing to remove, and an earlier run's is left.
    let mut e = two();
    let effects = e.handle(Event::OpenFile {
        session: A,
        path: "/one".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let mut event = read(request, "/one", "1");
    if let Event::FileRead {
        result: Ok(loaded), ..
    } = &mut event
    {
        loaded.recovery = Some(Text::from("kept"));
    }
    e.handle(event);
    let one = shown(&e, A);
    let effects = kill(&mut e, A, one);
    assert_eq!(closed(&effects), [one]);
    assert!(copies(&effects).is_empty());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::DiscardRecovery { .. }))
    );
}

#[test]
fn a_file_read_while_its_buffer_was_killed_is_read_again() {
    let mut e = two();
    open(&mut e, A, "/one", "old");
    let one = shown(&e, A);
    // Another name for the same file, asked for and not yet answered.
    let effects = e.handle(Event::OpenFile {
        session: B,
        path: "/link".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    kill(&mut e, A, one);
    let effects = e.handle(read(request, "/one", "old"));
    let [Effect::ReadFile { request, ref path }] = effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(path, Path::new("/link"));
    assert_eq!(e.opening(B), Some(Path::new("/link")));
    assert!(named(&e, "one").is_none());
    e.handle(read(request, "/one", "new"));
    assert_eq!(text(&e, B), "new");
}

/// A small xorshift generator, so that failures can be repeated from their seed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// What a script might ask for, whatever it was told.
fn anything(e: &Editor, call: &ScriptCall, rng: &mut Rng) -> ScriptOutcome {
    // One of the buffers it knew of, which may be gone by now.
    let state = &call.states[rng.below(call.states.len())];
    let discard = match rng.below(3) {
        0 => None,
        1 => Some(state.version),
        _ => Some(
            e.buffer(state.id)
                .map_or(0, |open| open.buffer().version().number()),
        ),
    };
    let buffer = state.id;
    let mut actions = match rng.below(7) {
        0..=2 => vec![Action::KillBuffer { buffer, discard }],
        3 => vec![Action::SaveBuffer(buffer)],
        4 => vec![
            Action::SaveBuffer(buffer),
            Action::KillBuffer { buffer, discard },
        ],
        5 => vec![Action::Prompt(Box::new(PromptRequest {
            label: "Which: ".to_owned(),
            command: "act".to_owned(),
            initial: String::new(),
            candidates: Candidates::Listed(vec![Candidate::default()]),
        }))],
        _ => vec![Action::Show(
            call.buffers[rng.below(call.buffers.len())].clone(),
        )],
    };
    if rng.below(6) == 0 {
        actions.push(Action::Undo);
    }
    let changes = if rng.below(4) == 0 {
        ChangeSet::insert(0, "s")
    } else {
        ChangeSet::default()
    };
    ScriptOutcome {
        changes,
        actions,
        ..ScriptOutcome::default()
    }
}

/// Kills mixed with typing, searching, prompts, slow scripts, reads, writes and
/// copies in three sessions: nothing panics, windows show open buffers, copies of
/// the buffers built from effects match, and the recovery copies end as exactly the
/// unsaved files.
#[test]
fn random_kills_keep_the_state_sound() {
    let keys = [
        "C-t", "C-t", "C-t", "C-s", "C-s", "a", "b", "DEL", "RET", "C-g", "C-/", "C-x C-s", "M-<",
        "C-v",
    ];
    let paths = ["/a", "/b", "/c"];
    let (mut killed, mut searched_away, mut dropped) = (0, 0, 0);
    for seed in 1..=300_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut e = two();
        let mut calls: Vec<ScriptCall> = Vec::new();
        let mut reads: Vec<(RequestId, PathBuf)> = Vec::new();
        let mut writes: Vec<(RequestId, PathBuf)> = Vec::new();
        let mut searches: Vec<Box<SearchJob>> = Vec::new();
        // Copies are made in the order asked for, as one thread would.
        let mut keeping: VecDeque<(RequestId, PathBuf, Option<String>)> = VecDeque::new();
        let mut kept: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut mirrors: BTreeMap<BufferId, Text> = e
            .buffers()
            .map(|(id, open)| (id, open.buffer().text().clone()))
            .collect();
        for step in 0..400 {
            let context = format!("seed {seed} step {step}");
            let session = SessionId(1 + rng.below(3) as u64);
            let events = match rng.below(16) {
                0 => vec![Event::SessionStarted {
                    session,
                    user: session.0,
                }],
                1 if rng.below(8) == 0 => vec![Event::SessionEnded { session }],
                2 | 3 => vec![Event::OpenFile {
                    session,
                    path: paths[rng.below(paths.len())].into(),
                }],
                4 if !reads.is_empty() => {
                    let (request, path) = reads.remove(rng.below(reads.len()));
                    vec![read(request, path, "ab\nab\n")]
                }
                5 if !writes.is_empty() => {
                    let (request, _) = writes.remove(rng.below(writes.len()));
                    let result = if rng.below(4) == 0 {
                        Err(WriteError::Changed)
                    } else {
                        Ok(FileStamp::of(b"w"))
                    };
                    vec![Event::FileWritten { request, result }]
                }
                6 | 7 if !calls.is_empty() => {
                    let call = calls.remove(rng.below(calls.len()));
                    let result = Ok(anything(&e, &call, &mut rng));
                    vec![Event::ScriptDone {
                        ticket: call.ticket,
                        result,
                    }]
                }
                8 if !searches.is_empty() => {
                    let job = searches.remove(rng.below(searches.len()));
                    let (session, request) = (job.session, job.request);
                    let report = job.run(|| false).expect("not cancelled");
                    vec![Event::Searched {
                        session,
                        request,
                        report,
                    }]
                }
                9 => vec![Event::AutoSave],
                10 if !keeping.is_empty() => {
                    let (request, path, text) = keeping.pop_front().unwrap();
                    // A removal that fails for a buffer already gone is not retried.
                    let result = if text.is_some() && rng.below(6) == 0 {
                        Err("no space".to_owned())
                    } else {
                        match text {
                            Some(text) => kept.insert(path, text),
                            None => kept.remove(&path),
                        };
                        Ok(())
                    };
                    vec![Event::AutoSaved { request, result }]
                }
                _ => Key::sequence(keys[rng.below(keys.len())])
                    .unwrap()
                    .into_iter()
                    .map(|key| Event::Key { session, key })
                    .collect(),
            };
            for event in events {
                let searching = (1..=3)
                    .filter(|&s| e.search(SessionId(s)).is_some())
                    .count();
                let effects = e.handle(event);
                if !closed(&effects).is_empty() {
                    killed += 1;
                    let after = (1..=3)
                        .filter(|&s| e.search(SessionId(s)).is_some())
                        .count();
                    searched_away += usize::from(after < searching);
                }
                dropped += messages(&effects)
                    .iter()
                    .filter(|(_, text)| text.ends_with("its buffer was killed"))
                    .count();
                for effect in effects {
                    match effect {
                        Effect::RunScript(call) => calls.push(*call),
                        Effect::InterruptScript { ticket } => {
                            calls.retain(|call| call.ticket != ticket);
                        }
                        Effect::ReadFile { request, path } => reads.push((request, path)),
                        Effect::CancelRead { request } => reads.retain(|r| r.0 != request),
                        Effect::WriteFile { request, path, .. } => {
                            // Never two at once for one file, killed buffers or not.
                            assert!(writes.iter().all(|w| w.1 != path), "{context}");
                            writes.push((request, path));
                        }
                        Effect::Search(job) => searches.push(job),
                        Effect::CancelSearch { request } => {
                            searches.retain(|job| job.request != request);
                        }
                        Effect::AutoSave {
                            request,
                            path,
                            contents,
                        } => {
                            let text = contents.map(|(s, _)| s.text.to_string());
                            keeping.push_back((request, path, text));
                        }
                        Effect::Opened { buffer, snapshot } => {
                            assert!(mirrors.insert(buffer, snapshot.text).is_none(), "{context}");
                        }
                        Effect::Changed { buffer, applied } => {
                            let text = mirrors.get_mut(&buffer).expect(&context);
                            applied.changes.apply(text).expect(&context);
                        }
                        Effect::Closed { buffer } => {
                            assert!(mirrors.remove(&buffer).is_some(), "{context}");
                        }
                        _ => {}
                    }
                }
            }
            assert_eq!(mirrors.len(), e.buffers().count(), "{context}");
            for (id, open) in e.buffers() {
                assert_eq!(&mirrors[&id], open.buffer().text(), "{context}");
            }
            assert!(named(&e, "*scratch*").is_some(), "{context}");
            for session in (1..=3).map(SessionId) {
                if let Some(state) = e.session(session) {
                    let window = state.window();
                    let buffer = e.buffer(window.buffer).expect(&context).buffer();
                    let selection = buffer.selection(window.view).expect(&context);
                    assert!(selection.fits(buffer.text()), "{context}");
                    assert!(e.first_line(session).is_some(), "{context}");
                    // Looks into the search's buffer, which must be open.
                    e.search(session);
                }
            }
        }
        // Left to catch up, the copies are exactly the files with unsaved changes.
        loop {
            let asked = e.handle(Event::AutoSave);
            keeping.extend(copies(&asked));
            let Some((request, path, text)) = keeping.pop_front() else {
                break;
            };
            match text {
                Some(text) => kept.insert(path, text),
                None => kept.remove(&path),
            };
            let result = Ok(());
            keeping.extend(copies(&e.handle(Event::AutoSaved { request, result })));
        }
        let unsaved: BTreeMap<PathBuf, String> = e
            .buffers()
            .filter(|(_, open)| open.buffer().is_modified())
            .filter_map(|(_, open)| {
                Some((open.path()?.to_owned(), open.buffer().text().to_string()))
            })
            .collect();
        assert_eq!(kept, unsaved, "seed {seed}");
    }
    assert!(
        killed > 500 && searched_away > 20 && dropped > 50,
        "{killed} {searched_away} {dropped}"
    );
}
