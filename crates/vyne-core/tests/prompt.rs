//! Prompts: where input goes while one is open, what is selected, and what the
//! command that asked is given.

mod common;

use common::*;
use vyne_core::*;

/// An editor with sessions A and B, a script command `ask` on `C-t` and the script
/// command `got` to receive answers.
fn asking() -> Editor {
    let mut e = editor(&[1, 2]);
    let definitions = ["ask", "got"].map(|name| Definition {
        name: name.to_owned(),
        description: format!("The command {name}."),
        category: "test".to_owned(),
        example: "(example cx)".to_owned(),
        interactive: true,
        runs: Runs::Script,
    });
    let definitions = definitions.into();
    assert!(e.handle(Event::Define { definitions }).is_empty());
    e.keymap_mut().bind("C-t", "ask").unwrap();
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

fn done(e: &mut Editor, call: &ScriptCall, outcome: ScriptOutcome) -> Vec<Effect> {
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(outcome),
    })
}

fn acting(actions: impl IntoIterator<Item = Action>) -> ScriptOutcome {
    ScriptOutcome {
        actions: actions.into_iter().collect(),
        ..ScriptOutcome::default()
    }
}

fn request(candidates: Candidates, initial: &str) -> Action {
    Action::Prompt(Box::new(PromptRequest {
        label: "Which: ".to_owned(),
        command: "got".to_owned(),
        initial: initial.to_owned(),
        candidates,
    }))
}

fn listed(texts: &[&str]) -> Candidates {
    let candidates = texts.iter().map(|&text| Candidate {
        text: text.to_owned(),
        note: String::new(),
    });
    Candidates::Listed(candidates.collect())
}

/// Presses `C-t` and answers the script with a prompt.
fn ask(e: &mut Editor, session: SessionId, candidates: Candidates, initial: &str) -> Vec<Effect> {
    let call = call_of(&press(e, session, "C-t"));
    done(e, &call, acting([request(candidates, initial)]))
}

fn prompt(e: &Editor, session: SessionId) -> &Prompt {
    e.session(session)
        .unwrap()
        .prompt()
        .expect("a prompt is open")
}

fn closed(e: &Editor, session: SessionId) -> bool {
    e.session(session).unwrap().prompt().is_none()
}

fn shown(e: &Editor, session: SessionId) -> Vec<String> {
    let matching = prompt(e, session).candidates_from(0);
    matching.map(|candidate| candidate.text.clone()).collect()
}

fn listing_of(effects: &[Effect]) -> (RequestId, String) {
    let found: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ListDirectory { request, path } => {
                Some((*request, path.to_str().unwrap().to_owned()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{effects:?}");
    found[0].clone()
}

fn entries(request: RequestId, names: &[&str]) -> Event {
    let entries = names.iter().map(|name| DirEntry {
        name: name.trim_end_matches('/').to_owned(),
        directory: name.ends_with('/'),
    });
    Event::DirectoryListed {
        request,
        result: Ok(entries.collect()),
    }
}

#[test]
fn input_goes_to_the_prompt_and_narrows_its_candidates() {
    let mut e = asking();
    typed(&mut e, A, "text");
    ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    assert_eq!(prompt(&e, A).label(), "Which: ");
    assert_eq!(prompt(&e, A).command(), "got");
    assert_eq!(shown(&e, A), ["undo", "redo", "save"]);

    let key = Key::sequence("d").unwrap()[0];
    let effects = e.handle(Event::Key { session: A, key });
    // Nobody is told of changes to a prompt's input: it is in no buffer.
    assert!(effects.is_empty(), "{effects:?}");
    typed(&mut e, A, "o");
    assert_eq!(prompt(&e, A).input(), "do");
    assert_eq!(prompt(&e, A).cursor(), 2);
    assert_eq!(shown(&e, A), ["undo", "redo"]);
    assert_eq!(text(&e, A), "text");

    // The prompt is one session's: the other types in the buffer.
    typed(&mut e, B, "!");
    assert_eq!(text(&e, A), "!text");
    assert_eq!(prompt(&e, A).input(), "do");

    // Editing keys work in the input, and its undo is its own.
    press(&mut e, A, "DEL");
    assert_eq!(prompt(&e, A).input(), "d");
    press(&mut e, A, "C-a");
    assert_eq!(prompt(&e, A).cursor(), 0);
    press(&mut e, A, "C-/ C-/");
    assert_eq!(prompt(&e, A).input(), "");
    assert_eq!(text(&e, A), "!text");
}

#[test]
fn candidates_are_selected_going_round_and_a_change_of_input_selects_the_first() {
    let mut e = asking();
    ask(&mut e, A, listed(&["one", "two", "three"]), "");
    let selected = |e: &Editor| prompt(e, A).selected();
    assert_eq!(selected(&e), Some(0));
    press(&mut e, A, "C-p");
    assert_eq!(selected(&e), Some(2));
    press(&mut e, A, "<down>");
    assert_eq!(selected(&e), Some(0));
    press(&mut e, A, "C-n C-n");
    assert_eq!(selected(&e), Some(2));
    // Moving in the input is not a change to it.
    press(&mut e, A, "C-b");
    assert_eq!(selected(&e), Some(2));
    typed(&mut e, A, "t");
    assert_eq!(selected(&e), Some(0));
    typed(&mut e, A, "zz");
    assert_eq!(selected(&e), None);
    press(&mut e, A, "C-n");
    assert_eq!(selected(&e), None);
}

#[test]
fn the_keys_of_a_prompt_apply_only_while_it_is_open() {
    let mut e = asking();
    typed(&mut e, A, "ab\ncd");
    press(&mut e, A, "C-a C-p");
    assert_eq!(cursor(&e, A), 0);
    press(&mut e, A, "C-n");
    assert_eq!(cursor(&e, A), 3);
    ask(&mut e, A, listed(&["x"]), "");
    press(&mut e, A, "C-p");
    assert_eq!(cursor(&e, A), 3);
    // The global keys still work where the prompt's keymap has nothing.
    let effects = press(&mut e, A, "C-x C-s");
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::WriteFile { .. }))
    );
    press(&mut e, A, "C-g");
    // Outside a prompt its commands say so.
    let effects = e.handle(Event::Invoke {
        session: A,
        command: "minibuffer-accept".to_owned(),
    });
    assert!(said(&effects, A, "There is no prompt"), "{effects:?}");
}

#[test]
fn accepting_closes_the_prompt_and_runs_the_command_with_the_answer() {
    let mut e = asking();
    typed(&mut e, A, "text");
    ask(&mut e, A, listed(&["undo", "un"]), "");
    let call = call_of(&press(&mut e, A, "RET"));
    assert!(closed(&e, A));
    assert_eq!(call.command, "got");
    assert_eq!(call.answer.as_deref(), Some("undo"));
    assert_eq!(call.input, None);
    // The command runs on what the window shows.
    assert_eq!(call.snapshot.text.to_string(), "text");
    assert_eq!(call.buffer, e.session(A).unwrap().window().buffer);
    done(&mut e, &call, ScriptOutcome::default());

    // The input as it is, though another candidate is selected.
    ask(&mut e, A, listed(&["undo", "un"]), "un");
    assert_eq!(prompt(&e, A).cursor(), 2);
    let call = call_of(&press(&mut e, A, "M-RET"));
    assert_eq!(call.answer.as_deref(), Some("un"));
    done(&mut e, &call, ScriptOutcome::default());

    ask(&mut e, A, listed(&["undo", "redo"]), "");
    press(&mut e, A, "C-n TAB");
    assert_eq!(prompt(&e, A).input(), "redo");
    assert_eq!(prompt(&e, A).cursor(), 4);
    let call = call_of(&press(&mut e, A, "RET"));
    assert_eq!(call.answer.as_deref(), Some("redo"));
}

#[test]
fn one_of_the_listed_candidates_must_be_chosen() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo"]), "");
    typed(&mut e, A, "zz");
    for keys in ["RET", "M-RET", "TAB"] {
        let effects = press(&mut e, A, keys);
        assert!(said(&effects, A, "No match"), "{keys}: {effects:?}");
        assert!(!closed(&e, A));
    }
    // With nothing to choose from, nothing can be chosen.
    press(&mut e, A, "C-g");
    ask(&mut e, A, listed(&[]), "");
    assert!(said(&press(&mut e, A, "RET"), A, "No match"));
}

#[test]
fn a_prompt_for_text_takes_whatever_is_entered() {
    let mut e = asking();
    ask(&mut e, A, Candidates::Text, "");
    assert_eq!(prompt(&e, A).matches(), 0);
    assert!(!prompt(&e, A).is_loading());
    // Even nothing at all.
    let call = call_of(&press(&mut e, A, "RET"));
    assert_eq!(call.answer.as_deref(), Some(""));
    done(&mut e, &call, ScriptOutcome::default());

    for keys in ["RET", "M-RET"] {
        let effects = ask(&mut e, A, Candidates::Text, "1");
        assert!(effects.is_empty(), "{effects:?}");
        typed(&mut e, A, " /a b");
        // There is nothing to choose or to complete.
        press(&mut e, A, "C-n C-p");
        assert!(said(&press(&mut e, A, "TAB"), A, "No match"));
        // The other session goes on in the buffer.
        typed(&mut e, B, "b");
        let call = call_of(&press(&mut e, A, keys));
        assert_eq!(call.answer.as_deref(), Some("1 /a b"));
        assert!(call.data.is_empty());
        assert!(closed(&e, A));
        done(&mut e, &call, ScriptOutcome::default());
    }
}

#[test]
fn quitting_closes_the_prompt_without_running_anything() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo"]), "");
    let effects = press(&mut e, A, "C-x C-g");
    assert!(said(&effects, A, "Quit"), "{effects:?}");
    assert!(!effects.iter().any(|e| matches!(e, Effect::RunScript(_))));
    assert!(closed(&e, A));
    assert!(e.session(A).unwrap().pending_keys().is_empty());
    typed(&mut e, A, "x");
    assert_eq!(text(&e, A), "x");
}

#[test]
fn quitting_stops_a_command_running_in_the_prompt_first() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo"]), "");
    let call = call_of(&press(&mut e, A, "C-t"));
    assert_eq!(call.snapshot.text.to_string(), "");
    assert_ne!(call.buffer, e.session(A).unwrap().window().buffer);
    let effects = press(&mut e, A, "C-g");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::InterruptScript { .. }))
    );
    assert!(!closed(&e, A));
    press(&mut e, A, "C-g");
    assert!(closed(&e, A));
}

#[test]
fn a_command_run_in_a_prompt_works_on_its_input_and_cannot_open_another() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    let call = call_of(&press(&mut e, A, "C-t"));
    let outcome = ScriptOutcome {
        changes: ChangeSet::replace(0..0, "re").unwrap(),
        actions: vec![request(listed(&["other"]), "")],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &call, outcome);
    assert!(
        said(&effects, A, "There is already a prompt"),
        "{effects:?}"
    );
    // Only the messages buffer's change is reported.
    let window = e.session(A).unwrap().window().buffer;
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            Effect::Changed { buffer, .. } if *buffer == call.buffer || *buffer == window
        )),
        "{effects:?}"
    );
    assert_eq!(prompt(&e, A).input(), "re");
    assert_eq!(shown(&e, A), ["redo"]);
    assert_eq!(text(&e, A), "");
}

#[test]
fn accepting_goes_by_the_input_as_it_now_is() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    // In one event a command changes the input and asks for it to be accepted.
    let call = call_of(&press(&mut e, A, "C-t"));
    let outcome = ScriptOutcome {
        changes: ChangeSet::replace(0..0, "re").unwrap(),
        actions: vec![Action::Run("minibuffer-accept".to_owned())],
        ..ScriptOutcome::default()
    };
    let call = call_of(&done(&mut e, &call, outcome));
    assert_eq!(call.answer.as_deref(), Some("redo"));
}

#[test]
fn what_choosing_puts_in_the_input_can_be_undone() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo"]), "");
    typed(&mut e, A, "und");
    press(&mut e, A, "TAB");
    assert_eq!(prompt(&e, A).input(), "undo");
    press(&mut e, A, "C-/");
    assert_eq!(prompt(&e, A).input(), "und");
    press(&mut e, A, "C-/");
    assert_eq!(prompt(&e, A).input(), "");

    press(&mut e, A, "C-g");
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/"));
    e.handle(entries(request, &["sub/"]));
    typed(&mut e, A, "su");
    press(&mut e, A, "RET");
    assert_eq!(prompt(&e, A).input(), "/d/sub/");
    press(&mut e, A, "C-/");
    assert_eq!(prompt(&e, A).input(), "/d/su");
}

#[test]
fn a_directory_whose_name_holds_a_line_break_is_listed_as_named() {
    let mut e = asking();
    let effects = ask(&mut e, A, Candidates::Files, "/a\nb/");
    assert_eq!(listing_of(&effects).1, "/a\nb/");
}

#[test]
fn input_entered_whole_stays_on_one_line() {
    let mut e = asking();
    ask(&mut e, A, listed(&["a b c"]), "x y");
    e.handle(Event::Text {
        session: A,
        text: "1\r\n2\r3\n".to_owned(),
    });
    assert_eq!(prompt(&e, A).input(), "x y1 2 3 ");
}

#[test]
fn an_ended_session_leaves_no_listing_wanted() {
    let mut e = asking();
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/"));
    let effects = e.handle(Event::SessionEnded { session: A });
    assert!(
        matches!(effects[..], [Effect::CancelRead { request: r }] if r == request),
        "{effects:?}"
    );
    assert!(e.handle(entries(request, &["a"])).is_empty());
}

#[test]
fn a_file_prompt_lists_the_directory_its_input_names() {
    let mut e = asking();
    let (home, path) = listing_of(&ask(&mut e, A, Candidates::Files, "/home/"));
    assert_eq!(path, "/home/");
    assert!(prompt(&e, A).is_loading());
    assert_eq!(prompt(&e, A).matches(), 0);
    e.handle(entries(home, &["zed", ".profile", "sub/", "abc"]));
    assert!(!prompt(&e, A).is_loading());
    assert_eq!(shown(&e, A), ["abc", "sub/", "zed"]);
    // Hidden files are offered once a name begins with a dot.
    typed(&mut e, A, ".");
    assert_eq!(shown(&e, A), [".profile"]);
    press(&mut e, A, "DEL");
    // Only what follows the last slash is matched, and nothing is read again.
    let key = Key::sequence("s").unwrap()[0];
    assert!(e.handle(Event::Key { session: A, key }).is_empty());
    assert_eq!(shown(&e, A), ["sub/"]);

    // Choosing a directory goes into it.
    let effects = press(&mut e, A, "RET");
    let (sub, path) = listing_of(&effects);
    assert_eq!(path, "/home/sub/");
    assert_eq!(prompt(&e, A).input(), "/home/sub/");
    assert_eq!(prompt(&e, A).matches(), 0);

    // Leaving before the answer gives up the read, and the answer is ignored.
    let effects = press(&mut e, A, "DEL");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::CancelRead { request } if *request == sub)),
        "{effects:?}"
    );
    let (back, path) = listing_of(&effects);
    assert_eq!(path, "/home/");
    e.handle(entries(sub, &["stale"]));
    assert!(prompt(&e, A).is_loading());
    e.handle(entries(back, &["sub/", "abc"]));
    assert_eq!(shown(&e, A), ["sub/"]);
}

#[test]
fn a_file_prompt_accepts_a_candidate_or_any_path() {
    let mut e = asking();
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/"));
    e.handle(entries(request, &["lib.rs", "main.rs"]));
    typed(&mut e, A, "lib");
    let call = call_of(&press(&mut e, A, "RET"));
    assert_eq!(call.answer.as_deref(), Some("/d/lib.rs"));
    done(&mut e, &call, ScriptOutcome::default());

    // A new name that is part of an existing one.
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/lib"));
    e.handle(entries(request, &["lib.rs"]));
    let call = call_of(&press(&mut e, A, "M-RET"));
    assert_eq!(call.answer.as_deref(), Some("/d/lib"));
    done(&mut e, &call, ScriptOutcome::default());

    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/new"));
    e.handle(entries(request, &["lib.rs"]));
    let call = call_of(&press(&mut e, A, "RET"));
    assert_eq!(call.answer.as_deref(), Some("/d/new"));
    done(&mut e, &call, ScriptOutcome::default());

    // Nobody waits for the listing to open a path they know.
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/known"));
    let effects = press(&mut e, A, "RET");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::CancelRead { request: r } if *r == request)),
        "{effects:?}"
    );
    assert_eq!(call_of(&effects).answer.as_deref(), Some("/d/known"));
}

#[test]
fn a_directory_that_cannot_be_listed_is_said_to_be() {
    let mut e = asking();
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/secret/"));
    let effects = e.handle(Event::DirectoryListed {
        request,
        result: Err("permission denied".to_owned()),
    });
    assert!(
        said(&effects, A, "cannot list /secret/: permission denied"),
        "{effects:?}"
    );
    assert!(!prompt(&e, A).is_loading());
    // A relative path names no directory.
    press(&mut e, A, "C-g");
    let effects = ask(&mut e, A, Candidates::Files, "src/");
    assert!(effects.is_empty(), "{effects:?}");
    assert!(!prompt(&e, A).is_loading());
}

#[test]
fn a_command_may_open_a_file_run_another_and_ask_again() {
    let mut e = asking();
    let call = call_of(&press(&mut e, A, "C-t"));
    let effects = done(&mut e, &call, acting([Action::Open("a".to_owned())]));
    assert!(
        said(&effects, A, "a is not an absolute path"),
        "{effects:?}"
    );

    let call = call_of(&press(&mut e, A, "C-t"));
    let effects = done(&mut e, &call, acting([Action::Open("/a".to_owned())]));
    assert!(
        matches!(effects[..], [Effect::ReadFile { .. }]),
        "{effects:?}"
    );

    let call = call_of(&press(&mut e, B, "C-t"));
    let effects = done(&mut e, &call, acting([Action::Run("absent".to_owned())]));
    assert!(said(&effects, B, "no command named absent"), "{effects:?}");

    // The command run next runs in the prompt asked for beside it.
    let call = call_of(&press(&mut e, B, "C-t"));
    let actions = [Action::Run("got".to_owned()), request(listed(&["x"]), "in")];
    let next = call_of(&done(&mut e, &call, acting(actions)));
    assert_eq!(next.snapshot.text.to_string(), "in");
    assert_eq!(next.answer, None);

    // Answering a prompt may ask another question.
    done(&mut e, &next, ScriptOutcome::default());
    let call = call_of(&press(&mut e, B, "DEL DEL RET"));
    done(&mut e, &call, acting([request(listed(&["second"]), "")]));
    assert_eq!(shown(&e, B), ["second"]);
}

#[test]
fn only_scripts_are_told_the_commands_offered() {
    let mut e = asking();
    let call = call_of(&press(&mut e, A, "C-t"));
    let names: Vec<&str> = call
        .commands
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(names.contains(&"ask") && names.contains(&"undo"));
    assert!(!names.contains(&"self-insert-command"));
}
